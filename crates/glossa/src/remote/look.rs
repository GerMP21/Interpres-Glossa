// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What another computer shows. It has no control of its equipment.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::SystemTime,
};

use adw::prelude::*;
use gtk::glib;
use interpres_client::{
    ApiError, BusState, Invitation, RecordFilter, Remote, RemoteCapture, RemoteLink, RemoteState,
    RemoteStatus, StreamKind,
};
use interpres_common::session::Line;

use crate::{
    can,
    daemon::Daemon,
    edges,
    error_view::ErrorView,
    log::{LogView, Marks, Reception},
    lora, network, sensors,
    sessions::{PART, heading, record_row},
    spectrum,
    terminal::Terminal,
    text::{Protocol, fill, gettext},
    uart::padded,
    widgets::{announce_changes, column, note, scrolled, switcher, when_pressed},
};

/// Connects with the code that somebody wrote.
pub async fn connect(daemon: &Daemon, code: &str) -> Result<Remote, ApiError> {
    let invitation: Invitation = code.parse()?;
    daemon
        .run(async move { Remote::connect(&invitation).await })
        .await
}

/// The other computer.
struct Look {
    daemon: Daemon,
    remote: Remote,
    navigation: glib::WeakRef<adw::NavigationView>,
    link: Link,
    error: ErrorView,
    captures: gtk::ListBox,
    nothing: gtk::Label,
    session: adw::PreferencesGroup,
    session_row: adw::ActionRow,
    equipment: adw::PreferencesGroup,
    rows: RefCell<Vec<adw::ActionRow>>,
    shown: RefCell<Option<RemoteState>>,
}

/// How the connection is, in every page of the other computer.
struct Link {
    root: gtk::Box,
    state: gtk::Label,
    gaps: gtk::Label,
}

impl Link {
    fn new() -> Self {
        let root = padded(gtk::Orientation::Vertical);
        let state = note("");
        state.set_css_classes(&["heading"]);
        announce_changes(&state);
        let gaps = note("");
        root.append(&state);
        root.append(&gaps);
        Self { root, state, gaps }
    }

    fn show(&self, status: &RemoteStatus) {
        let name = &status.state.computer;
        let text = match &status.link {
            RemoteLink::Connected => fill(
                &gettext("You are looking at {computer}. Read only."),
                &[("computer", name)],
            ),
            RemoteLink::Interrupted { since, .. } => fill(
                &gettext(
                    "⚠ Without a connection with {computer} since {time}. What you see is old. \
                     Trying again…",
                ),
                &[("computer", name), ("time", &clock(*since))],
            ),
            RemoteLink::Ended(_) => fill(
                &gettext("⚠ The access to {computer} ended. What you see is old."),
                &[("computer", name)],
            ),
        };
        self.state.set_label(&text);
        self.state.set_visible(true);
        let gaps: Vec<_> = status
            .gaps
            .iter()
            .map(|gap| format!("{}–{}", clock(gap.from), clock(gap.to)))
            .collect();
        self.gaps.set_visible(!gaps.is_empty());
        self.gaps.set_label(&fill(
            &gettext("There was no connection at: {times}"),
            &[("times", &gaps.join(", "))],
        ));
    }

    /// Follows the connection while the page exists.
    fn follow(self, remote: &Remote) -> gtk::Box {
        let root = self.root.clone();
        let (weak, mut remote) = (root.downgrade(), remote.clone());
        glib::spawn_future_local(async move {
            while weak.upgrade().is_some() {
                self.show(&remote.status());
                remote.changed().await;
            }
        });
        root
    }
}

fn clock(time: SystemTime) -> String {
    let since = time.duration_since(SystemTime::UNIX_EPOCH);
    let seconds = since
        .ok()
        .and_then(|since| i64::try_from(since.as_secs()).ok());
    let time = seconds.and_then(|seconds| glib::DateTime::from_unix_local(seconds).ok());
    let text = time.and_then(|time| time.format("%H:%M:%S").ok());
    text.map(Into::into).unwrap_or_default()
}

