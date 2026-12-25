// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Modbus RTU. It opens only listening. Reading sends requests, so it always says
//! so, and there is nothing here to write a register.

use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    path::PathBuf,
    rc::Rc,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use adw::prelude::*;
use gtk::{gio, glib};
use interpres_client::{
    ApiError, ErrorCode, LiveStream, ModbusRequest, StreamRecord, UartSettings,
};
use interpres_common::command;
use interpres_decoders::modbus::{
    Data, Decoder, Event, Frame, Map, ReadFunction, ReadRequest, Value, exception_name,
    function_name,
};

use crate::{
    bus_page::BusPage,
    live_list::{Entry, LiveList},
    log::{Content, Inbox, Line, LogView, Marks, Reception, clock, hex, now_ns},
    names::translated,
    port::PortForm,
    text::{fill, gettext},
    widgets::{
        CommandLine, action_button, announce_changes, ask, column, note, scrolled, switcher,
        when_pressed,
    },
};

const FORMATS: &[&str] = &["8N1", "8E1", "8O1", "8N2", "7E1", "7O1"];
/// The shortest that the daemon accepts before sending something.
const LISTEN_SECONDS: u32 = 10;
/// How long a device has to answer.
const ANSWER: Duration = Duration::from_secs(1);
/// What arrived can take this time to reach this program.
const DELIVERY_NS: u64 = 300_000_000;
const CHECK: Duration = Duration::from_millis(100);

