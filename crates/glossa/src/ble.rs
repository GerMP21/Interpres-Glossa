// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Bluetooth LE: who is near, what each device offers, and what it notifies. There is
//! nothing here to write to a device.

use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    rc::Rc,
    time::Duration,
};

use adw::prelude::*;
use gtk::glib;
use interpres_client::{
    ApiError, BleCharacteristic, BleDevice, BleService, BleTraffic, BleTrafficProgress, ErrorCode,
    FlagState, StreamRecord,
};
use interpres_decoders::ble;

use crate::{
    daemon::Daemon,
    error_view::ErrorView,
    live_list::{Entry, LiveList},
    log::{Content, Inbox, Line, LogView, Marks, Reception, hex, now_ns, printable},
    radio::{Problem, Radio, problem, turned_off_problem},
    text::{fill, gettext, ngettext},
    uart::padded,
    widgets::{
        Caption, action_button, announce, announce_changes, ask, column, line_direction,
        name_field, note, scrolled, switcher, when_left, when_pressed,
    },
};

/// Time between two looks at what the scan heard.
const LOOK: Duration = Duration::from_millis(500);
/// Least signals that can be chosen, in dBm.
const SIGNALS: [i16; 4] = [-60, -70, -80, -90];

/// Position in the list and address.
type Key = (usize, String);

struct Devices {
    daemon: Daemon,
    navigation: adw::NavigationView,
    error: ErrorView,
    problem: Problem,
    /// What needs the radio.
    usable: gtk::Box,
    scan: gtk::Button,
    caption: Caption,
    text: gtk::SearchEntry,
    signal: gtk::DropDown,
    count: gtk::Label,
    list: Rc<LiveList<Key>>,
    /// In the order of the list, which only changes when somebody asks.
    heard: RefCell<Vec<BleDevice>>,
    scanning: Cell<bool>,
    scanned: Cell<bool>,
}

/// The page with the devices.
#[must_use]
pub fn page(daemon: &Daemon) -> adw::NavigationPage {
    let mut signals = vec![gettext("Any signal")];
    signals.extend(SIGNALS.map(|least| {
        let least = least.to_string();
        fill(&gettext("{dbm} dBm or more"), &[("dbm", &least)])
    }));
    let signals: Vec<_> = signals.iter().map(String::as_str).collect();
    let caption = Caption::new("system-search-symbolic", "");
    let devices = Rc::new(Devices {
        daemon: daemon.clone(),
        navigation: adw::NavigationView::new(),
        error: glib::Object::new(),
        problem: Problem::default(),
        usable: gtk::Box::new(gtk::Orientation::Vertical, 0),
        scan: gtk::Button::builder().child(&caption.root).build(),
        caption,
        text: gtk::SearchEntry::builder()
            .placeholder_text(gettext("Name, address or service"))
            .hexpand(true)
            .build(),
        signal: gtk::DropDown::from_strings(&signals),
        count: note(""),
        list: LiveList::new(&gettext("Devices")),
        heard: RefCell::default(),
        scanning: Cell::default(),
        scanned: Cell::default(),
    });
    devices.navigation.add(&devices.build());
    devices.connect();
    let page = adw::NavigationPage::builder()
        .title("Bluetooth LE")
        .tag("ble")
        .child(&devices.navigation)
        .build();
    let weak = Rc::downgrade(&devices);
    page.connect_destroy(move |_| {
        let _ = &devices;
    });
    glib::spawn_future_local(async move {
        while let Some(devices) = weak.upgrade() {
            devices.look().await;
            drop(devices);
            glib::timeout_future(LOOK).await;
        }
    });
    page
}

