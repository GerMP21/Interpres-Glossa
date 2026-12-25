// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! CAN, J1939 and ISOBUS. It only listens: there is nothing here to send a frame.

mod traffic;

use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    fmt::Write as _,
    rc::Rc,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use adw::prelude::*;
use gtk::glib;
use interpres_client::{ApiError, CanPort, LiveStream, TimeSource};
use interpres_decoders::{
    can::{Activity, Frame},
    isobus::Name,
    j1939::{ACTIVE_FAULTS, Definition, Fault, Lamp, Table, Value},
};

use crate::{
    bus_page::BusPage,
    daemon::Daemon,
    live_list::{Entry, LiveList},
    log::{LogView, Marks, Reception, hex, now_ns},
    names::translated,
    text::{fill, gettext},
    widgets::{
        action_button, announce_changes, column, name_field, note, scrolled, switcher, when_pressed,
    },
};
use traffic::{Content, Gap, Id, Route, Traffic, is_faults};

/// Faster than this, nobody can read it.
const REFRESH: Duration = Duration::from_millis(100);
/// How long a change stays marked.
const RECENT_NS: u64 = 2_000_000_000;
/// After this, a value says how old it is.
const OLD_NS: u64 = 3_000_000_000;
/// Bytes of an unknown message in its row. The details have all of them.
const SAMPLE: usize = 16;

const BITRATES: [u32; 8] = [
    250_000, 500_000, 125_000, 1_000_000, 100_000, 50_000, 20_000, 10_000,
];

/// A row of the summary: unknown messages go after every parameter.
type Parameter = (bool, u8, Route, usize);

/// A row of the faults.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct FaultKey {
    group: u32,
    source: u8,
    /// 0 for the state of the device, and then its faults in order.
    position: usize,
}

/// A row about who is on the bus.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Member {
    Conflict(u8),
    Node(u8),
    Unanswered(usize),
}

struct View {
    page: glib::WeakRef<BusPage>,
    screens: gtk::Stack,
    bitrate: adw::ComboRow,
    start: gtk::Button,
    indicator: gtk::Label,
    icon: gtk::Image,
    status: gtk::Label,
    tabs: gtk::Stack,
    summary: Rc<LiveList<Parameter>>,
    faults: Rc<LiveList<FaultKey>>,
    faults_state: gtk::Label,
    members: Rc<LiveList<Member>>,
    ids: Rc<LiveList<Id>>,
    filter: gtk::SearchEntry,
    log: LogView,
    table: Table,
    traffic: Arc<Mutex<Traffic>>,
    /// Nothing for another computer, which does not say it.
    time_source: Cell<Option<TimeSource>>,
    reception: RefCell<Option<Reception>>,
    /// Whether the last picture was already shown.
    finished: Cell<bool>,
}

fn lock(traffic: &Mutex<Traffic>) -> MutexGuard<'_, Traffic> {
    traffic.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Fills the page of a bus.
#[must_use]
pub fn view(page: &BusPage) -> gtk::Widget {
    let view = View::new(page.downgrade());
    view.screens.add_named(&view.preparation(), Some("start"));
    view.screens.add_named(&view.monitor(), Some("monitor"));
    let group = adw::PreferencesGroup::builder()
        .title(gettext("Bus"))
        .build();
    group.add(&view.bitrate);
    page.add_settings(&group);
    let summarize = |page: &BusPage, chosen: &adw::ComboRow| {
        let speed = BITRATES[chosen.selected() as usize % BITRATES.len()] / 1000;
        page.summarize(&format!("{speed} kbit/s"));
    };
    summarize(page, &view.bitrate);
    view.bitrate.connect_selected_notify(glib::clone!(
        #[weak]
        page,
        move |chosen| summarize(&page, chosen)
    ));
    when_pressed(&view.start, &view, async |view| view.listen().await);
    let weak = Rc::downgrade(&view);
    page.lease().daemon().follow(page, move |page, _| {
        if let Some(view) = weak.upgrade() {
            view.start.set_sensitive(page.is_ready());
        }
    });
    let screens = view.screens.clone();
    page.keep(view);
    screens.upcast()
}