/// A page of the other computer, which always says whose it is.
fn in_page(title: &str, remote: &Remote, content: &impl IsA<gtk::Widget>) -> adw::NavigationPage {
    let computer = remote.status().state.computer;
    let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
    root.append(&Link::new().follow(remote));
    content.set_vexpand(true);
    root.append(content);
    let view = adw::ToolbarView::builder().content(&root).build();
    let about = fill(
        &gettext("{computer} · read only"),
        &[("computer", &computer)],
    );
    let heading = adw::WindowTitle::new(title, &about);
    view.add_top_bar(&adw::HeaderBar::builder().title_widget(&heading).build());
    adw::NavigationPage::builder()
        .title(title)
        .child(&view)
        .build()
}

pub fn page(
    daemon: &Daemon,
    remote: Remote,
    navigation: &adw::NavigationView,
) -> adw::NavigationPage {
    let look = Rc::new(Look {
        daemon: daemon.clone(),
        remote,
        navigation: navigation.downgrade(),
        link: Link::new(),
        error: glib::Object::new(),
        captures: gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .css_classes(["boxed-list"])
            .build(),
        nothing: note(&gettext(
            "Nothing is being listened to now. It appears here when the technician starts.",
        )),
        session: adw::PreferencesGroup::builder()
            .title(gettext("Session"))
            .build(),
        session_row: adw::ActionRow::builder()
            .use_markup(false)
            .activatable(true)
            .build(),
        equipment: adw::PreferencesGroup::builder()
            .title(gettext("Equipment"))
            .build(),
        rows: RefCell::default(),
        shown: RefCell::default(),
    });
    let content = column();
    look.error.set_visible(false);
    content.append(&look.error);
    content.append(&heading(&gettext("Live")));
    content.append(&look.nothing);
    content.append(&look.captures);
    let next = gtk::Image::from_icon_name("go-next-symbolic");
    look.session_row.add_suffix(&next);
    look.session.add(&look.session_row);
    content.append(&look.session);
    content.append(&look.equipment);
    let weak = Rc::downgrade(&look);
    look.session_row.connect_activated(move |_| {
        if let Some(look) = weak.upgrade() {
            look.open_session();
        }
    });
    let computer = look.remote.status().state.computer;
    let page = in_page(&computer, &look.remote, &scrolled(&content));
    let (weak, mut remote) = (Rc::downgrade(&look), look.remote.clone());
    glib::spawn_future_local(async move {
        while let Some(look) = weak.upgrade() {
            look.update(&remote.status());
            drop(look);
            remote.changed().await;
        }
    });
    page.connect_destroy(move |_| {
        let _ = &look;
    });
    page
}

impl Look {
    fn update(self: &Rc<Self>, status: &RemoteStatus) {
        self.link.show(status);
        if let RemoteLink::Ended(error) = &status.link {
            self.error.show_error(error);
        }
        let live = status.link == RemoteLink::Connected;
        self.captures.set_sensitive(live);
        self.session_row.set_sensitive(live);
        let state = &status.state;
        if self.shown.borrow().as_ref() == Some(state) {
            return;
        }
        self.captures.remove_all();
        self.captures.set_visible(!state.captures.is_empty());
        self.nothing.set_visible(state.captures.is_empty());
        for capture in &state.captures {
            self.captures.append(&self.capture_row(capture));
        }
        self.session.set_visible(state.session.is_some());
        if let Some(session) = &state.session {
            let name = if session.name.is_empty() {
                gettext("Automatic session")
            } else {
                session.name.clone()
            };
            self.session_row.set_title(&name);
            self.session_row.set_subtitle(&session.id);
        }
        for row in self.rows.take() {
            self.equipment.remove(&row);
        }
        self.equipment.set_visible(!state.bridges.is_empty());
        for bridge in &state.bridges {
            let buses: Vec<_> = bridge
                .buses
                .iter()
                .map(|bus| {
                    let status = state.status.iter().find(|status| status.bus == bus.id);
                    let used = match status.map(|status| status.state) {
                        Some(BusState::Free) => gettext("Free"),
                        Some(BusState::InUse) => gettext("In use"),
                        Some(BusState::Degraded) => gettext("Stuck"),
                        None => gettext("Unknown"),
                    };
                    let protocol = Protocol::of_bus(&bus.protocol);
                    let name = protocol.map_or_else(|| bus.protocol.clone(), Protocol::name);
                    format!("{name}: {used}")
                })
                .collect();
            let row = adw::ActionRow::builder()
                .use_markup(false)
                .title(format!("{} · {}", bridge.model, bridge.id))
                .subtitle(buses.join("\n"))
                .build();
            self.equipment.add(&row);
            self.rows.borrow_mut().push(row);
        }
        self.shown.replace(Some(state.clone()));
    }