impl Devices {
    fn build(self: &Rc<Self>) -> adw::NavigationPage {
        let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
        let top = padded(gtk::Orientation::Vertical);
        self.error.set_visible(false);
        top.append(&self.error);
        top.append(&self.problem.root);
        content.append(&top);

        let actions = padded(gtk::Orientation::Horizontal);
        self.scan.set_hexpand(true);
        actions.append(&self.scan);
        let filters = padded(line_direction());
        let filter = gtk::ToggleButton::builder()
            .icon_name("view-more-symbolic")
            .tooltip_text(gettext("Filter the list"))
            .valign(gtk::Align::Center)
            .build();
        filter
            .bind_property("active", &filters, "visible")
            .sync_create()
            .build();
        let sort = gtk::Button::builder()
            .icon_name("view-sort-descending-symbolic")
            .tooltip_text(gettext("Put the strongest first"))
            .valign(gtk::Align::Center)
            .build();
        let weak = Rc::downgrade(self);
        sort.connect_clicked(move |_| {
            if let Some(devices) = weak.upgrade() {
                let strength = |device: &BleDevice| (!device.rssi_known, -device.rssi_dbm);
                devices.heard.borrow_mut().sort_by_key(strength);
                devices.show();
            }
        });
        actions.append(&filter);
        actions.append(&sort);
        self.usable.append(&actions);
        name_field(&self.text, &gettext("Name, address or service"));
        self.signal
            .set_tooltip_text(Some(&gettext("The weakest signal that is shown")));
        filters.append(&self.text);
        filters.append(&self.signal);
        self.usable.append(&filters);
        let line = padded(gtk::Orientation::Horizontal);
        line.append(&self.count);
        self.usable.append(&line);
        self.list.root.set_vexpand(true);
        self.usable.append(&self.list.root);
        self.usable.set_vexpand(true);
        content.append(&self.usable);
        self.show_scan(false);
        self.show();

        let view = adw::ToolbarView::builder().content(&content).build();
        view.add_top_bar(&adw::HeaderBar::new());
        let page = adw::NavigationPage::builder()
            .title("Bluetooth LE")
            .child(&view)
            .build();
        // Whoever leaves does not look for devices any more.
        let weak = Rc::downgrade(self);
        when_left(&page, move || {
            if let Some(devices) = weak.upgrade()
                && devices.scanning.get()
            {
                devices.show_scan(false);
                devices.daemon.send(|client| async move {
                    let _ = client.ble_stop_scan().await;
                });
            }
        });
        page
    }

    fn connect(self: &Rc<Self>) {
        when_pressed(&self.scan, self, async |devices| {
            if devices.scanning.get() {
                devices.stop().await;
            } else {
                devices.start().await;
            }
        });
        let weak = Rc::downgrade(self);
        let show = move || {
            if let Some(devices) = weak.upgrade() {
                devices.show();
            }
        };
        let own = show.clone();
        self.text.connect_search_changed(move |_| own());
        self.signal.connect_selected_notify(move |_| show());
        let weak = Rc::downgrade(self);
        self.list.connect_open(move |(_, address)| {
            let Some(devices) = weak.upgrade() else {
                return;
            };
            let heard = devices.heard.borrow();
            let Some(device) = heard.iter().find(|one| one.address == *address) else {
                return;
            };
            let page = Device::page(&devices.daemon, device);
            drop(heard);
            devices.navigation.push(&page);
        });
    }

    fn show_scan(&self, scanning: bool) {
        self.scanning.set(scanning);
        let (icon, text) = if scanning {
            ("media-playback-stop-symbolic", gettext("Stop looking"))
        } else {
            ("system-search-symbolic", gettext("Look for devices"))
        };
        self.caption.icon.set_icon_name(Some(icon));
        self.caption.label.set_label(&text);
        if scanning {
            self.scan.remove_css_class("suggested-action");
        } else {
            self.scan.add_css_class("suggested-action");
        }
    }

    async fn start(&self) {
        let start = |client: interpres_client::Client| async move { client.ble_start_scan().await };
        if self.error.report(self.daemon.call(start).await).is_none() {
            return;
        }
        if !self.list.root.is_mapped() {
            // Nobody waits for it any more.
            self.daemon.send(|client| async move {
                let _ = client.ble_stop_scan().await;
            });
            return;
        }
        self.heard.borrow_mut().clear();
        self.scanned.set(true);
        self.show_scan(true);
        self.show();
    }

    async fn stop(&self) {
        self.show_scan(false);
        let stop = |client: interpres_client::Client| async move { client.ble_stop_scan().await };
        if let Some(scan) = self.error.report(self.daemon.call(stop).await) {
            self.add(scan.devices);
        }
        self.show();
    }