/// The same for what another computer listens to. It ends with the widget.
#[must_use]
pub fn of_another(daemon: &Daemon, stream: LiveStream, computer: &str) -> gtk::Widget {
    let view = View::new(glib::WeakRef::new());
    view.screens.add_named(&view.monitor(), Some("monitor"));
    view.begin(daemon, stream, None);
    view.indicator.set_label(&fill(
        &gettext("What {computer} hears"),
        &[("computer", computer)],
    ));
    view.icon.set_icon_name(Some("view-reveal-symbolic"));
    let screens = view.screens.clone();
    screens.connect_destroy(move |_| {
        let _ = &view;
    });
    screens.upcast()
}

impl View {
    fn new(page: glib::WeakRef<BusPage>) -> Rc<Self> {
        let names: Vec<_> = BITRATES
            .iter()
            .map(|bitrate| (bitrate / 1000).to_string())
            .collect();
        let names: Vec<_> = names.iter().map(String::as_str).collect();
        let label = |class: &str| {
            gtk::Label::builder()
                .xalign(0.0)
                .wrap(true)
                .wrap_mode(gtk::pango::WrapMode::WordChar)
                .css_classes([class])
                .build()
        };
        let faults_state = label("heading");
        faults_state.set_margin_start(12);
        faults_state.set_margin_end(12);
        faults_state.set_margin_bottom(6);
        let view = Rc::new(View {
        page,
        screens: gtk::Stack::new(),
        bitrate: adw::ComboRow::builder()
            .title(gettext("Speed, in kbit/s"))
            .subtitle(gettext(
                "J1939 uses 250 or 500 kbit/s, and ISOBUS 250. A wrong one does not disturb the \
                 bus, but only errors arrive.",
            ))
            .model(&gtk::StringList::new(&names))
            .build(),
        start: action_button("media-playback-start-symbolic", &gettext("Listen")),
        indicator: label("heading"),
        icon: gtk::Image::new(),
        status: label("caption"),
        tabs: gtk::Stack::builder().vexpand(true).build(),
        summary: LiveList::new(&gettext("Summary")),
        faults: LiveList::new(&gettext("Faults")),
        faults_state,
        members: LiveList::new(&gettext("Devices")),
        ids: LiveList::new(&gettext("Traffic")),
        filter: gtk::SearchEntry::builder()
            .placeholder_text(gettext("Part of an identifier"))
            .hexpand(true)
            .build(),
        log: LogView::default(),
        table: Table::base(),
        traffic: Arc::new(Mutex::new(Traffic::new(now_ns()))),
        time_source: Cell::default(),
        reception: RefCell::default(),
        finished: Cell::new(true),
    });
        view.log.set_format(Rc::new(describe_frame));
        let weak = Rc::downgrade(&view);
        glib::timeout_add_local(REFRESH, move || {
            let Some(view) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            view.refresh();
            glib::ControlFlow::Continue
        });
        view
    }
}

fn describe_frame(data: &[u8]) -> String {
    let Some(frame) = Frame::decode(data) else {
        return hex(data);
    };
    if let Some(error) = frame.error_text() {
        return fill(&gettext("Error report: {error}"), &[("error", &error)]);
    }
    format!("{}  {}", frame.id_text(), contents(&frame))
}

fn contents(frame: &Frame) -> String {
    if frame.is_remote() {
        gettext("remote request")
    } else {
        hex(frame.data())
    }
}

impl View {
    /// What to check before connecting.
    fn preparation(&self) -> gtk::Widget {
        let content = column();
        let reminder = adw::PreferencesGroup::builder()
            .title(gettext("Before connecting to machinery"))
            .build();
        for (title, text) in [
            (
                gettext("Use an adapter with galvanic isolation"),
                gettext(
                    "Without it, a difference between grounds in a 12 V or 24 V machine can \
                     destroy the adapter, this computer and the modules. Glossa cannot tell \
                     whether yours has it.",
                ),
            ),
            (
                gettext("Disconnect the termination of the adapter"),
                gettext("The machine already has 120 Ω at each end of its bus."),
            ),
            (
                gettext("Close other programs that use the adapter"),
                gettext("Glossa only listens, but it cannot stop another program from sending."),
            ),
        ] {
            let row = adw::ActionRow::builder()
                .use_markup(false)
                .title(title)
                .subtitle(text)
                .build();
            row.add_prefix(&gtk::Image::from_icon_name("dialog-warning-symbolic"));
            reminder.add(&row);
        }
        content.append(&reminder);
        self.start.add_css_class("suggested-action");
        content.append(&self.start);
        content.append(&note(&gettext(
            "The adapter is only used if its driver confirms the listen-only mode, in which it \
             does not even acknowledge what it receives.",
        )));
        scrolled(&content).upcast()
    }

