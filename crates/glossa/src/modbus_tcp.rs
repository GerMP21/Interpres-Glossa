// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Modbus over the network. There is nothing to listen to here: it only reads, after
//! the user confirms one device, and there is nothing to write a register.

use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    rc::Rc,
    time::Duration,
};

use adw::prelude::*;
use gtk::glib;
use interpres_client::{ApiError, Client, ErrorCode, ModbusDevice, ModbusRequest};
use interpres_common::command;
use interpres_decoders::modbus::{DIRECT_UNIT, Data, ReadRequest, TcpRequest};

use crate::{
    daemon::Daemon,
    error_view::ErrorView,
    live_list::{Entry, LiveList},
    registers::{Place, Registers, describe_request, spin, values, whole, whole16},
    text::{fill, gettext},
    uart::padded,
    widgets::{
        CommandLine, action_button, announce_changes, ask, column, note, scrolled, switcher,
        when_left, when_pressed,
    },
};

/// The unit is another field, so the requests of the form have any device.
const ANY_DEVICE: u8 = 1;
/// How long a device has to answer.
const ANSWER: Duration = Duration::from_secs(1);

/// A device that the user confirmed. It closes with this.
struct Connection {
    daemon: Daemon,
    device: ModbusDevice,
}

impl Drop for Connection {
    fn drop(&mut self) {
        let bus = std::mem::take(&mut self.device.bus);
        self.daemon.send(|client| async move {
            let _ = client.modbus_tcp_close(&bus).await;
        });
    }
}

struct View {
    daemon: Daemon,
    root: gtk::Box,
    error: ErrorView,
    icon: gtk::Image,
    indicator: gtk::Label,
    /// Why the last reading has no values.
    reason: gtk::Label,
    disconnect: gtk::Button,
    address: adw::EntryRow,
    unit: adw::SpinRow,
    registers: Rc<Registers>,
    problem: gtk::Label,
    read: gtk::Button,
    command: CommandLine,
    repeat: adw::SwitchRow,
    interval: adw::SpinRow,
    values: Rc<LiveList<Place>>,
    rows: RefCell<BTreeMap<Place, Entry>>,
    connection: RefCell<Option<Connection>>,
    /// Whether it is connecting or waiting for an answer.
    busy: Cell<bool>,
}

/// The page to read a device of the network.
#[must_use]
pub fn page(daemon: &Daemon) -> adw::NavigationPage {
    let label = |class: &str| {
        gtk::Label::builder()
            .xalign(0.0)
            .wrap(true)
            .wrap_mode(gtk::pango::WrapMode::WordChar)
            .css_classes([class])
            .build()
    };
    let unit = spin(&gettext("Unit"), 0.0, f64::from(DIRECT_UNIT));
    unit.set_value(f64::from(DIRECT_UNIT));
    unit.set_subtitle(&gettext(
        "255 if the device is directly on the network, or the one behind a gateway",
    ));
    let view = Rc::new(View {
        daemon: daemon.clone(),
        root: gtk::Box::new(gtk::Orientation::Vertical, 0),
        error: glib::Object::new(),
        icon: gtk::Image::builder().valign(gtk::Align::Start).build(),
        indicator: label("heading"),
        reason: label("body"),
        disconnect: action_button("media-playback-stop-symbolic", &gettext("Disconnect")),
        address: adw::EntryRow::builder()
            .title(gettext("Address, such as 192.168.1.50"))
            .build(),
        unit,
        registers: Registers::new(),
        problem: label("caption"),
        read: action_button("document-edit-symbolic", &gettext("Read: transmits…")),
        command: CommandLine::new(),
        repeat: adw::SwitchRow::builder()
            .title(gettext("Repeat"))
            .subtitle(gettext("It stops after an error or when you leave"))
            .build(),
        interval: spin(&gettext("Every, in seconds"), 1.0, 3600.0),
        values: LiveList::new(&gettext("Values")),
        rows: RefCell::default(),
        connection: RefCell::default(),
        busy: Cell::default(),
    });
    view.build();
    view.connect();
    let toolbar = adw::ToolbarView::builder().content(&view.root).build();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    let page = adw::NavigationPage::builder()
        .title("Modbus TCP")
        .tag("modbus-tcp")
        .child(&toolbar)
        .build();
    // The window keeps the page to return to it, but the device must be free.
    let weak = Rc::downgrade(&view);
    when_left(&page, move || {
        if let Some(view) = weak.upgrade() {
            view.leave();
        }
    });
    let weak = Rc::downgrade(&view);
    page.connect_destroy(move |_| {
        let _ = &view;
    });
    daemon.follow(&page, move |_, state| {
        if let Some(view) = weak.upgrade() {
            if state.equipment().is_none() {
                view.leave();
            }
            view.check();
        }
    });
    page
}