    /// Asks for what changed, only while somebody looks.
    async fn look(&self) {
        if !self.navigation.is_mapped() {
            return;
        }
        let state = self.daemon.state();
        let equipment = state.equipment();
        let mut wrong = turned_off_problem(equipment.map(|e| &**e), "ble");
        if wrong.is_none() {
            let ask = |client: interpres_client::Client| async move { client.ble_radio().await };
            match self.daemon.call(ask).await {
                Ok(radio) => wrong = problem(Radio::Bluetooth, radio.state),
                Err(error) => self.error.show_error(&error),
            }
        }
        let good = wrong.is_none();
        self.usable.set_visible(good);
        self.problem.show(wrong);
        if !self.scanning.get() {
            return;
        }
        let ask = |client: interpres_client::Client| async move { client.ble_devices().await };
        let found = self.daemon.call(ask).await;
        // Somebody may have stopped it meanwhile.
        if !self.scanning.get() {
            return;
        }
        match found {
            Ok(scan) => {
                self.add(scan.devices);
                self.show();
            }
            Err(error) => {
                self.show_scan(false);
                if good {
                    self.error.show_error(&error);
                }
            }
        }
    }

    /// The known ones keep their place, so that none moves under a finger.
    fn add(&self, found: Vec<BleDevice>) {
        let mut heard = self.heard.borrow_mut();
        for device in found {
            match heard.iter_mut().find(|own| own.address == device.address) {
                Some(own) => *own = device,
                None => heard.push(device),
            }
        }
    }

    fn show(&self) {
        let heard = self.heard.borrow();
        let wanted = self.text.text().trim().to_lowercase();
        let least = (self.signal.selected() as usize).checked_sub(1);
        let least = least.and_then(|at| SIGNALS.get(at)).copied();
        let entries: BTreeMap<Key, Entry> = heard
            .iter()
            .enumerate()
            .filter(|(_, device)| matches(device, &wanted, least))
            .map(|(place, device)| ((place, device.address.clone()), row(device)))
            .collect();
        let count = if entries.len() == heard.len() {
            ngettext("{n} device heard", "{n} devices heard", heard.len())
        } else {
            fill(
                &gettext("{shown} shown of {n} devices heard"),
                &[
                    ("shown", &entries.len().to_string()),
                    ("n", &heard.len().to_string()),
                ],
            )
        };
        self.count.set_label(&count);
        self.count.set_visible(!heard.is_empty());
        let nothing = if !heard.is_empty() {
            gettext("The filter hides all of them.")
        } else if self.scanning.get() {
            gettext("Looking for devices…")
        } else if self.scanned.get() {
            gettext("No device was heard. It may be asleep, far away or connected to another one.")
        } else {
            gettext("Devices announce themselves. Nothing is sent to them until you open one.")
        };
        self.list.update(entries, &nothing, |_| None);
    }
}

fn matches(device: &BleDevice, wanted: &str, least: Option<i16>) -> bool {
    if least.is_some_and(|least| !device.rssi_known || device.rssi_dbm < least) {
        return false;
    }
    let has = |text: &str| text.to_lowercase().contains(wanted);
    has(&device.name)
        || has(&device.address)
        || device
            .services
            .iter()
            .any(|uuid| has(uuid) || ble::service(uuid).is_some_and(has))
}

fn name(device: &BleDevice) -> String {
    if device.name.is_empty() {
        gettext("Without a name")
    } else {
        printable(&device.name)
    }
}

fn row(device: &BleDevice) -> Entry {
    let mut details = vec![device.address.clone()];
    let services = device.services.iter().filter_map(|uuid| ble::service(uuid));
    let services: Vec<_> = services.collect();
    if !services.is_empty() {
        details.push(services.join(", "));
    }
    if device.connected {
        details.push(gettext("connected"));
    }
    let value = if device.rssi_known {
        format!("{} dBm", device.rssi_dbm)
    } else {
        gettext("signal unknown")
    };
    Entry {
        title: name(device),
        value,
        details: details.join(" · "),
        recent: false,
        dim: !device.rssi_known,
    }
}