    fn monitor(self: &Rc<Self>) -> gtk::Widget {
        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        let bar = gtk::Box::builder()
            .spacing(12)
            .margin_top(6)
            .margin_start(12)
            .margin_end(12)
            .build();
        let stop = gtk::Button::builder()
            .icon_name("media-playback-stop-symbolic")
            .tooltip_text(gettext("Stop listening"))
            .valign(gtk::Align::Center)
            .build();
        when_pressed(&stop, self, async |view| view.stop().await);
        // What another computer hears only ends there.
        stop.set_visible(self.page.upgrade().is_some());
        bar.append(&stop);
        let states = gtk::Box::new(gtk::Orientation::Vertical, 0);
        self.status.add_css_class("numeric");
        let state = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        self.icon.set_valign(gtk::Align::Start);
        self.icon
            .set_accessible_role(gtk::AccessibleRole::Presentation);
        state.append(&self.icon);
        state.append(&self.indicator);
        announce_changes(&self.indicator);
        states.append(&state);
        states.append(&self.status);
        bar.append(&states);
        root.append(&bar);

        let faults = gtk::Box::new(gtk::Orientation::Vertical, 0);
        faults.append(&self.faults_state);
        faults.append(&self.faults.root);
        let members = gtk::Box::new(gtk::Orientation::Vertical, 0);
        members.append(&self.members.root);
        let help = note(&gettext(
            "Devices usually say their name only when they start, so an unknown name is not a \
             problem.",
        ));
        for side in [
            gtk::Widget::set_margin_start,
            gtk::Widget::set_margin_end,
            gtk::Widget::set_margin_bottom,
            gtk::Widget::set_margin_top,
        ] {
            side(help.upcast_ref(), 12);
        }
        members.append(&help);
        self.tabs.add_named(&self.summary.root, Some("summary"));
        self.tabs.add_named(&faults, Some("faults"));
        self.tabs.add_named(&members, Some("devices"));
        self.tabs.add_named(&self.traffic_tab(), Some("traffic"));
        let choice = switcher(
            &self.tabs,
            &[
                ("summary", gettext("Summary")),
                ("faults", gettext("Faults")),
                ("devices", gettext("Devices")),
                ("traffic", gettext("Traffic")),
            ],
        );
        choice.set_margin_top(6);
        choice.set_margin_bottom(6);
        choice.set_margin_start(12);
        choice.set_margin_end(12);
        root.append(&choice);
        root.append(&self.tabs);
        let weak = Rc::downgrade(self);
        self.tabs.connect_visible_child_notify(move |_| {
            if let Some(view) = weak.upgrade() {
                view.show();
            }
        });
        root.upcast()
    }

    /// The table of identifiers, and every frame in order.
    fn traffic_tab(self: &Rc<Self>) -> gtk::Widget {
        let table = gtk::Box::new(gtk::Orientation::Vertical, 6);
        name_field(&self.filter, &gettext("Part of an identifier"));
        self.filter.set_margin_start(12);
        self.filter.set_margin_end(12);
        table.append(&self.filter);
        table.append(&self.ids.root);
        let weak = Rc::downgrade(self);
        self.filter.connect_search_changed(move |_| {
            if let Some(view) = weak.upgrade() {
                view.show();
            }
        });
        let views = gtk::Stack::builder().vexpand(true).build();
        views.add_named(&table, Some("ids"));
        views.add_named(&self.log, Some("log"));
        let choice = switcher(
            &views,
            &[
                ("ids", gettext("By identifier")),
                ("log", gettext("In order")),
            ],
        );
        choice.set_margin_start(12);
        choice.set_margin_end(12);
        let root = gtk::Box::new(gtk::Orientation::Vertical, 6);
        root.append(&choice);
        root.append(&views);
        root.upcast()
    }

    async fn listen(&self) {
        let Some(page) = self.page.upgrade() else {
            return;
        };
        let bitrate = BITRATES[self.bitrate.selected() as usize % BITRATES.len()];
        let Some((port, stream)) = page.report(open(&page, bitrate).await) else {
            return;
        };
        self.begin(page.lease().daemon(), stream, Some(port.time_source));
        // The daemon only answers after the driver confirmed the mode twice.
        self.indicator.set_label(&fill(
            &gettext("Listen-only, confirmed · {speed} kbit/s"),
            &[("speed", &(f64::from(port.bitrate) / 1000.0).to_string())],
        ));
        self.indicator.remove_css_class("error");
        self.icon.set_icon_name(Some("security-high-symbolic"));
        self.screens.set_visible_child_name("monitor");
        page.lock_settings(Some(&gettext("Stop listening to change these settings.")));
    }