impl View {
    fn build(self: &Rc<Self>) {
        let top = padded(gtk::Orientation::Vertical);
        self.error.set_visible(false);
        top.append(&self.error);
        let state = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        self.icon
            .set_accessible_role(gtk::AccessibleRole::Presentation);
        self.indicator.set_hexpand(true);
        state.append(&self.icon);
        state.append(&self.indicator);
        self.disconnect.set_valign(gtk::Align::Center);
        state.append(&self.disconnect);
        top.append(&state);
        self.reason.set_visible(false);
        top.append(&self.reason);
        announce_changes(&self.indicator);
        announce_changes(&self.reason);
        let tabs = gtk::Stack::builder().vexpand(true).build();
        tabs.add_named(&self.form(), Some("read"));
        tabs.add_named(&self.values.root, Some("values"));
        top.append(&switcher(
            &tabs,
            &[("read", gettext("Read")), ("values", gettext("Values"))],
        ));
        self.root.append(&top);
        self.root.append(&tabs);
        self.show_values();
        self.show_state();
    }

    fn form(&self) -> gtk::Widget {
        let content = column();
        let warning = adw::PreferencesGroup::new();
        let row = adw::ActionRow::builder()
            .title(gettext("Reading transmits"))
            .subtitle(gettext(
                "It sends requests to the device. Glossa cannot know who else uses it: check \
                 that it accepts one more connection. Some devices also change when they are \
                 read: check the manual.",
            ))
            .build();
        row.add_prefix(&gtk::Image::from_icon_name("dialog-warning-symbolic"));
        warning.add(&row);
        content.append(&warning);
        let what = adw::PreferencesGroup::new();
        what.add(&self.address);
        what.add(&self.unit);
        self.registers.add_to(&what);
        content.append(&what);
        content.append(&self.problem);
        self.read.add_css_class("destructive-action");
        content.append(&self.read);
        content.append(&self.command.root);
        let again = adw::PreferencesGroup::new();
        again.add(&self.repeat);
        again.add(&self.interval);
        content.append(&again);
        content.append(&self.registers.add_button(&self.problem));
        content.append(&note(&gettext(
            "A map is a text file with the registers of a device, from its manual. The \
             documentation of Modbus has an example.",
        )));
        scrolled(&content).upcast()
    }

    fn connect(self: &Rc<Self>) {
        when_pressed(&self.read, self, async |view| view.read().await);
        when_pressed(&self.disconnect, self, async |view| view.leave());
        let weak = Rc::downgrade(self);
        let check = move || {
            if let Some(view) = weak.upgrade() {
                view.check();
            }
        };
        self.registers.when_changed(check.clone());
        let own = check.clone();
        self.address.connect_changed(move |_| own());
        let own = check.clone();
        self.unit.connect_value_notify(move |_| own());
        check();
        let weak = Rc::downgrade(self);
        self.repeat.connect_active_notify(move |repeat| {
            if let Some(view) = weak.upgrade() {
                view.show_state();
                if repeat.is_active() {
                    glib::spawn_future_local(async move { view.repeat().await });
                }
            }
        });
        let weak = Rc::downgrade(self);
        self.interval.connect_value_notify(move |_| {
            if let Some(view) = weak.upgrade() {
                view.show_state();
            }
        });
    }