/// Bytes, and also as text if all of them are.
fn value_text(value: &[u8]) -> String {
    if value.is_empty() {
        return gettext("empty");
    }
    let is_text = value.iter().all(|byte| (0x20..0x7f).contains(byte));
    if is_text && value.len() > 1 {
        return format!("{}  “{}”", hex(value), String::from_utf8_lossy(value));
    }
    hex(value)
}

fn characteristic_name(one: &BleCharacteristic) -> String {
    if one.name.is_empty() {
        short(&one.uuid)
    } else {
        one.name.clone()
    }
}

/// The number of a standard UUID, or all of another one.
fn short(uuid: &str) -> String {
    ble::short(uuid).map_or_else(|| uuid.into(), |number| format!("{number:04X}"))
}

/// What the device permits, in words.
fn operation(name: &str) -> String {
    match name {
        "read" => gettext("read"),
        "notify" => gettext("notifies"),
        "indicate" => gettext("indicates"),
        "write" => gettext("can be written, but not from here"),
        "write-without-response" => gettext("can be written without an answer, but not from here"),
        other => other.into(),
    }
}

/// Longest capture of traffic that starts here, in seconds.
const LONGEST: u16 = 900;

/// Its result arrives where it was started.
fn stop_traffic(daemon: &Daemon) {
    daemon.send(|client| async move {
        let _ = client.ble_stop_traffic().await;
    });
}

/// A device that is open in the window. It is left when the page closes.
struct Device {
    daemon: Daemon,
    address: String,
    error: ErrorView,
    status: gtk::Label,
    again: gtk::Button,
    services: gtk::Box,
    log: LogView,
    tabs: gtk::Stack,
    connected: Cell<bool>,
    record: gtk::Button,
    /// What is always visible during a capture of the traffic.
    recording: gtk::Box,
    recorded: gtk::Label,
    /// What the last one has.
    result: gtk::Label,
    /// Whether this page has a capture, from the question to its result.
    captures: Cell<bool>,
    /// The subscriptions, with the button of each one.
    receptions: RefCell<BTreeMap<u16, (Reception, gtk::ToggleButton)>>,
}

impl Drop for Device {
    fn drop(&mut self) {
        // Also what was asked and did not finish. If it is not ours, nothing happens.
        let address = self.address.clone();
        self.daemon.send(|client| async move {
            let _ = client.ble_disconnect(&address).await;
        });
    }
}

impl Device {
    fn page(daemon: &Daemon, heard: &BleDevice) -> adw::NavigationPage {
        let device = Rc::new(Self {
            daemon: daemon.clone(),
            address: heard.address.clone(),
            error: glib::Object::new(),
            status: note(""),
            again: gtk::Button::builder()
                .label(gettext("Connect"))
                .visible(false)
                .build(),
            services: gtk::Box::new(gtk::Orientation::Vertical, 12),
            log: LogView::default(),
            tabs: gtk::Stack::builder().vexpand(true).build(),
            connected: Cell::default(),
            record: action_button("media-record-symbolic", &gettext("Record the traffic…")),
            recording: gtk::Box::new(gtk::Orientation::Horizontal, 6),
            recorded: gtk::Label::builder()
                .xalign(0.0)
                .hexpand(true)
                .wrap(true)
                .css_classes(["heading"])
                .build(),
            result: gtk::Label::builder()
                .xalign(0.0)
                .wrap(true)
                .wrap_mode(gtk::pango::WrapMode::WordChar)
                .visible(false)
                .build(),
            captures: Cell::default(),
            receptions: RefCell::default(),
        });
        let title = name(heard);
        let view = adw::ToolbarView::builder().content(&device.build()).build();
        let heading = adw::WindowTitle::new(&title, &heard.address);
        view.add_top_bar(&adw::HeaderBar::builder().title_widget(&heading).build());
        let page = adw::NavigationPage::builder()
            .title(&title)
            .child(&view)
            .build();
        let first = Rc::clone(&device);
        glib::spawn_future_local(async move { first.connect().await });
        when_pressed(&device.again, &device, async |device| {
            device.connect().await;
        });
        when_pressed(&device.record, &device, async |device| {
            device.capture().await;
        });
        let weak = Rc::downgrade(&device);
        glib::timeout_add_local(LOOK, move || {
            let Some(device) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            device.check();
            glib::ControlFlow::Continue
        });
        // Nothing is recorded that nobody sees.
        let weak = Rc::downgrade(&device);
        when_left(&page, move || {
            if let Some(device) = weak.upgrade() {
                device.stop_capture();
            }
        });
        page.connect_destroy(move |_| {
            let _ = &device;
        });
        page
    }