    /// Without a source of the times, the traffic is of another computer.
    fn begin(&self, daemon: &Daemon, stream: LiveStream, time_source: Option<TimeSource>) {
        self.log.clear();
        let another = time_source.is_none();
        let (new, marks) = if another {
            (Traffic::of_another(now_ns()), Marks::of_another())
        } else {
            (Traffic::new(now_ns()), Marks::default())
        };
        *lock(&self.traffic) = new;
        self.time_source.set(time_source);
        let traffic = Arc::clone(&self.traffic);
        let mut sink = marks.into_sink(self.log.inbox());
        let reception = Reception::start(daemon, stream, move |record| {
            let mut traffic = lock(&traffic);
            if another {
                traffic.compare_clocks(&record, now_ns());
            }
            traffic.record(&record);
            drop(traffic);
            sink(record);
        });
        self.reception.replace(Some(reception));
        self.finished.set(false);
        self.show();
    }

    async fn stop(&self) {
        self.reception.take();
        self.finished.set(true);
        self.screens.set_visible_child_name("start");
        if let Some(page) = self.page.upgrade() {
            page.lock_settings(None);
            let _ = page.release().await;
        }
    }

    fn refresh(&self) {
        if self.finished.get() || !self.tabs.is_mapped() {
            return;
        }
        lock(&self.traffic).advance(now_ns());
        self.show();
        if let Some(reason) = &lock(&self.traffic).ended {
            self.finished.set(true);
            if let Some(page) = self.page.upgrade() {
                page.lock_settings(None);
            }
            self.indicator.set_label(&fill(
                &gettext("Not listening. The capture closed, and this is what was heard: {reason}"),
                &[("reason", reason)],
            ));
            self.indicator.add_css_class("error");
            self.icon.set_icon_name(Some("dialog-warning-symbolic"));
        }
    }

    /// Writes the visible tab.
    fn show(&self) {
        let traffic = lock(&self.traffic);
        self.status.set_label(&status(&traffic));
        let silent = traffic.statistics.frames() == 0;
        let nothing = if silent {
            gettext("No traffic. Check the wiring, the speed and that the equipment is on.")
        } else {
            gettext("Nothing here yet.")
        };
        match self.tabs.visible_child_name().as_deref() {
            Some("faults") => {
                self.faults_state.set_label(&faults_state(&traffic));
                let entries = self.fault_rows(&traffic);
                self.faults.update(entries, "", |_| None);
            }
            Some("devices") => {
                let entries = member_rows(&traffic);
                self.members.update(entries, &nothing, |_| None);
            }
            Some("traffic") => {
                let wanted = self.filter.text().to_uppercase();
                let entries = traffic
                    .statistics
                    .activities()
                    .filter(|activity| activity.last.id_text().contains(wanted.trim()))
                    .map(|activity| id_row(&traffic, activity))
                    .collect();
                self.ids
                    .update(entries, &nothing, |id| self.explain_id(&traffic, *id));
            }
            _ => {
                let entries = self.parameter_rows(&traffic);
                self.summary.update(entries, &nothing, |key| {
                    self.explain_parameter(&traffic, *key)
                });
            }
        }
    }

