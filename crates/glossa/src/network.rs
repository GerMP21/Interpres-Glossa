// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! UDP and TCP messages: who sent each one, when and what.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use adw::prelude::*;
use gtk::glib;
use interpres_client::{
    ApiError, Client, LiveStream, NetworkEvent, NetworkPort, NetworkRecord, StreamRecord, lookup,
};

use crate::{
    compose::{Composer, NO_ENDING},
    daemon::Daemon,
    error_view::ErrorView,
    log::{LogView, Marks, Reception, hex, printable},
    text::{fill, gettext},
    uart::padded,
    widgets::{action_button, announce_changes, column, note, scrolled, when_left, when_pressed},
};

/// What can be opened, in the order of the form.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Mode {
    Udp,
    TcpListen,
    TcpConnect,
}

const MODES: [Mode; 3] = [Mode::Udp, Mode::TcpListen, Mode::TcpConnect];

/// Something open, which closes with this.
struct Port {
    daemon: Daemon,
    bus: String,
    reception: Reception,
}

impl Drop for Port {
    fn drop(&mut self) {
        let bus = std::mem::take(&mut self.bus);
        self.daemon.send(|client| async move {
            let _ = client.net_close(&bus).await;
        });
    }
}

struct View {
    daemon: Daemon,
    error: ErrorView,
    screens: gtk::Stack,
    mode: adw::ComboRow,
    port: adw::EntryRow,
    on: adw::EntryRow,
    device: adw::EntryRow,
    start: gtk::Button,
    status: gtk::Label,
    exposed: gtk::Label,
    log: LogView,
    as_hex: Rc<Cell<bool>>,
    to: gtk::Entry,
    composer: Rc<Composer>,
    bottom: gtk::Box,
    open: RefCell<Option<Port>>,
    /// Who sent the last message, to answer without writing its address.
    last: Arc<Mutex<Option<String>>>,
}

/// The page with the ports and the connections.
#[must_use]
pub fn page(daemon: &Daemon) -> adw::NavigationPage {
    let modes = [
        gettext("Receive UDP messages"),
        gettext("Wait for TCP connections"),
        gettext("Connect to a TCP device"),
    ];
    let modes: Vec<_> = modes.iter().map(String::as_str).collect();
    let field = |title: String| adw::EntryRow::builder().title(title).build();
    let view = Rc::new(View {
        daemon: daemon.clone(),
        error: glib::Object::new(),
        screens: gtk::Stack::builder().vexpand(true).build(),
        mode: adw::ComboRow::builder()
            .title(gettext("What to do"))
            .model(&gtk::StringList::new(&modes))
            .build(),
        port: field(gettext("Port of this computer, from 1024")),
        on: field(gettext("Only on this interface, optional")),
        device: field(gettext("Device, such as 192.168.1.50:23")),
        start: action_button("media-playback-start-symbolic", &gettext("Open")),
        status: gtk::Label::builder()
            .xalign(0.0)
            .hexpand(true)
            .wrap(true)
            .css_classes(["heading"])
            .build(),
        exposed: note(""),
        log: LogView::default(),
        as_hex: Rc::default(),
        to: gtk::Entry::builder()
            .placeholder_text(gettext("Send to, such as 192.168.1.50:5005"))
            .hexpand(true)
            .css_classes(["monospace"])
            .build(),
        composer: Composer::new(NO_ENDING),
        bottom: padded(gtk::Orientation::Vertical),
        open: RefCell::default(),
        last: Arc::default(),
    });
    let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let top = padded(gtk::Orientation::Vertical);
    view.error.set_visible(false);
    top.append(&view.error);
    root.append(&top);
    view.screens.add_named(&view.form(), Some("form"));
    view.screens.add_named(&view.monitor(), Some("monitor"));
    root.append(&view.screens);
    view.connect();
    let toolbar = adw::ToolbarView::builder().content(&root).build();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    let page = adw::NavigationPage::builder()
        .title("UDP, TCP")
        .tag("network")
        .child(&toolbar)
        .build();
    // The window keeps the page to return to it, but an open port must not outlive it.
    let weak = Rc::downgrade(&view);
    when_left(&page, move || {
        if let Some(view) = weak.upgrade() {
            view.close();
        }
    });
    let weak = Rc::downgrade(&view);
    page.connect_destroy(move |_| {
        let _ = &view;
    });
    daemon.follow(&page, move |_, state| {
        if let Some(view) = weak.upgrade() {
            view.start.set_sensitive(state.equipment().is_some());
        }
    });
    page
}