    fn build(&self) -> gtk::Box {
        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        let top = padded(gtk::Orientation::Vertical);
        self.error.set_visible(false);
        top.append(&self.error);
        announce_changes(&self.status);
        top.append(&self.status);
        top.append(&self.again);
        let stop = gtk::Button::builder()
            .icon_name("media-playback-stop-symbolic")
            .tooltip_text(gettext("Stop recording"))
            .valign(gtk::Align::Center)
            .build();
        let daemon = self.daemon.clone();
        stop.connect_clicked(move |_| stop_traffic(&daemon));
        self.recording.append(&stop);
        self.recording.append(&self.recorded);
        self.recording.set_visible(false);
        top.append(&self.recording);
        root.append(&top);
        let content = column();
        content.append(&self.services);
        let state = self.daemon.state();
        let flag = state.equipment().and_then(|own| own.flag("ble_capture"));
        self.record
            .set_visible(flag.is_some_and(|flag| flag != FlagState::NotCompiled));
        content.append(&self.record);
        announce_changes(&self.result);
        content.append(&self.result);
        self.tabs.add_named(&scrolled(&content), Some("services"));
        self.tabs.add_named(&self.log, Some("notifications"));
        let choice = padded(gtk::Orientation::Vertical);
        choice.append(&switcher(
            &self.tabs,
            &[
                ("services", gettext("Services")),
                ("notifications", gettext("Notifications")),
            ],
        ));
        root.append(&choice);
        root.append(&self.tabs);
        root
    }

    fn say(&self, text: &str) {
        self.status.set_label(text);
        self.status.set_visible(true);
    }

    async fn connect(self: &Rc<Self>) {
        self.again.set_visible(false);
        self.say(&gettext("Connecting…"));
        let address = self.address.clone();
        let connect =
            |client: interpres_client::Client| async move { client.ble_connect(&address).await };
        match self.error.report(self.daemon.call(connect).await) {
            Some(services) => {
                self.connected.set(true);
                self.say(&gettext("Connected"));
                self.show_services(&services);
            }
            None => self.lose(&gettext("Not connected")),
        }
    }