    fn parameter_rows(&self, traffic: &Traffic) -> BTreeMap<Parameter, Entry> {
        let mut rows = BTreeMap::new();
        for (route, heard) in &traffic.messages {
            if is_faults(route.0) {
                continue;
            }
            let recent = traffic.since(heard.changed_ns) < RECENT_NS;
            let mut place = fill(
                &gettext("device {address} · PGN {pgn}"),
                &[
                    ("address", &format!("{:02X}", route.1)),
                    ("pgn", &route.0.to_string()),
                ],
            );
            place += &age(traffic, heard.time_ns);
            let definitions = self.table.of(route.0);
            if definitions.is_empty() {
                let (value, details) = match &heard.content {
                    Content::Complete(data) => (gettext("unknown"), sample(data)),
                    Content::Incomplete(gap) => (gettext("incomplete"), describe_gap(gap)),
                };
                let entry = Entry {
                    title: format!("PGN {}", route.0),
                    value,
                    details: format!("{place}\n{details}"),
                    recent,
                    dim: true,
                };
                rows.insert((true, route.1, *route, 0), entry);
            }
            for (index, definition) in definitions.iter().enumerate() {
                let (value, dim) = match &heard.content {
                    Content::Complete(data) => value(definition, data),
                    Content::Incomplete(_) => (gettext("incomplete"), true),
                };
                let mut details = format!("SPN {} · {place}", definition.spn);
                if !definition.is_verified() {
                    details += &format!(" · {}", gettext("not verified"));
                }
                let entry = Entry {
                    title: translated(&definition.name),
                    value,
                    details,
                    recent,
                    dim,
                };
                rows.insert((false, route.1, *route, index), entry);
            }
        }
        rows
    }

    fn explain_parameter(&self, traffic: &Traffic, key: Parameter) -> Option<String> {
        let (unknown, _, route, index) = key;
        let heard = traffic.messages.get(&route)?;
        let mut text = match &heard.content {
            Content::Complete(data) => fill(&gettext("Bytes: {bytes}"), &[("bytes", &hex(data))]),
            Content::Incomplete(gap) => describe_gap(gap),
        };
        if unknown {
            text += &format!(
                "\n{}",
                gettext("There is no public definition of this message, so it is not interpreted.")
            );
        } else if let Some(definition) = self.table.of(route.0).get(index) {
            let sources = definition.sources.join("\n");
            text += &format!("\n{}\n{sources}", gettext("Defined in:"));
        }
        Some(text)
    }

    fn explain_id(&self, traffic: &Traffic, id: Id) -> Option<String> {
        let activity = traffic
            .statistics
            .activities()
            .find(|activity| (activity.last.is_extended(), activity.last.id()) == id)?;
        let frame = &activity.last;
        let mut text = format!("{}  {}", frame.id_text(), contents(frame));
        if let Some(header) = interpres_decoders::j1939::Header::of(frame) {
            let to = header
                .destination
                .map_or_else(|| gettext("everybody"), |address| format!("{address:02X}"));
            text += "\n";
            text += &fill(
                &gettext(
                    "As J1939: PGN {pgn}, from {source} to {destination}, priority {priority}",
                ),
                &[
                    ("pgn", &header.pgn.to_string()),
                    ("source", &format!("{:02X}", header.source)),
                    ("destination", &to),
                    ("priority", &header.priority.to_string()),
                ],
            );
        }
        if let Some(source) = self.time_source.get() {
            text += "\n";
            text += &match source {
                TimeSource::Adapter => gettext("Times from the clock of the adapter"),
                TimeSource::System => gettext("Times from the computer, less precise"),
            };
        }
        Some(text)
    }

    fn fault_rows(&self, traffic: &Traffic) -> BTreeMap<FaultKey, Entry> {
        let mut rows = BTreeMap::new();
        for ((group, source), report) in &traffic.faults {
            let key = |position| FaultKey {
                group: *group,
                source: *source,
                position,
            };
            let kind = if *group == ACTIVE_FAULTS {
                gettext("Device {address}: active faults")
            } else {
                gettext("Device {address}: previous faults")
            };
            let title = fill(&kind, &[("address", &format!("{source:02X}"))]);
            let mut details = Vec::new();
            let mut value = gettext("unknown");
            if let Some((time_ns, faults)) = &report.last {
                value = faults.faults.len().to_string();
                details.push(lamps(&faults.lamps));
                let old = age(traffic, *time_ns);
                if !old.is_empty() {
                    details.push(old.trim_start_matches([' ', '·']).to_owned());
                }
                for (index, fault) in faults.faults.iter().enumerate() {
                    rows.insert(key(index + 1), self.fault_row(fault));
                }
            }
            if let Some((_, gap)) = &report.gap {
                details.push(format!("⚠ {}", describe_gap(gap)));
            }
            let entry = Entry {
                title,
                value,
                details: details.join("\n"),
                recent: false,
                dim: report.last.is_none(),
            };
            rows.insert(key(0), entry);
        }
        rows
    }