impl View {
    fn form(self: &Rc<Self>) -> gtk::Widget {
        let content = column();
        let group = adw::PreferencesGroup::new();
        self.port.set_input_purpose(gtk::InputPurpose::Digits);
        self.port.set_text("5005");
        group.add(&self.mode);
        for row in [&self.port, &self.on, &self.device] {
            group.add(row);
        }
        content.append(&group);
        self.start.add_css_class("suggested-action");
        content.append(&self.start);
        content.append(&note(&gettext(
            "While a port is open, anybody in its networks can send to it. What arrives is only \
             shown and recorded. The port closes when you leave this page.",
        )));
        content.append(&note(&gettext(
            "If nothing arrives, check the address and the port in the device, and that the \
             firewall of this computer permits it.",
        )));
        scrolled(&content).upcast()
    }

    fn monitor(self: &Rc<Self>) -> gtk::Widget {
        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        let bar = padded(gtk::Orientation::Vertical);
        let state = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let stop = gtk::Button::builder()
            .icon_name("media-playback-stop-symbolic")
            .tooltip_text(gettext("Close"))
            .valign(gtk::Align::Center)
            .build();
        when_pressed(&stop, self, async |view| view.close());
        state.append(&stop);
        announce_changes(&self.status);
        state.append(&self.status);
        bar.append(&state);
        let choice = gtk::Box::builder().css_classes(["linked"]).build();
        let text = gtk::ToggleButton::with_label(&gettext("Text"));
        let hexadecimal = gtk::ToggleButton::with_label(&gettext("Hexadecimal"));
        hexadecimal.set_group(Some(&text));
        text.set_active(true);
        // Of the same width, they would not fit in a phone with large text.
        text.set_hexpand(true);
        hexadecimal.set_hexpand(true);
        choice.append(&text);
        choice.append(&hexadecimal);
        bar.append(&choice);
        let weak = Rc::downgrade(self);
        hexadecimal.connect_toggled(move |button| {
            if let Some(view) = weak.upgrade() {
                view.as_hex.set(button.is_active());
                view.log.rewrite();
            }
        });
        root.append(&bar);
        let where_ = padded(gtk::Orientation::Vertical);
        where_.append(&self.exposed);
        root.append(&where_);
        prepare(&self.log, &self.as_hex);
        root.append(&self.log);
        crate::widgets::name_field(&self.to, &gettext("Send to, such as 192.168.1.50:5005"));
        self.bottom.append(&self.to);
        self.bottom.append(&self.composer.root);
        root.append(&self.bottom);
        root.upcast()
    }

    fn mode(&self) -> Mode {
        MODES[self.mode.selected() as usize % MODES.len()]
    }

    fn connect(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        let arrange = move || {
            if let Some(view) = weak.upgrade() {
                let connects = view.mode() == Mode::TcpConnect;
                view.port.set_visible(!connects);
                view.on.set_visible(!connects);
                view.device.set_visible(connects);
            }
        };
        arrange();
        self.mode.connect_selected_notify(move |_| arrange());
        for row in [&self.port, &self.device] {
            row.connect_changed(|row| row.remove_css_class("error"));
        }
        when_pressed(&self.start, self, async |view| view.open().await);
        let weak = Rc::downgrade(self);
        self.composer.on_send(move |bytes| {
            let view = weak.upgrade();
            Box::pin(async move {
                match view {
                    Some(view) => view.transmit(bytes).await,
                    None => false,
                }
            })
        });
    }

    async fn open(self: &Rc<Self>) {
        let mode = self.mode();
        let port = self.port.text().trim().parse::<u16>().ok();
        let device = self.device.text().trim().to_owned();
        if mode == Mode::TcpConnect && device.is_empty() {
            self.device.add_css_class("error");
            self.device.grab_focus();
            return;
        }
        if mode != Mode::TcpConnect && port.is_none() {
            self.port.add_css_class("error");
            self.port.grab_focus();
            return;
        }
        let (port, on) = (port.unwrap_or_default(), self.on.text().trim().to_owned());
        let open = |client: Client| async move {
            match mode {
                Mode::Udp => client.udp_listen(&on, port).await,
                Mode::TcpListen => client.tcp_listen(&on, port).await,
                Mode::TcpConnect => {
                    let device = lookup(&device).await?.to_string();
                    client.tcp_connect(&device).await
                }
            }
        };
        if let Some(opened) = self.error.report(self.daemon.call(open).await) {
            self.start(mode, opened);
        }
    }