    /// Records what this computer and the device say. It connects again, since the
    /// kernel only says whose a connection is when it starts.
    async fn capture(self: &Rc<Self>) {
        let title = gettext("Record the traffic of this device?");
        let text = gettext(
            "The file will have its names, values and messages. Ask whoever owns it. Other \
             devices and keys are left out. It connects again, and the recording ends after 15 \
             minutes or when you leave this page.",
        );
        if !ask(&self.record, &title, &text, &gettext("Record")).await {
            return;
        }
        self.captures.set(true);
        let address = self.address.clone();
        let leave =
            |client: interpres_client::Client| async move { client.ble_disconnect(&address).await };
        // It fails if it was not connected, which is what is needed.
        let _ = self.daemon.call(leave).await;
        self.lose(&gettext("Not connected"));
        let watcher = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let mut started = false;
            while let Some(device) = watcher.upgrade()
                && device.captures.get()
            {
                let ask =
                    |client: interpres_client::Client| async move { client.ble_traffic().await };
                if let Ok(state) = device.daemon.call(ask).await
                    && device.captures.get()
                    && state.progress.active
                {
                    device.show_progress(&state.progress);
                    if !started {
                        started = true;
                        device.connect().await;
                    }
                }
                drop(device);
                glib::timeout_future(LOOK).await;
            }
        });
        let address = self.address.clone();
        let capture = |client: interpres_client::Client| async move {
            client.ble_capture_traffic(&address, LONGEST).await
        };
        let result = self.daemon.call(capture).await;
        self.captures.set(false);
        self.recording.set_visible(false);
        match result {
            Ok(traffic) => self.show_traffic(&traffic),
            Err(error) => self.error.show_error(&error),
        }
        if !self.connected.get() {
            self.again.set_visible(true);
        }
    }

    fn stop_capture(&self) {
        if self.captures.get() {
            stop_traffic(&self.daemon);
        }
    }

    fn show_progress(&self, now: &BleTrafficProgress) {
        let text = ngettext(
            "Recording the traffic: {n} packet",
            "Recording the traffic: {n} packets",
            usize::try_from(now.packets).unwrap_or(usize::MAX),
        );
        self.recorded.set_label(&text);
        if !self.recording.is_visible() {
            // The number changes all the time, so it is only said once.
            let priority = gtk::AccessibleAnnouncementPriority::Medium;
            announce(&self.recorded, &text, priority);
        }
        self.recording.set_visible(true);
    }

    fn show_traffic(&self, traffic: &BleTraffic) {
        let now = &traffic.progress;
        let count = |number: u64| usize::try_from(number).unwrap_or(usize::MAX);
        let saved = ngettext(
            "Recorded {n} packet",
            "Recorded {n} packets",
            count(now.packets),
        );
        let mut lines = vec![fill(
            &gettext("{saved}, in {file} of the session."),
            &[("saved", &saved), ("file", &traffic.file)],
        )];
        lines.push(fill(
            &gettext("Left out: {others} of other devices or unknown, {keys} that can have keys."),
            &[
                ("others", &now.others.to_string()),
                ("keys", &now.keys.to_string()),
            ],
        ));
        if now.lost > 0 {
            let lost = gettext("⚠ INCOMPLETE: {n} packets were lost.");
            lines.push(fill(&lost, &[("n", &now.lost.to_string())]));
        }
        if traffic.was_connected {
            lines.push(gettext(
                "Another program was already connected to it, so what that connection carried is \
                 not there.",
            ));
        }
        if !traffic.problem.is_empty() {
            let failed = gettext("⚠ It ended before you stopped it: {reason}");
            lines.push(fill(&failed, &[("reason", &traffic.problem)]));
        }
        self.result.set_label(&lines.join("\n"));
        self.result.set_visible(true);
    }

    /// The device is not ours any more.
    fn lose(&self, why: &str) {
        self.connected.set(false);
        self.services.set_sensitive(false);
        self.say(why);
        self.again.set_visible(true);
        for (_, (_, button)) in std::mem::take(&mut *self.receptions.borrow_mut()) {
            button.set_active(false);
        }
    }

    /// A subscription only ends by itself if the device left.
    fn check(&self) {
        let over = self
            .receptions
            .borrow()
            .values()
            .any(|(reception, _)| reception.is_over());
        if over {
            self.lose(&gettext("The device disconnected"));
        }
    }

    fn report<T>(&self, result: Result<T, ApiError>) -> Option<T> {
        let left = matches!(&result, Err(error)
            if [ErrorCode::Disconnected, ErrorCode::NotAcquired].contains(&error.code));
        if left {
            self.lose(&gettext("The device disconnected"));
        }
        self.error.report(result)
    }

    fn show_services(self: &Rc<Self>, services: &[BleService]) {
        while let Some(old) = self.services.first_child() {
            self.services.remove(&old);
        }
        self.services.set_sensitive(true);
        if services.is_empty() {
            let text = gettext("The device does not offer any service.");
            self.services.append(&note(&text));
        }
        for service in services {
            let title = if service.name.is_empty() {
                short(&service.uuid)
            } else {
                service.name.clone()
            };
            let group = adw::PreferencesGroup::builder()
                .title(glib::markup_escape_text(&title))
                .build();
            for one in &service.characteristics {
                group.add(&self.row(one));
            }
            self.services.append(&group);
        }
    }

    fn row(self: &Rc<Self>, one: &BleCharacteristic) -> adw::PreferencesRow {
        let operations: Vec<_> = one.operations.iter().map(|name| operation(name)).collect();
        let about = format!(
            "{} · 0x{:04X} · {}",
            short(&one.uuid),
            one.handle,
            operations.join(", ")
        );
        let content = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(3)
            .margin_top(9)
            .margin_bottom(9)
            .margin_start(12)
            .margin_end(12)
            .build();
        let name = characteristic_name(one);
        let title = note(&name);
        title.set_css_classes(&["heading"]);
        content.append(&title);
        content.append(&note(&about));
        let value = note("");
        value.set_selectable(true);
        value.set_css_classes(&["monospace"]);
        value.set_wrap_mode(gtk::pango::WrapMode::WordChar);
        content.append(&value);
        let buttons = gtk::Box::new(line_direction(), 6);
        let handle = one.handle;
        if one.can_read() {
            let read = gtk::Button::with_label(&gettext("Read"));
            let shown = value.clone();
            when_pressed(&read, self, async move |device| {
                device.read(handle, &shown).await;
            });
            buttons.append(&read);
        }
        if one.can_subscribe() {
            let follow = gtk::ToggleButton::with_label(&gettext("Receive notifications"));
            // It is the longest one, and it must fit with large text too.
            if let Some(label) = follow.child().and_downcast::<gtk::Label>() {
                label.set_wrap(true);
            }
            let (weak, label) = (Rc::downgrade(self), name.clone());
            follow.connect_clicked(move |button| {
                let Some(device) = weak.upgrade() else {
                    return;
                };
                let (button, label) = (button.clone(), label.clone());
                glib::spawn_future_local(async move {
                    button.set_sensitive(false);
                    device.follow(handle, &label, &button).await;
                    button.set_sensitive(true);
                });
            });
            buttons.append(&follow);
        }
        if buttons.first_child().is_some() {
            content.append(&buttons);
        }
        adw::PreferencesRow::builder()
            .title(name)
            .use_markup(false)
            .activatable(false)
            .child(&content)
            .build()
    }

    async fn read(&self, handle: u16, shown: &gtk::Label) {
        let address = self.address.clone();
        let read = |client: interpres_client::Client| async move {
            client.ble_read(&address, handle).await
        };
        if let Some(value) = self.report(self.daemon.call(read).await) {
            shown.set_label(&value_text(&value));
            shown.set_visible(true);
        }
    }

    /// Does what the button says now.
    async fn follow(&self, handle: u16, name: &str, button: &gtk::ToggleButton) {
        let address = self.address.clone();
        if !button.is_active() {
            if self.receptions.borrow_mut().remove(&handle).is_some() {
                let end = |client: interpres_client::Client| async move {
                    client.ble_unsubscribe(&address, handle).await
                };
                self.report(self.daemon.call(end).await);
            }
            return;
        }
        let start = |client: interpres_client::Client| async move {
            client.ble_subscribe(&address, handle).await
        };
        let Some(stream) = self.report(self.daemon.call(start).await) else {
            button.set_active(false);
            return;
        };
        let sink = named_sink(name.to_owned(), self.log.inbox());
        let reception = Reception::start(&self.daemon, stream, sink);
        let entry = (reception, button.clone());
        self.receptions.borrow_mut().insert(handle, entry);
    }
}