    fn fault_row(&self, fault: &Fault) -> Entry {
        let name = self.table.name(fault.spn).map(translated);
        let mut details = translated(fault.failure());
        if let Some(count) = fault.occurrences {
            details += " · ";
            details += &fill(&gettext("times: {n}"), &[("n", &count.to_string())]);
        }
        if fault.ambiguous_spn {
            details += "\n⚠ ";
            details += &gettext("It uses an old numbering, so the SPN can be another one.");
        }
        Entry {
            title: name.unwrap_or_else(|| gettext("Unknown parameter")),
            value: format!("SPN {} · FMI {}", fault.spn, fault.fmi),
            details,
            recent: false,
            dim: false,
        }
    }
}

async fn open(page: &BusPage, bitrate: u32) -> Result<(CanPort, LiveStream), ApiError> {
    let lease = page.lease();
    lease.take().await?;
    let bus = lease.bus().to_owned();
    let open =
        |client: interpres_client::Client| async move { client.can_monitor(&bus, bitrate).await };
    lease.daemon().call(open).await
}

/// Always visible: how much was heard and how much was not.
fn status(traffic: &Traffic) -> String {
    let lost = traffic.lost.source + traffic.lost.client;
    let mut text = fill(
        &gettext("Frames: {frames} · Lost: {lost} · Errors: {errors}"),
        &[
            ("frames", &traffic.statistics.frames().to_string()),
            ("lost", &lost.to_string()),
            ("errors", &traffic.statistics.errors().to_string()),
        ],
    );
    if traffic.lost.source_unknown {
        text += &format!(" · {}", gettext("more were lost, and how many is unknown"));
    }
    let unlisted = traffic.unlisted + traffic.statistics.unlisted();
    if unlisted > 0 {
        text += " · ";
        text += &fill(
            &gettext("not shown here: {n}"),
            &[("n", &unlisted.to_string())],
        );
    }
    text
}

/// What the faults mean together. Not hearing any is not a proof of health.
fn faults_state(traffic: &Traffic) -> String {
    let heard: Vec<_> = traffic
        .faults
        .iter()
        .filter(|((group, _), _)| *group == ACTIVE_FAULTS)
        .map(|(_, report)| report)
        .collect();
    let active: usize = heard
        .iter()
        .filter_map(|report| report.last.as_ref())
        .map(|(_, faults)| faults.faults.len())
        .sum();
    let doubtful = heard.iter().any(|report| report.gap.is_some());
    let text = if active > 0 {
        gettext("Active faults observed: {n}, in {seconds} s. Lost frames: {lost}.")
    } else if doubtful {
        gettext(
            "A fault message arrived incomplete, so there may be faults. {seconds} s listened. \
             Lost frames: {lost}.",
        )
    } else if heard.is_empty() {
        gettext(
            "No device has reported whether it has faults, in {seconds} s. Lost frames: {lost}.",
        )
    } else {
        gettext("No active faults observed in {seconds} s. Lost frames: {lost}.")
    };
    let seconds = traffic.since(traffic.started_ns) / 1_000_000_000;
    let mut lost = (traffic.lost.source + traffic.lost.client).to_string();
    if traffic.lost.source_unknown {
        lost.push('+');
    }
    fill(
        &text,
        &[
            ("n", &active.to_string()),
            ("seconds", &seconds.to_string()),
            ("lost", &lost),
        ],
    )
}