    /// Closes the connection, and with it any repetition.
    fn leave(&self) {
        self.connection.take();
        self.show_state();
    }

    /// Always says whether it transmits, to whom and how often.
    fn show_state(&self) {
        let connection = self.connection.borrow();
        let device = connection.as_ref().map(|own| &own.device);
        let (icon, text) = match device {
            None => (
                "security-high-symbolic",
                gettext("Not connected: sends nothing"),
            ),
            Some(device) => {
                let text = if self.repeat.is_active() {
                    gettext("Reading {address}, unit {unit}, every {n} s: transmits")
                } else {
                    gettext("Connected to {address}, unit {unit}: transmits when you read")
                };
                let every = whole16(self.interval.value()).to_string();
                let values = [
                    ("address", &*device.address),
                    ("unit", &*device.unit.to_string()),
                    ("n", &*every),
                ];
                ("document-edit-symbolic", fill(&text, &values))
            }
        };
        self.icon.set_icon_name(Some(icon));
        self.indicator.set_label(&text);
        let connected = device.is_some();
        if connected {
            self.indicator.add_css_class("warning");
        } else {
            self.indicator.remove_css_class("warning");
        }
        self.disconnect.set_visible(connected);
        // Each device has its own confirmation.
        self.address.set_sensitive(!connected);
        self.unit.set_sensitive(!connected);
        self.repeat.set_sensitive(connected);
        self.interval.set_sensitive(connected);
        drop(connection);
        if !connected {
            self.repeat.set_active(false);
        }
    }

    /// What to ask, or why it is not possible.
    fn requests(&self) -> Result<Vec<ReadRequest>, String> {
        let (_, requests) = self.registers.requests(ANY_DEVICE)?;
        for request in &requests {
            TcpRequest::new(whole(self.unit.value()), *request)?;
        }
        Ok(requests)
    }

    fn check(&self) {
        let by_hand = self.registers.by_hand();
        let requests = self.requests();
        let address = self.address.text().trim().to_owned();
        let ready = self.daemon.state().equipment().is_some() && !address.is_empty();
        self.read
            .set_sensitive(ready && requests.is_ok() && !self.busy.get());
        let command = match &requests {
            // A map is a file, and may need several requests.
            Ok(requests) if by_hand && !address.is_empty() => {
                command::modbus_tcp_read(&address, whole(self.unit.value()), &requests[0])
            }
            _ => String::new(),
        };
        self.command.show(&command);
        self.problem.set_label(&match &requests {
            Err(problem) => problem.clone(),
            Ok(requests) => {
                let described = requests.iter().map(describe_request);
                described.collect::<Vec<_>>().join("\n")
            }
        });
    }

    fn explain(&self, reason: &str) {
        self.reason.set_label(reason);
        self.reason.set_visible(!reason.is_empty());
    }

    async fn read(self: &Rc<Self>) {
        if self.busy.get() || (self.connection.borrow().is_none() && !self.prepare().await) {
            return;
        }
        self.transfer().await;
    }