    fn start(self: &Rc<Self>, mode: Mode, (port, stream): (NetworkPort, LiveStream)) {
        self.log.clear();
        *self.last.lock().unwrap_or_else(PoisonError::into_inner) = None;
        let last = Arc::clone(&self.last);
        let mut sink = Marks::default().into_sink(self.log.inbox());
        let reception = Reception::start(&self.daemon, stream, move |record| {
            if let StreamRecord::Data { data, .. } = &record
                && let Some(record) = NetworkRecord::decode(data)
            {
                *last.lock().unwrap_or_else(PoisonError::into_inner) = Some(record.source);
            }
            sink(record);
        });
        let text = match mode {
            Mode::Udp => gettext("Receiving UDP on {address}"),
            Mode::TcpListen => gettext("Waiting for connections on {address}"),
            Mode::TcpConnect => gettext("Connected from {address}"),
        };
        self.status
            .set_label(&fill(&text, &[("address", &port.local)]));
        self.exposed.set_visible(!port.exposed.is_empty());
        self.exposed.set_label(&fill(
            &gettext("It can be reached at {addresses}"),
            &[("addresses", &port.exposed.join(", "))],
        ));
        self.to.set_visible(mode == Mode::Udp);
        self.bottom.set_visible(mode != Mode::TcpListen);
        self.open.replace(Some(Port {
            daemon: self.daemon.clone(),
            bus: port.bus,
            reception,
        }));
        self.screens.set_visible_child_name("monitor");
        self.watch();
    }

    /// Proposes the last sender as the destination, and notices the end.
    fn watch(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        glib::timeout_add_local(Duration::from_millis(200), move || {
            let Some(view) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            let over = view
                .open
                .borrow()
                .as_ref()
                .map(|port| port.reception.is_over());
            match over {
                None => return glib::ControlFlow::Break,
                Some(true) => {
                    view.open.take();
                    view.status.set_label(&gettext("Closed"));
                    view.exposed.set_visible(false);
                    view.bottom.set_visible(false);
                    return glib::ControlFlow::Break;
                }
                Some(false) => {}
            }
            let last = view.last.lock().unwrap_or_else(PoisonError::into_inner);
            // What somebody wrote stays.
            if view.to.text().is_empty()
                && !view.to.has_focus()
                && let Some(last) = &*last
            {
                view.to.set_text(last);
            }
            glib::ControlFlow::Continue
        });
    }

    fn close(&self) {
        self.open.take();
        self.screens.set_visible_child_name("form");
    }

    async fn transmit(&self, bytes: Vec<u8>) -> bool {
        let Some(bus) = self.open.borrow().as_ref().map(|port| port.bus.clone()) else {
            return false;
        };
        let to = self.to.text().trim().to_owned();
        let is_datagram = self.to.get_visible();
        let count = bytes.len();
        let send = |client: Client| async move {
            let to = if is_datagram {
                lookup(&to).await?.to_string()
            } else {
                String::new()
            };
            client.net_send(&bus, &to, &bytes).await.map(|_| to)
        };
        let sent: Result<String, ApiError> = self.daemon.call(send).await;
        let Some(to) = self.error.report(sent) else {
            return false;
        };
        let text = if to.is_empty() {
            gettext("Sent {n} bytes, which does not mean that they arrived")
        } else {
            gettext("Sent {n} bytes to {address}, which does not mean that they arrived")
        };
        let values = [("n", &*count.to_string()), ("address", &*to)];
        self.log.inbox().event(fill(&text, &values));
        true
    }
}

/// Lets a log show the records of a port, as text or as bytes.
pub fn prepare(log: &LogView, as_hex: &Rc<Cell<bool>>) {
    let as_hex = Rc::clone(as_hex);
    log.set_format(Rc::new(move |data| describe(data, as_hex.get())));
    log.set_payload(|data| {
        let source = data.get(1).map_or(0, |length| usize::from(*length));
        data.get(2 + source..).unwrap_or_default()
    });
}

fn describe(record: &[u8], as_hex: bool) -> String {
    let Some(record) = NetworkRecord::decode(record) else {
        return hex(record);
    };
    let what = match record.event {
        NetworkEvent::Opened => gettext("connected"),
        NetworkEvent::Closed => gettext("closed the connection"),
        NetworkEvent::Failed => fill(
            &gettext("the connection failed: {reason}"),
            &[("reason", &String::from_utf8_lossy(&record.data))],
        ),
        NetworkEvent::Data if as_hex => hex(&record.data),
        NetworkEvent::Data => text(&record.data),
    };
    format!("{}  {what}", record.source)
}

/// Text where every byte can be seen.
fn text(data: &[u8]) -> String {
    let mut shown = String::new();
    for part in data.utf8_chunks() {
        shown += &printable(part.valid());
        for byte in part.invalid() {
            shown += &format!("\\x{byte:02x}");
        }
    }
    shown
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_are_text_or_bytes_and_never_control_anything() {
        let record = NetworkRecord {
            event: NetworkEvent::Data,
            source: "192.168.1.40:5005".into(),
            data: b"temp=21\n\x1b[2J\xff".into(),
        };
        let bytes = record.encode();
        assert_eq!(
            describe(&bytes, false),
            "192.168.1.40:5005  temp=21␊␛[2J\\xff"
        );
        assert_eq!(
            describe(&bytes, true),
            "192.168.1.40:5005  74 65 6D 70 3D 32 31 0A 1B 5B 32 4A FF"
        );
    }
}