fn lamps(lamps: &[(&'static str, Lamp); 4]) -> String {
    let states: Vec<_> = lamps
        .iter()
        .filter(|(_, lamp)| *lamp != Lamp::NotAvailable)
        .map(|(name, lamp)| {
            let state = match lamp {
                Lamp::On => gettext("ON"),
                Lamp::Error => gettext("error"),
                Lamp::Off | Lamp::NotAvailable => gettext("off"),
            };
            format!("{} {state}", translated(name))
        })
        .collect();
    if states.is_empty() {
        return gettext("Lamps: not available");
    }
    fill(
        &gettext("Lamps: {states}"),
        &[("states", &states.join(", "))],
    )
}

/// The text of a parameter, and whether it is not a value.
fn value(definition: &Definition, data: &[u8]) -> (String, bool) {
    match definition.value(data) {
        Value::Number(number) => {
            let number = definition.format(number);
            (format!("{number} {}", definition.unit), false)
        }
        Value::NotAvailable => (gettext("not available"), true),
        Value::Error => (gettext("the device reports an error"), true),
        Value::Reserved => (gettext("reserved code"), true),
        Value::Missing => (gettext("incomplete"), true),
    }
}

fn describe_gap(gap: &Gap) -> String {
    let mut text = fill(
        &gettext("Incomplete message: {reason}."),
        &[("reason", &translated(gap.reason))],
    );
    if !gap.missing.is_empty() {
        let missing: Vec<_> = gap.missing.iter().map(u8::to_string).collect();
        text.push(' ');
        text += &fill(
            &gettext("Missing packets: {missing} of {total}."),
            &[
                ("missing", &missing.join(", ")),
                ("total", &gap.packets.to_string()),
            ],
        );
    }
    text
}

fn sample(data: &[u8]) -> String {
    let mut text = hex(&data[..data.len().min(SAMPLE)]);
    if data.len() > SAMPLE {
        // Writing to a `String` cannot fail.
        let _ = write!(text, " … ({})", data.len());
    }
    text
}

/// How old something is, only if it matters.
fn age(traffic: &Traffic, time_ns: u64) -> String {
    let since = traffic.since(time_ns);
    if since < OLD_NS {
        return String::new();
    }
    let seconds = (since / 1_000_000_000).to_string();
    format!(" · {}", fill(&gettext("{n} s ago"), &[("n", &seconds)]))
}

fn id_row(traffic: &Traffic, activity: &Activity) -> (Id, Entry) {
    let frame = &activity.last;
    let id = (frame.is_extended(), frame.id());
    let period = activity.period_ns().map_or_else(
        || "—".to_owned(),
        |period| format!("{}.{} ms", period / 1_000_000, period / 100_000 % 10),
    );
    let changed = traffic.changed_ns(id).unwrap_or(0);
    let entry = Entry {
        title: frame.id_text(),
        value: format!("× {} · {period}", activity.count),
        details: contents(frame) + &age(traffic, activity.last_ns),
        recent: traffic.since(changed) < RECENT_NS,
        dim: false,
    };
    (id, entry)
}

fn describe_name(name: Name) -> String {
    let function = name.function_name().map_or_else(
        || {
            let number = name.function().to_string();
            fill(&gettext("function {n}"), &[("n", &number)])
        },
        translated,
    );
    let instance = match name.function_instance() {
        0 => String::new(),
        instance => format!(" {}", instance + 1),
    };
    fill(
        &gettext("{function}, {industry}, manufacturer {manufacturer}, serial {serial}"),
        &[
            ("function", &(function + &instance)),
            ("industry", &translated(name.industry())),
            ("manufacturer", &name.manufacturer().to_string()),
            ("serial", &name.identity().to_string()),
        ],
    )
}

fn member_rows(traffic: &Traffic) -> BTreeMap<Member, Entry> {
    let network = &traffic.network;
    let mut rows = BTreeMap::new();
    for (address, names) in network.conflicts() {
        let names: Vec<_> = names.into_iter().map(describe_name).collect();
        let entry = Entry {
            title: fill(
                &gettext("⚠ Several devices want address {address}"),
                &[("address", &format!("{address:02X}"))],
            ),
            details: names.join("\n"),
            ..Entry::default()
        };
        rows.insert(Member::Conflict(address), entry);
    }
    for node in network.nodes() {
        let details = node
            .name
            .map_or_else(|| gettext("name not observed"), describe_name);
        let entry = Entry {
            title: fill(
                &gettext("Device {address}"),
                &[("address", &format!("{:02X}", node.address))],
            ),
            value: format!("× {}", node.frames),
            details: details + &age(traffic, node.last_ns),
            ..Entry::default()
        };
        rows.insert(Member::Node(node.address), entry);
    }
    for (index, request) in network.unanswered().iter().enumerate() {
        let to = request
            .destination
            .map_or_else(|| gettext("everybody"), |to| format!("{to:02X}"));
        let mut details = gettext("No response observed.");
        if request.frames_lost {
            details.push(' ');
            details += &gettext("Frames were lost then, so there could have been one.");
        }
        details += &age(traffic, request.time_ns);
        let entry = Entry {
            title: fill(
                &gettext("{source} asked {destination} for PGN {pgn}"),
                &[
                    ("source", &format!("{:02X}", request.source)),
                    ("destination", &to),
                    ("pgn", &request.pgn.to_string()),
                ],
            ),
            details,
            dim: true,
            ..Entry::default()
        };
        rows.insert(Member::Unanswered(index), entry);
    }
    rows
}