    fn capture_row(self: &Rc<Self>, capture: &RemoteCapture) -> adw::ActionRow {
        let about = match capture.kind {
            StreamKind::CanFrames => gettext("CAN, with its values and faults"),
            StreamKind::Bytes => gettext("Serial port"),
            StreamKind::Messages => gettext("Notifications"),
            StreamKind::Network => gettext("Network messages"),
            StreamKind::Spectrum => gettext("Radio spectrum"),
            StreamKind::RadioSensors => gettext("Radio sensors"),
            StreamKind::LoraSensors => gettext("LoRa sensors"),
            StreamKind::Edges => gettext("Edges"),
        };
        let row = adw::ActionRow::builder()
            .use_markup(false)
            .title(&capture.bus)
            .subtitle(about)
            .activatable(true)
            .build();
        row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
        let (weak, capture) = (Rc::downgrade(self), capture.clone());
        row.connect_activated(move |_| {
            if let Some(look) = weak.upgrade() {
                let capture = capture.clone();
                glib::spawn_future_local(async move { look.open(&capture).await });
            }
        });
        row
    }

    async fn open(&self, capture: &RemoteCapture) {
        let (remote, bus) = (self.remote.clone(), capture.bus.clone());
        let subscribe = async move { remote.subscribe(&bus).await };
        let Some(stream) = self.error.report(self.daemon.run(subscribe).await) else {
            return;
        };
        let content: gtk::Widget = match capture.kind {
            StreamKind::CanFrames => {
                let computer = self.remote.status().state.computer;
                can::of_another(&self.daemon, stream, &computer)
            }
            StreamKind::Bytes => {
                let terminal = Terminal::new();
                let sink = Marks::of_another().into_sink(terminal.inbox());
                let reception = Reception::start(&self.daemon, stream, sink);
                let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
                let bar = padded(gtk::Orientation::Horizontal);
                let hexadecimal = gtk::ToggleButton::with_label(&gettext("Hexadecimal"));
                bar.append(&hexadecimal);
                root.append(&bar);
                root.append(&terminal.root);
                hexadecimal.connect_toggled(glib::clone!(
                    #[strong]
                    terminal,
                    move |button| terminal.show_hex(button.is_active())
                ));
                root.connect_destroy(move |_| {
                    let _ = (&reception, &terminal);
                });
                root.upcast()
            }
            StreamKind::Spectrum => spectrum::of_another(&self.daemon, stream),
            StreamKind::RadioSensors => sensors::of_another(&self.daemon, stream),
            StreamKind::LoraSensors => lora::of_another(&self.daemon, stream),
            StreamKind::Edges => edges::of_another(&self.daemon, stream),
            kind @ (StreamKind::Messages | StreamKind::Network) => {
                let log = LogView::default();
                let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
                if kind == StreamKind::Network {
                    let as_hex = Rc::<Cell<bool>>::default();
                    network::prepare(&log, &as_hex);
                    let bar = padded(gtk::Orientation::Horizontal);
                    let hexadecimal = gtk::ToggleButton::with_label(&gettext("Hexadecimal"));
                    hexadecimal.connect_toggled(glib::clone!(
                        #[weak]
                        log,
                        move |button| {
                            as_hex.set(button.is_active());
                            log.rewrite();
                        }
                    ));
                    bar.append(&hexadecimal);
                    root.append(&bar);
                }
                let sink = Marks::of_another().into_sink(log.inbox());
                let reception = Reception::start(&self.daemon, stream, sink);
                root.append(&log);
                root.connect_destroy(move |_| {
                    let _ = &reception;
                });
                root.upcast()
            }
        };
        self.push(&in_page(&capture.bus, &self.remote, &content));
    }