/// Several characteristics share the log, so every row says which one it is.
fn named_sink(name: String, inbox: Inbox) -> impl FnMut(StreamRecord) + Send + 'static {
    let mut marks = Marks::default();
    move |record| {
        let time_ns = match record {
            StreamRecord::Data { time_ns, .. } => time_ns,
            _ => now_ns(),
        };
        for content in marks.lines(record) {
            let content = match content {
                Content::Data(data) => Content::Event {
                    text: format!("{name}: {}", value_text(&data)),
                    data,
                },
                Content::Note(text) => Content::Note(format!("{name}: {text}")),
                event @ Content::Event { .. } => event,
            };
            inbox.push(Line { time_ns, content });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_filter_looks_at_names_addresses_services_and_signals() {
        let device = BleDevice {
            address: "C4:11:22:33:44:55".into(),
            name: "Station".into(),
            rssi_dbm: -61,
            rssi_known: true,
            services: vec![ble::full(0x180f)],
            ..BleDevice::default()
        };
        for wanted in ["", "stat", "c4:11", "battery", "180f"] {
            assert!(matches(&device, wanted, Some(-70)), "{wanted}");
        }
        assert!(!matches(&device, "other", None));
        assert!(!matches(&device, "", Some(-60)));
        let silent = BleDevice {
            rssi_known: false,
            ..device
        };
        assert!(matches(&silent, "", None) && !matches(&silent, "", Some(-90)));
    }
}