    /// Shows what will be done, and connects if the user confirms it.
    async fn prepare(self: &Rc<Self>) -> bool {
        let Ok(requests) = self.requests() else {
            return false;
        };
        let address = self.address.text().trim().to_owned();
        let unit = whole(self.unit.value());
        let described: Vec<_> = requests.iter().map(describe_request).collect();
        let mut text = fill(
            &gettext(
                "{address}, unit {unit}\n{registers}\n\nThis sends requests to the device. \
                 Glossa cannot know who else uses it, and a device that accepts few connections \
                 can leave out its usual system. Then the system asks for its own confirmation.",
            ),
            &[
                ("address", &*address),
                ("unit", &*unit.to_string()),
                ("registers", &*described.join("\n")),
            ],
        );
        if unit != DIRECT_UNIT {
            text += "\n\n";
            text += &gettext(
                "With this unit, a gateway can pass the requests to a serial network that has \
                 another master.",
            );
        }
        let title = gettext("Send requests to this device?");
        if !ask(&self.root, &title, &text, &gettext("Connect and read")).await {
            return false;
        }
        self.explain("");
        self.busy.set(true);
        self.check();
        let connect =
            |client: Client| async move { client.modbus_tcp_connect(&address, unit).await };
        let connected = self.daemon.call(connect).await;
        self.busy.set(false);
        let device = self.error.report(connected);
        let connection = device.map(|device| Connection {
            daemon: self.daemon.clone(),
            device,
        });
        // The user could leave while the system asked. Then it closes again.
        let connection = connection.filter(|_| self.root.is_mapped());
        let connected = connection.is_some();
        self.connection.replace(connection);
        self.show_state();
        self.check();
        connected
    }

    /// Asks once for everything that was chosen. Returns whether it was all read.
    async fn transfer(self: &Rc<Self>) -> bool {
        let bus = self
            .connection
            .borrow()
            .as_ref()
            .map(|own| own.device.bus.clone());
        let (Some(bus), Ok((map, requests))) = (bus, self.registers.requests(ANY_DEVICE)) else {
            return false;
        };
        if self.busy.replace(true) {
            return false;
        }
        self.check();
        self.rows.borrow_mut().clear();
        self.explain("");
        self.error.report(Ok(()));
        let mut good = true;
        for request in requests {
            match self.ask_device(&bus, &request).await {
                Ok(data) => {
                    let rows = values(map.as_ref(), &request, &data);
                    self.rows.borrow_mut().extend(rows);
                }
                Err(error) => {
                    good = false;
                    self.failed(error);
                    break;
                }
            }
        }
        self.show_values();
        self.busy.set(false);
        self.check();
        good
    }

    fn failed(&self, error: ApiError) {
        self.repeat.set_active(false);
        match error.code {
            // The device refused, or nothing was sent. The connection is still good.
            ErrorCode::BusFailure | ErrorCode::Unsupported => self.explain(&error.message),
            _ => {
                self.leave();
                self.error.report::<()>(Err(error));
            }
        }
    }

    /// Sends one request, once.
    async fn ask_device(&self, bus: &str, request: &ReadRequest) -> Result<Data, ApiError> {
        let asked = ModbusRequest {
            device: whole(self.unit.value()),
            function: request.function().code(),
            start: request.start(),
            count: request.count(),
            wait_ms: u32::try_from(ANSWER.as_millis()).unwrap_or(u32::MAX),
        };
        let bus = bus.to_owned();
        let read = |client: Client| async move { client.modbus_tcp_read(&bus, &asked).await };
        let answer = self.daemon.call(read).await?;
        let start = request.start();
        Ok(if answer.bits.is_empty() {
            let values = answer.registers;
            Data::Registers { start, values }
        } else {
            let values = answer.bits;
            Data::Bits { start, values }
        })
    }

    /// Reads again until something fails or nobody looks.
    async fn repeat(self: &Rc<Self>) {
        while self.repeat.is_active() {
            let seconds = u64::from(whole16(self.interval.value()).max(1));
            glib::timeout_future(Duration::from_secs(seconds)).await;
            let wanted = self.repeat.is_active() && self.root.is_mapped();
            if !wanted || !self.transfer().await {
                self.repeat.set_active(false);
            }
        }
    }

    fn show_values(&self) {
        let nothing = gettext("Nothing was read yet.");
        let rows = self.rows.borrow().clone();
        self.values.update(rows, &nothing, |place| {
            let rows = self.rows.borrow();
            let entry = rows.get(place)?;
            Some(format!(
                "{}\n{}\n{}",
                entry.title, entry.value, entry.details
            ))
        });
    }
}