    fn push(&self, page: &adw::NavigationPage) {
        if let Some(navigation) = self.navigation.upgrade() {
            navigation.push(page);
        }
    }

    fn open_session(&self) {
        let Some(session) = self.remote.status().state.session else {
            return;
        };
        let title = self.session_row.title();
        let content = Records::view(&self.daemon, &self.remote, session.id);
        self.push(&in_page(&title, &self.remote, &content));
    }
}

/// The records of the session that the other computer shows.
struct Records {
    daemon: Daemon,
    remote: Remote,
    session: String,
    error: ErrorView,
    rows: gtk::ListBox,
    nothing: gtk::Label,
    filter: Cell<RecordFilter>,
    last: Cell<u64>,
    /// Only the answer to the last question is shown.
    reading: Cell<u64>,
}

impl Records {
    fn view(daemon: &Daemon, remote: &Remote, session: String) -> gtk::Widget {
        let records = Rc::new(Self {
            daemon: daemon.clone(),
            remote: remote.clone(),
            session,
            error: glib::Object::new(),
            rows: gtk::ListBox::builder()
                .selection_mode(gtk::SelectionMode::None)
                .css_classes(["boxed-list"])
                .build(),
            nothing: note(""),
            filter: Cell::default(),
            last: Cell::default(),
            reading: Cell::default(),
        });
        let content = column();
        let choice = gtk::Stack::new();
        let filters = [
            ("all", gettext("All"), RecordFilter::All),
            ("writes", gettext("Writes"), RecordFilter::Writes),
            ("problems", gettext("Problems"), RecordFilter::Problems),
        ];
        for (name, _, _) in &filters {
            choice.add_named(&gtk::Box::default(), Some(*name));
        }
        let names: Vec<_> = filters
            .iter()
            .map(|(name, title, _)| (*name, title.clone()))
            .collect();
        content.append(&switcher(&choice, &names));
        let weak = Rc::downgrade(&records);
        choice.connect_visible_child_name_notify(move |choice| {
            let name = choice.visible_child_name();
            let found = filters
                .iter()
                .find(|(own, _, _)| Some(*own) == name.as_deref());
            if let (Some(records), Some((_, _, filter))) = (weak.upgrade(), found) {
                records.filter.set(*filter);
                records.last.set(0);
                records.rows.remove_all();
                glib::spawn_future_local(async move { records.read().await });
            }
        });
        records.error.set_visible(false);
        content.append(&records.error);
        content.append(&records.nothing);
        records.rows.set_visible(false);
        content.append(&records.rows);
        let more = gtk::Button::with_label(&gettext("Look for more"));
        when_pressed(&more, &records, async |records| records.read().await);
        content.append(&more);
        let first = Rc::clone(&records);
        glib::spawn_future_local(async move { first.read().await });
        let root = scrolled(&content);
        root.connect_destroy(move |_| {
            let _ = &records;
        });
        root.upcast()
    }

    /// Adds the records after the last one.
    async fn read(&self) {
        let number = self.reading.get() + 1;
        self.reading.set(number);
        let (remote, session) = (self.remote.clone(), self.session.clone());
        let (last, filter) = (self.last.get(), self.filter.get());
        let read = async move {
            let count = u32::try_from(PART).unwrap_or(u32::MAX);
            remote.session_records(&session, last, count, filter).await
        };
        let result: Result<Vec<Line>, _> = self.daemon.run(read).await;
        if self.reading.get() != number {
            return;
        }
        let lines = self.error.report(result).unwrap_or_default();
        for line in &lines {
            self.rows.append(&record_row(line));
        }
        if let Some(line) = lines.last() {
            self.last.set(line.seq);
        }
        let empty = self.rows.first_child().is_none();
        self.rows.set_visible(!empty);
        self.nothing.set_label(&gettext("There is nothing here."));
        self.nothing.set_visible(empty);
    }
}