const FUNCTIONS: [ReadFunction; 4] = [
    ReadFunction::HoldingRegisters,
    ReadFunction::InputRegisters,
    ReadFunction::Coils,
    ReadFunction::DiscreteInputs,
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Mode {
    Closed,
    /// The port cannot send.
    Listening,
    /// Listening before asking for the confirmation.
    Preparing,
    /// The port can send requests.
    Reading,
}

/// What passive listening knows, shared with the thread that receives.
struct Heard {
    decoder: Decoder,
    inbox: Inbox,
    bytes: u64,
    frames: u64,
    silent: u64,
    ended: Option<String>,
    /// A loss can be told before the bytes that arrived together with it.
    doubtful_until_ns: u64,
}

impl Heard {
    fn new(inbox: Inbox) -> Self {
        let wait = u64::try_from(ANSWER.as_nanos()).unwrap_or(u64::MAX);
        Self {
            decoder: Decoder::new(wait),
            inbox,
            bytes: 0,
            frames: 0,
            silent: 0,
            ended: None,
            doubtful_until_ns: 0,
        }
    }

    fn record(&mut self, record: &StreamRecord) {
        match record {
            StreamRecord::Data { time_ns, data, .. } => {
                self.bytes += data.len() as u64;
                let events = self.decoder.add(*time_ns, data);
                self.show(&events);
                if *time_ns <= self.doubtful_until_ns {
                    self.decoder.bytes_lost();
                }
            }
            StreamRecord::Loss(_) | StreamRecord::Errors(_) => {
                self.doubtful_until_ns = now_ns();
                self.decoder.bytes_lost();
            }
            StreamRecord::End { reason } => self.ended = Some(reason.clone()),
            StreamRecord::Hello { .. } => {}
        }
    }

    /// Finds the requests that nobody answered.
    fn advance(&mut self) {
        let events = self.decoder.advance(now_ns().saturating_sub(DELIVERY_NS));
        self.show(&events);
    }

    fn show(&mut self, events: &[Event]) {
        for event in events {
            match event {
                Event::Invalid { .. } => {}
                Event::NoResponse { .. } => self.silent += 1,
                _ => self.frames += 1,
            }
            let (time_ns, text, data) = describe(event);
            let content = Content::Event { text, data };
            self.inbox.push(Line { time_ns, content });
        }
    }

    fn status(&self) -> String {
        let mut text = fill(
            &gettext("Frames: {frames} · Invalid: {invalid} · No response observed: {silent}"),
            &[
                ("frames", &self.frames.to_string()),
                ("invalid", &self.decoder.invalid().to_string()),
                ("silent", &self.silent.to_string()),
            ],
        );
        if self.bytes == 0 {
            text += "\n";
            text += &gettext("Nothing arrived yet. Check the wiring and that the equipment is on.");
        } else if self.frames == 0 && self.decoder.invalid() > 0 {
            text += "\n";
            text += &gettext("The speed, the format or the polarity of A and B is probably wrong.");
        }
        text
    }
}

fn lock(heard: &Mutex<Heard>) -> MutexGuard<'_, Heard> {
    heard.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A row of the table: function and address.
type Place = (u8, u16);

struct View {
    page: glib::WeakRef<BusPage>,
    screens: gtk::Stack,
    port: Rc<PortForm>,
    start: gtk::Button,
    mode: Cell<Mode>,
    icon: gtk::Image,
    indicator: gtk::Label,
    status: gtk::Label,
    /// Why Glossa went back to listening.
    reason: gtk::Label,
    log: LogView,
    heard: RefCell<Arc<Mutex<Heard>>>,
    reception: RefCell<Option<Reception>>,
    settings: Cell<Option<UartSettings>>,
    device: adw::SpinRow,
    map: adw::ComboRow,
    maps: RefCell<Vec<PathBuf>>,
    table: adw::ComboRow,
    address: adw::EntryRow,
    count: adw::SpinRow,
    problem: gtk::Label,
    command: CommandLine,
    read: gtk::Button,
    repeat: adw::SwitchRow,
    interval: adw::SpinRow,
    only_listen: gtk::Button,
    values: Rc<LiveList<Place>>,
    rows: RefCell<BTreeMap<Place, Entry>>,
    /// Whether a request is waiting for its answer.
    busy: Cell<bool>,
}

/// Fills the page of a bus.
#[must_use]
pub fn view(page: &BusPage) -> gtk::Widget {
    let tables: Vec<_> = FUNCTIONS.iter().map(|table| table_name(*table)).collect();
    let tables: Vec<_> = tables.iter().map(String::as_str).collect();
    let log = LogView::default();
    let heard = Heard::new(log.inbox());
    let view = Rc::new(View {
        page: page.downgrade(),
        screens: gtk::Stack::new(),
        port: PortForm::new(9600, FORMATS),
        start: action_button("media-playback-start-symbolic", &gettext("Listen")),
        mode: Cell::new(Mode::Closed),
        icon: gtk::Image::builder().valign(gtk::Align::Start).build(),
        indicator: wrapped("heading"),
        status: wrapped("caption"),
        reason: wrapped("body"),
        log,
        heard: RefCell::new(Arc::new(Mutex::new(heard))),
        reception: RefCell::default(),
        settings: Cell::default(),
        device: spin(&gettext("Address of the device"), 1.0, 247.0),
        map: adw::ComboRow::builder()
            .title(gettext("Registers"))
            .subtitle(gettext("A map gives them a name and a unit"))
            .build(),
        maps: RefCell::default(),
        table: adw::ComboRow::builder()
            .title(gettext("Table"))
            .model(&gtk::StringList::new(&tables))
            .build(),
        address: adw::EntryRow::builder()
            .title(gettext("First address, from 0"))
            .input_purpose(gtk::InputPurpose::Digits)
            .text("0")
            .build(),
        count: spin(&gettext("How many"), 1.0, 125.0),
        problem: wrapped("caption"),
        command: CommandLine::new(),
        read: action_button("document-edit-symbolic", &gettext("Read: transmits…")),
        repeat: adw::SwitchRow::builder()
            .title(gettext("Repeat"))
            .subtitle(gettext("It stops after an error or when you leave"))
            .build(),
        interval: spin(&gettext("Every, in seconds"), 1.0, 3600.0),
        only_listen: action_button(
            "security-high-symbolic",
            &gettext("Go back to only listening"),
        ),
        values: LiveList::new(&gettext("Values")),
        rows: RefCell::default(),
        busy: Cell::default(),
    });
    view.screens.add_named(&view.preparation(), Some("start"));
    view.screens.add_named(&view.monitor(), Some("monitor"));
    view.port.add_to(page);
    view.connect(page);
    let screens = view.screens.clone();
    page.keep(view);
    screens.upcast()
}

fn wrapped(class: &str) -> gtk::Label {
    gtk::Label::builder()
        .xalign(0.0)
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        .css_classes([class])
        .build()
}

fn spin(title: &str, first: f64, last: f64) -> adw::SpinRow {
    let row = adw::SpinRow::with_range(first, last, 1.0);
    row.set_title(title);
    row
}

fn table_name(function: ReadFunction) -> String {
    match function {
        ReadFunction::Coils => gettext("Coils"),
        ReadFunction::DiscreteInputs => gettext("Discrete inputs"),
        ReadFunction::HoldingRegisters => gettext("Holding registers"),
        ReadFunction::InputRegisters => gettext("Input registers"),
    }
}

/// The number that many manuals use, such as 40001 for the first holding register.
#[must_use]
pub fn manual_number(function: ReadFunction, address: u16) -> String {
    let table = match function {
        ReadFunction::Coils => 0,
        ReadFunction::DiscreteInputs => 1,
        ReadFunction::InputRegisters => 3,
        ReadFunction::HoldingRegisters => 4,
    };
    let number = u32::from(address) + 1;
    if number <= 9999 {
        format!("{table}{number:04}")
    } else {
        format!("{table}{number:05}")
    }
}

/// Where the maps of the user are.
fn directory() -> PathBuf {
    glib::user_data_dir().join("glossa/modbus")
}

impl View {
    fn preparation(&self) -> gtk::Widget {
        let content = column();
        self.start.add_css_class("suggested-action");
        content.append(&self.start);
        content.append(&note(&gettext(
            "It only listens to what the devices say. The port is opened without permission to \
             send. Reading registers is another step, with its own warning.",
        )));
        scrolled(&content).upcast()
    }

    fn monitor(self: &Rc<Self>) -> gtk::Widget {
        let root = gtk::Box::new(gtk::Orientation::Vertical, 6);
        let bar = gtk::Box::builder().spacing(12).build();
        let stop = gtk::Button::builder()
            .icon_name("media-playback-stop-symbolic")
            .tooltip_text(gettext("Close the port"))
            .valign(gtk::Align::Center)
            .build();
        when_pressed(&stop, self, async |view| view.close().await);
        bar.append(&stop);
        let states = gtk::Box::new(gtk::Orientation::Vertical, 0);
        let state = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        self.icon
            .set_accessible_role(gtk::AccessibleRole::Presentation);
        state.append(&self.icon);
        state.append(&self.indicator);
        announce_changes(&self.indicator);
        announce_changes(&self.reason);
        states.append(&state);
        states.append(&self.status);
        bar.append(&states);
        root.append(&bar);
        self.reason.set_visible(false);
        root.append(&self.reason);
        let tabs = gtk::Stack::builder().vexpand(true).build();
        tabs.add_named(&self.log, Some("listening"));
        tabs.add_named(&self.reading_tab(), Some("reading"));
        tabs.add_named(&self.values.root, Some("values"));
        let choice = switcher(
            &tabs,
            &[
                ("listening", gettext("Heard")),
                ("reading", gettext("Read")),
                ("values", gettext("Values")),
            ],
        );
        for widget in [
            bar.upcast_ref::<gtk::Widget>(),
            self.reason.upcast_ref(),
            choice.upcast_ref(),
        ] {
            widget.set_margin_start(12);
            widget.set_margin_end(12);
        }
        root.append(&choice);
        root.append(&tabs);
        self.show_values();
        root.upcast()
    }

    fn reading_tab(&self) -> gtk::Widget {
        let content = column();
        let warning = adw::PreferencesGroup::new();
        let row = adw::ActionRow::builder()
            .title(gettext("Reading transmits"))
            .subtitle(gettext(
                "It sends requests on the network. With another master, such as a PLC, that can \
                 stop the equipment. Some devices also change when they are read: check the \
                 manual.",
            ))
            .build();
        row.add_prefix(&gtk::Image::from_icon_name("dialog-warning-symbolic"));
        warning.add(&row);
        content.append(&warning);
        let what = adw::PreferencesGroup::new();
        for row in [
            self.device.upcast_ref::<gtk::Widget>(),
            self.map.upcast_ref(),
            self.table.upcast_ref(),
            self.address.upcast_ref(),
            self.count.upcast_ref(),
        ] {
            what.add(row);
        }
        content.append(&what);
        content.append(&self.problem);
        self.read.add_css_class("destructive-action");
        content.append(&self.read);
        content.append(&self.command.root);
        content.append(&self.only_listen);
        let again = adw::PreferencesGroup::new();
        again.add(&self.repeat);
        again.add(&self.interval);
        content.append(&again);
        let add = action_button("list-add-symbolic", &gettext("Add a map…"));
        add.connect_clicked({
            let map = self.map.clone();
            let problem = self.problem.clone();
            move |_| {
                let (map, problem) = (map.clone(), problem.clone());
                glib::spawn_future_local(async move {
                    match add_map(&map).await {
                        // It makes the list again.
                        Ok(true) => map.notify("model"),
                        Ok(false) => {}
                        Err(error) => problem.set_label(&error),
                    }
                });
            }
        });
        content.append(&add);
        content.append(&note(&gettext(
            "A map is a text file with the registers of a device, from its manual. The \
             documentation of Modbus has an example.",
        )));
        scrolled(&content).upcast()
    }

    fn connect(self: &Rc<Self>, page: &BusPage) {
        when_pressed(&self.start, self, async |view| {
            if let Some(settings) = view.port.settings() {
                view.settings.set(Some(settings));
                view.listen().await;
            }
        });
        when_pressed(&self.read, self, async |view| view.read().await);
        when_pressed(&self.only_listen, self, async |view| {
            view.explain("");
            view.go_back().await;
        });
        self.load_maps();
        let weak = Rc::downgrade(self);
        self.map.connect_notify_local(Some("model"), move |_, _| {
            if let Some(view) = weak.upgrade() {
                view.load_maps();
            }
        });
        let weak = Rc::downgrade(self);
        let check = move || {
            if let Some(view) = weak.upgrade() {
                view.check();
            }
        };
        let own = check.clone();
        self.map.connect_selected_notify(move |_| own());
        let own = check.clone();
        self.table.connect_selected_notify(move |_| own());
        let own = check.clone();
        self.address.connect_changed(move |_| own());
        let own = check.clone();
        self.count.connect_value_notify(move |_| own());
        check();
        let weak = Rc::downgrade(self);
        self.repeat.connect_active_notify(move |repeat| {
            if let Some(view) = weak.upgrade().filter(|_| repeat.is_active()) {
                glib::spawn_future_local(async move { view.repeat().await });
            }
        });
        let weak = Rc::downgrade(self);
        page.lease().daemon().follow(page, move |page, _| {
            if let Some(view) = weak.upgrade() {
                view.start.set_sensitive(page.is_ready());
                if !page.is_ready() && view.mode.get() == Mode::Reading {
                    view.repeat.set_active(false);
                    view.set_mode(Mode::Closed);
                }
            }
        });
        let weak = Rc::downgrade(self);
        glib::timeout_add_local(CHECK, move || {
            let Some(view) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            view.tick();
            glib::ControlFlow::Continue
        });
        self.set_mode(Mode::Closed);
    }

    fn tick(&self) {
        if self.mode.get() != Mode::Listening {
            return;
        }
        let ended = {
            let heard = self.heard.borrow();
            let mut heard = lock(&heard);
            heard.advance();
            self.status.set_label(&heard.status());
            heard.ended.clone()
        };
        if let Some(reason) = ended {
            self.set_mode(Mode::Closed);
            let text = gettext("Reception ended: {reason}");
            self.explain(&fill(&text, &[("reason", &reason)]));
        }
    }

    /// Always says whether this program can transmit, with words and an icon.
    fn set_mode(&self, mode: Mode) {
        self.mode.set(mode);
        let (icon, text) = match mode {
            Mode::Closed => ("dialog-warning-symbolic", gettext("Not listening")),
            Mode::Listening => (
                "security-high-symbolic",
                gettext("Listening: sends nothing"),
            ),
            Mode::Preparing => (
                "security-high-symbolic",
                fill(
                    &gettext("Listening for {n} s before reading. Nothing is sent yet."),
                    &[("n", &LISTEN_SECONDS.to_string())],
                ),
            ),
            Mode::Reading => ("document-edit-symbolic", gettext("Reading: transmits")),
        };
        self.icon.set_icon_name(Some(icon));
        self.indicator.set_label(&text);
        let reading = mode == Mode::Reading;
        if reading {
            self.indicator.add_css_class("warning");
        } else {
            self.indicator.remove_css_class("warning");
            self.repeat.set_active(false);
        }
        if mode != Mode::Listening {
            self.status.set_label("");
        }
        self.status.set_visible(mode == Mode::Listening);
        self.only_listen.set_visible(reading);
        self.repeat.set_sensitive(reading);
        self.interval.set_sensitive(reading);
        if let Some(page) = self.page.upgrade() {
            let reason = gettext("Close the port to change these settings.");
            page.lock_settings((mode != Mode::Closed).then_some(&*reason));
        }
    }

    fn explain(&self, reason: &str) {
        self.reason.set_label(reason);
        self.reason.set_visible(!reason.is_empty());
    }

    /// Opens the port without permission to send.
    async fn listen(self: &Rc<Self>) {
        let (Some(page), Some(settings)) = (self.page.upgrade(), self.settings.get()) else {
            return;
        };
        let Some(stream) = page.report(open(&page, settings).await) else {
            self.set_mode(Mode::Closed);
            return;
        };
        let inbox = self.log.inbox();
        let heard = Arc::new(Mutex::new(Heard::new(inbox.clone())));
        self.heard.replace(Arc::clone(&heard));
        let mut marks = Marks::default();
        let reception = Reception::start(page.lease().daemon(), stream, move |record| {
            lock(&heard).record(&record);
            // The bytes are already interpreted, and losses have their own rows.
            if !matches!(record, StreamRecord::Data { .. }) {
                for content in marks.lines(record) {
                    let time_ns = now_ns();
                    inbox.push(Line { time_ns, content });
                }
            }
        });
        self.reception.replace(Some(reception));
        self.set_mode(Mode::Listening);
        self.screens.set_visible_child_name("monitor");
    }

    async fn close(&self) {
        self.reception.take();
        self.set_mode(Mode::Closed);
        self.explain("");
        self.screens.set_visible_child_name("start");
        if let Some(page) = self.page.upgrade() {
            let _ = page.release().await;
        }
        self.log.clear();
    }

    /// Closes the port that can send and listens again.
    async fn go_back(self: &Rc<Self>) {
        self.reception.take();
        self.set_mode(Mode::Closed);
        if let Some(page) = self.page.upgrade() {
            let _ = page.release().await;
        }
        self.listen().await;
    }

    fn load_maps(&self) {
        let mut maps: Vec<_> = std::fs::read_dir(directory())
            .into_iter()
            .flatten()
            .filter_map(|entry| Some(entry.ok()?.path()))
            .filter(|path| {
                path.extension()
                    .is_some_and(|extension| extension == "toml")
            })
            .collect();
        maps.sort();
        let mut names = vec![gettext("Without a map")];
        names.extend(maps.iter().map(|path| {
            let name = path.file_stem().unwrap_or_default();
            crate::log::printable(&name.to_string_lossy())
        }));
        let names: Vec<_> = names.iter().map(String::as_str).collect();
        // Changing the model calls this again, once.
        let known = self.maps.replace(maps);
        if known != *self.maps.borrow() || self.map.model().is_none() {
            self.map.set_model(Some(&gtk::StringList::new(&names)));
        }
    }

    /// The chosen map, or what is wrong with it.
    fn chosen_map(&self) -> Result<Option<Map>, String> {
        let maps = self.maps.borrow();
        let index = (self.map.selected() as usize).checked_sub(1);
        let Some(path) = index.and_then(|index| maps.get(index)) else {
            return Ok(None);
        };
        let text = std::fs::read_to_string(path).map_err(|error| error.to_string())?;
        Map::parse(&text).map(Some)
    }

    fn function(&self) -> ReadFunction {
        FUNCTIONS[self.table.selected() as usize % FUNCTIONS.len()]
    }

    /// What to ask, or why it is not possible.
    fn requests(&self) -> Result<(Option<Map>, Vec<ReadRequest>), String> {
        let device = whole(self.device.value());
        let map = self.chosen_map()?;
        if let Some(map) = map {
            let requests = map.requests(device)?;
            return Ok((Some(map), requests));
        }
        let address = self.address.text();
        let start = address
            .trim()
            .parse()
            .map_err(|_| gettext("The address is a number from 0 to 65535."))?;
        let count = u16::from(whole(self.count.value()));
        ReadRequest::new(device, self.function(), start, count).map(|request| (None, vec![request]))
    }

    /// Shows what would be read with both ways to number it.
    fn check(&self) {
        let by_hand = self.map.selected() == 0 || self.maps.borrow().is_empty();
        self.table.set_visible(by_hand);
        self.address.set_visible(by_hand);
        self.count.set_visible(by_hand);
        let requests = self.requests();
        self.read
            .set_sensitive(requests.is_ok() && !self.busy.get());
        let command = match (&requests, self.page.upgrade(), self.settings.get()) {
            // A map is a file, and may need several requests.
            (Ok((None, requests)), Some(page), Some(settings)) => {
                let voltage = page.lease().voltage().map(|check| check.declared_mv);
                command::modbus_read(page.lease().bus(), &settings, &requests[0], voltage)
            }
            _ => String::new(),
        };
        self.command.show(&command);
        self.problem.set_label(&match &requests {
            Err(problem) => problem.clone(),
            Ok((_, requests)) => requests
                .iter()
                .map(describe_request)
                .collect::<Vec<_>>()
                .join("\n"),
        });
    }

    async fn read(self: &Rc<Self>) {
        let Some(page) = self.page.upgrade() else {
            return;
        };
        if self.mode.get() != Mode::Reading && !self.prepare(&page).await {
            return;
        }
        self.transfer().await;
    }

    /// Everything that comes before the first request. Any refusal goes back to
    /// listening.
    async fn prepare(self: &Rc<Self>, page: &BusPage) -> bool {
        let Some(settings) = self.settings.get() else {
            return false;
        };
        let text = fill(
            &gettext(
                "Two masters at once can stop the equipment. Glossa listens for {n} s first, but \
                 a PLC that asks less often is not heard, so check that there is none. Then the \
                 system asks for its own confirmation.",
            ),
            &[("n", &LISTEN_SECONDS.to_string())],
        );
        let title = gettext("Send requests on the network?");
        if !ask(page, &title, &text, &gettext("Listen and read")).await {
            return false;
        }
        self.explain("");
        self.reception.take();
        let _ = page.release().await;
        self.set_mode(Mode::Preparing);
        let started = async {
            if !page.ensure_voltage().await? {
                return Ok(false);
            }
            let bus = page.lease().bus().to_owned();
            let start = |client: interpres_client::Client| async move {
                client
                    .modbus_start_reading(&bus, &settings, LISTEN_SECONDS)
                    .await
            };
            page.lease().daemon().call(start).await.map(|_| true)
        };
        match started.await {
            Ok(true) => {
                self.set_mode(Mode::Reading);
                true
            }
            Ok(false) => {
                self.go_back().await;
                false
            }
            Err(error) => {
                self.refused(page, error).await;
                false
            }
        }
    }

    /// Goes back to listening and says why.
    async fn refused(self: &Rc<Self>, page: &BusPage, error: ApiError) {
        self.go_back().await;
        if error.code == ErrorCode::Busy {
            self.explain(&fill(
                &gettext(
                    "Something else asks on this network, so Glossa does not send anything and \
                     went back to listening. {error}",
                ),
                &[("error", &error.message)],
            ));
        } else {
            page.report::<()>(Err(error));
        }
    }

    /// Asks once for everything that was chosen. Returns whether it was all read.
    async fn transfer(self: &Rc<Self>) -> bool {
        let (Some(page), Ok((map, requests))) = (self.page.upgrade(), self.requests()) else {
            return false;
        };
        if self.busy.replace(true) {
            return false;
        }
        self.rows.borrow_mut().clear();
        self.explain("");
        page.report(Ok(()));
        let mut good = true;
        for request in requests {
            let result = ask_device(&page, &request).await;
            match result {
                Ok(data) => {
                    let rows = values(map.as_ref(), &request, &data);
                    self.rows.borrow_mut().extend(rows);
                }
                Err(error) => {
                    good = false;
                    match error.code {
                        ErrorCode::Busy | ErrorCode::Unsupported => {
                            self.refused(&page, error).await;
                        }
                        // The device answered, so advice about the wiring would
                        // mislead.
                        ErrorCode::BusFailure => self.explain(&error.message),
                        _ => {
                            page.report::<()>(Err(error));
                        }
                    }
                    break;
                }
            }
        }
        self.show_values();
        self.busy.set(false);
        self.check();
        good
    }

    /// Reads again until something fails or nobody looks.
    async fn repeat(self: &Rc<Self>) {
        while self.repeat.is_active() {
            let seconds = u64::from(whole16(self.interval.value()).max(1));
            glib::timeout_future(Duration::from_secs(seconds)).await;
            let wanted = self.repeat.is_active()
                && self.mode.get() == Mode::Reading
                && self.screens.is_mapped();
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

/// A number of a form, whose limits are known.
fn whole(value: f64) -> u8 {
    u8::try_from(whole16(value)).unwrap_or(u8::MAX)
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "it is limited first"
)]
fn whole16(value: f64) -> u16 {
    value.round().clamp(0.0, 65535.0) as u16
}

/// Copies a file of the user to the maps. Returns false if none was chosen.
async fn add_map(near: &adw::ComboRow) -> Result<bool, String> {
    let filter = gtk::FileFilter::new();
    filter.set_name(Some(&gettext("Maps (TOML)")));
    filter.add_pattern("*.toml");
    let filters = gio::ListStore::new::<gtk::FileFilter>();
    filters.append(&filter);
    let dialog = gtk::FileDialog::builder()
        .title(gettext("Choose a map"))
        .filters(&filters)
        .build();
    let window = near.root().and_downcast::<gtk::Window>();
    let file = match dialog.open_future(window.as_ref()).await {
        Ok(file) => file,
        Err(error) if error.matches(gtk::DialogError::Dismissed) => return Ok(false),
        Err(error) => return Err(error.to_string()),
    };
    let (Some(from), Some(name)) = (file.path(), file.basename()) else {
        return Err(gettext("The file cannot be read."));
    };
    let text = std::fs::read_to_string(from).map_err(|error| error.to_string())?;
    Map::parse(&text)?;
    std::fs::create_dir_all(directory()).map_err(|error| error.to_string())?;
    let mut to = directory().join(name);
    to.set_extension("toml");
    if to.exists() {
        return Err(gettext("There is already a map with this name."));
    }
    std::fs::write(to, text).map_err(|error| error.to_string())?;
    Ok(true)
}

async fn open(page: &BusPage, settings: UartSettings) -> Result<LiveStream, ApiError> {
    let lease = page.lease();
    lease.take().await?;
    let bus = lease.bus().to_owned();
    let open = |client: interpres_client::Client| async move {
        client.modbus_monitor(&bus, &settings).await
    };
    lease.daemon().call(open).await.map(|(_, stream)| stream)
}

/// Sends one request, once.
async fn ask_device(page: &BusPage, request: &ReadRequest) -> Result<Data, ApiError> {
    let asked = ModbusRequest {
        device: request.device(),
        function: request.function().code(),
        start: request.start(),
        count: request.count(),
        wait_ms: u32::try_from(ANSWER.as_millis()).unwrap_or(u32::MAX),
    };
    let bus = page.lease().bus().to_owned();
    let read =
        |client: interpres_client::Client| async move { client.modbus_read(&bus, &asked).await };
    let answer = page.lease().daemon().call(read).await?;
    let start = request.start();
    Ok(if answer.bits.is_empty() {
        let values = answer.registers;
        Data::Registers { start, values }
    } else {
        let values = answer.bits;
        Data::Bits { start, values }
    })
}

/// `100 · 40101`: the number of the network and the one of many manuals.
fn numbers(function: ReadFunction, address: u16) -> String {
    format!("{address} · {}", manual_number(function, address))
}

fn describe_request(request: &ReadRequest) -> String {
    let (function, start) = (request.function(), request.start());
    let last = start.saturating_add(request.count().saturating_sub(1));
    fill(
        &gettext("{table}: from {first} to {last}. In manuals, from {from} to {to}."),
        &[
            ("table", &table_name(function)),
            ("first", &start.to_string()),
            ("last", &last.to_string()),
            ("from", &manual_number(function, start)),
            ("to", &manual_number(function, last)),
        ],
    )
}

fn on_off(on: bool) -> String {
    if on {
        gettext("on (1)")
    } else {
        gettext("off (0)")
    }
}

/// The original content of some addresses.
fn raw(data: &Data, at: usize, count: usize) -> String {
    match data {
        Data::Registers { values, .. } => values
            .iter()
            .skip(at)
            .take(count)
            .map(|value| format!("{value} (0x{value:04X})"))
            .collect::<Vec<_>>()
            .join(", "),
        Data::Bits { values, .. } => values
            .get(at)
            .map_or(String::new(), |on| u8::from(*on).to_string()),
        Data::Written { .. } | Data::Other => String::new(),
    }
}

/// One row for each value of an answer. Nothing gets an invented unit.
fn values(map: Option<&Map>, request: &ReadRequest, data: &Data) -> Vec<(Place, Entry)> {
    let function = request.function();
    let time = clock(now_ns());
    let time = time.split('.').next().unwrap_or_default();
    let place = |address| (function.code(), address);
    let details = |address: u16, count: u16| {
        let at = usize::from(address - request.start());
        fill(
            &gettext("{table} {numbers} · raw {raw} · read at {time}"),
            &[
                ("table", &table_name(function)),
                ("numbers", &numbers(function, address)),
                ("raw", &raw(data, at, count.into())),
                ("time", time),
            ],
        )
    };
    if let Some(map) = map {
        return map
            .values
            .iter()
            .filter_map(|definition| {
                let value = definition.value(request, data)?;
                let address = definition.register();
                let (value, dim) = match value {
                    Value::Bit(on) => (on_off(on), false),
                    Value::Number(number) => (
                        format!("{number} {}", definition.unit).trim_end().into(),
                        false,
                    ),
                    Value::NotANumber => (gettext("the device did not send a number"), true),
                };
                let entry = Entry {
                    title: crate::log::printable(&definition.name),
                    value: crate::log::printable(&value),
                    details: details(address, definition.registers()),
                    recent: false,
                    dim,
                };
                Some((place(address), entry))
            })
            .collect();
    }
    let entries: Vec<_> = match data {
        Data::Registers { values, .. } => values.iter().map(u16::to_string).collect(),
        Data::Bits { values, .. } => values.iter().map(|on| on_off(*on)).collect(),
        Data::Written { .. } | Data::Other => Vec::new(),
    };
    (request.start()..=u16::MAX)
        .zip(entries)
        .map(|(address, value)| {
            let entry = Entry {
                title: numbers(function, address),
                value,
                details: details(address, 1),
                ..Entry::default()
            };
            (place(address), entry)
        })
        .collect()
}

/// `100` or `100-103`.
fn range(start: u16, count: usize) -> String {
    match count {
        0 | 1 => start.to_string(),
        _ => format!("{start}–{}", usize::from(start) + count - 1),
    }
}

fn question(frame: &Frame) -> String {
    let name = translated(function_name(frame.function()));
    match frame.range() {
        // The end of a long row is not visible on a phone.
        Some((start, count)) => format!("{} · {name}", range(start, count.into())),
        None => format!("{name} ({})", frame.function()),
    }
}

fn data_text(data: &Data) -> String {
    let joined = |start: u16, values: Vec<String>| {
        format!("{} = {}", range(start, values.len()), values.join(" "))
    };
    match data {
        Data::Registers { start, values } => {
            joined(*start, values.iter().map(u16::to_string).collect())
        }
        Data::Bits { start, values } => {
            let digits = values.iter().map(|on| u8::from(*on).to_string());
            joined(*start, digits.collect())
        }
        Data::Written { start, count } => fill(
            &gettext("wrote {range}"),
            &[("range", &range(*start, (*count).into()))],
        ),
        Data::Other => gettext("accepted"),
    }
}

/// Time, text and bytes of what was heard.
fn describe(event: &Event) -> (u64, String, Vec<u8>) {
    let to = |frame: &Frame| match frame.address() {
        0 => gettext("everybody"),
        device => device.to_string(),
    };
    let of = |frame: &Frame, text: String| {
        (
            frame.time_ns,
            format!("{}: {text}", to(frame)),
            frame.bytes.clone(),
        )
    };
    match event {
        Event::Request(frame) => {
            let text = gettext("asked {question}");
            of(frame, fill(&text, &[("question", &question(frame))]))
        }
        Event::Response { frame, data } => {
            let text = match data {
                Some(data) => data_text(data),
                None => gettext("answers, but the request was not heard"),
            };
            of(frame, text)
        }
        Event::Exception { frame, code } => {
            let text = fill(
                &gettext("exception {code}, {reason} · {question}"),
                &[
                    ("question", &translated(function_name(frame.function()))),
                    ("reason", &translated(exception_name(*code))),
                    ("code", &code.to_string()),
                ],
            );
            of(frame, text)
        }
        Event::Ambiguous(frame) => {
            let text = gettext("ambiguous, it can be a request or a response");
            (frame.time_ns, text, frame.bytes.clone())
        }
        Event::Invalid { time_ns, bytes } => {
            let text = fill(&gettext("invalid: {bytes}"), &[("bytes", &hex(bytes))]);
            (*time_ns, text, bytes.clone())
        }
        Event::NoResponse { request, doubtful } => {
            let mut text = fill(
                &gettext("no response observed · {question}"),
                &[("question", &question(request))],
            );
            if *doubtful {
                text += ". ";
                text += &gettext("Something wrong was heard, which could be the response");
            }
            of(request, text)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_ways_to_number_agree() {
        for (function, address, number) in [
            (ReadFunction::HoldingRegisters, 0, "40001"),
            (ReadFunction::HoldingRegisters, 9998, "49999"),
            (ReadFunction::HoldingRegisters, 9999, "410000"),
            (ReadFunction::HoldingRegisters, 65535, "465536"),
            (ReadFunction::InputRegisters, 7, "30008"),
            (ReadFunction::DiscreteInputs, 0, "10001"),
            (ReadFunction::Coils, 0, "00001"),
        ] {
            assert_eq!(manual_number(function, address), number);
        }
    }

    #[test]
    fn a_register_without_a_map_has_no_unit() {
        let request = ReadRequest::new(1, ReadFunction::HoldingRegisters, 100, 2).expect("valid");
        let data = Data::Registers {
            start: 100,
            values: vec![2300, 0xff9c],
        };
        let rows = values(None, &request, &data);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].1.title, "100 · 40101");
        assert_eq!(rows[0].1.value, "2300");
        assert!(rows[1].1.details.contains("raw 65436 (0xFF9C)"));
    }
}
