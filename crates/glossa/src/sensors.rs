// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What wireless sensors measure. Only the ones that the user chooses are saved.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    time::{Duration, Instant},
};

use adw::prelude::*;
use gtk::glib;
use interpres_client::{
    LiveStream, RadioMessage, RadioReceiver, SensorKey, SensorReading, SensorsCapture,
    SensorsRequest, StreamRecord,
};
use interpres_common::{
    sensors::{key_text, value_text},
    spectrum::megahertz,
};
use tokio::sync::mpsc;

use crate::{
    bus_page::BusPage,
    daemon::Daemon,
    log::Reception,
    spectrum::hertz,
    text::{fill, gettext, ngettext},
    widgets::{action_button, announce_changes, column, focus_new, note, scrolled, when_pressed},
};

/// The usual frequencies of sensors, in hertz.
const FREQUENCIES: [u64; 2] = [433_920_000, 915_000_000];
/// In seconds.
const TIMES: [u32; 5] = [300, 600, 3600, 6 * 3600, 24 * 3600];
const USUAL_TIME: u32 = 1;
/// Sensors in the list. In a city, hundreds can pass by in a day.
pub const MOST_SENSORS: usize = 100;
/// Records that wait for the interface.
const WAITING: usize = 256;
/// How often the age of the values is written again.
const REFRESH: Duration = Duration::from_secs(10);

/// What a sensor calls its measurement, in the language of the interface. The rest are
/// the names of gases, or have a number.
fn measurement(name: &str) -> String {
    match name {
        "temperature" => gettext("temperature"),
        "set temperature" => gettext("set temperature"),
        "humidity" => gettext("humidity"),
        "moisture" => gettext("soil moisture"),
        "pressure" => gettext("pressure"),
        "wind" => gettext("wind"),
        "wind gust" => gettext("wind gust"),
        "wind direction" => gettext("wind direction"),
        "rain" => gettext("rain"),
        "rain rate" => gettext("rain rate"),
        "light" => gettext("light"),
        "depth" => gettext("depth"),
        "volume" => gettext("volume"),
        "power" => gettext("power"),
        "energy" => gettext("energy"),
        "current" => gettext("current"),
        "voltage" => gettext("voltage"),
        _ => name.to_owned(),
    }
}

fn age(since: Duration) -> String {
    let minutes = usize::try_from(since.as_secs() / 60).unwrap_or(usize::MAX);
    match minutes {
        0 => gettext("Less than a minute ago"),
        1..60 => ngettext("{n} minute ago", "{n} minutes ago", minutes),
        _ => ngettext("{n} hour ago", "{n} hours ago", minutes / 60),
    }
}

fn battery(level: Option<f64>) -> String {
    match level {
        None => gettext("Battery: not reported"),
        Some(level) if level >= 0.995 => gettext("Battery: good"),
        Some(level) if level <= 0.005 => gettext("Battery: low"),
        Some(level) => fill(
            &gettext("Battery: {n} %"),
            &[("n", &format!("{:.0}", level * 100.0))],
        ),
    }
}

/// What the row of a sensor says.
fn about(sensor: &SensorReading, since: Duration) -> String {
    let values = sensor.values.iter();
    let values = values.map(|own| format!("{} {}", measurement(&own.name), value_text(own)));
    let check = match &sensor.check {
        Some(check) => fill(
            &gettext("Its content was checked: {check}"),
            &[("check", check)],
        ),
        None => gettext("Unverified: nothing proves that its values arrived well"),
    };
    let saved = if sensor.saved {
        gettext("Chosen to be saved")
    } else {
        gettext("Not chosen, so it is not saved")
    };
    [
        values.collect::<Vec<_>>().join(" · "),
        format!("{} · {}", age(since), battery(sensor.battery)),
        check,
        saved,
    ]
    .join("\n")
}

/// Asks the daemon to save a sensor or not.
type Choose = Rc<dyn Fn(SensorKey, bool)>;

struct Entry {
    row: adw::ActionRow,
    save: Option<gtk::Switch>,
    /// So that writing the switch does not ask for anything.
    quiet: Rc<Cell<bool>>,
    last: SensorReading,
    heard: Instant,
}

impl Entry {
    fn show(&self) {
        let text = about(&self.last, self.heard.elapsed());
        if self.row.subtitle().as_deref() == Some(text.as_str()) {
            return;
        }
        self.row.set_subtitle(&text);
        if let Some(save) = &self.save {
            // With everything, for who hears the screen.
            let name = fill(
                &gettext("Save {sensor}"),
                &[("sensor", &key_text(&self.last.key))],
            );
            save.update_property(&[
                gtk::accessible::Property::Label(&name),
                gtk::accessible::Property::Description(&text),
            ]);
        }
    }

    fn set_saved(&mut self, saved: bool) {
        self.last.saved = saved;
        if let Some(save) = &self.save {
            self.quiet.set(true);
            save.set_active(saved);
            self.quiet.set(false);
        }
        self.show();
    }
}

/// The list of what was heard. It also shows what another computer saves.
pub struct List {
    pub root: gtk::Box,
    rows: gtk::ListBox,
    entries: RefCell<HashMap<SensorKey, Entry>>,
    nothing: gtk::Label,
    others: gtk::Label,
    heard_others: Cell<u64>,
    left: gtk::Label,
    removed: Cell<u64>,
    lost: gtk::Label,
    choose: Option<Choose>,
}

impl List {
    /// Without `choose`, nothing can be saved from here.
    #[must_use]
    pub fn new(choose: Option<Choose>) -> Rc<Self> {
        let root = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(12)
            .build();
        let description = if choose.is_some() {
            gettext(
                "Some can be of your neighbors. Only the ones that you choose go to the session. \
                 The identifier does not prove which sensor it is: another one can have the \
                 same, and it can change with the battery.",
            )
        } else {
            gettext("Only the ones that the other computer saves are shown.")
        };
        let title = adw::PreferencesGroup::builder()
            .title(gettext("Sensors that were heard"))
            .description(description)
            .build();
        let nothing = note(&gettext(
            "No sensor was heard yet. Many transmit only every few minutes, so this does not \
             mean that they are off.",
        ));
        let rows = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .css_classes(["boxed-list"])
            .name("heard-sensors")
            .visible(false)
            .build();
        rows.update_property(&[gtk::accessible::Property::Label(&gettext(
            "Sensors that were heard",
        ))]);
        let [others, left, lost] = [(); 3].map(|()| note(""));
        lost.add_css_class("error");
        for widget in [
            title.upcast_ref::<gtk::Widget>(),
            nothing.upcast_ref(),
            rows.upcast_ref(),
            others.upcast_ref(),
            left.upcast_ref(),
            lost.upcast_ref(),
        ] {
            root.append(widget);
        }
        let list = Rc::new(Self {
            root,
            rows,
            entries: RefCell::default(),
            nothing,
            others,
            heard_others: Cell::default(),
            left,
            removed: Cell::default(),
            lost,
            choose,
        });
        let weak = Rc::downgrade(&list);
        glib::timeout_add_local(REFRESH, move || match weak.upgrade() {
            Some(list) => {
                list.entries.borrow().values().for_each(Entry::show);
                glib::ControlFlow::Continue
            }
            None => glib::ControlFlow::Break,
        });
        list
    }

    fn clear(&self) {
        for (_, entry) in self.entries.borrow_mut().drain() {
            self.rows.remove(&entry.row);
        }
        self.rows.set_visible(false);
        self.nothing.set_visible(true);
        self.heard_others.set(0);
        self.removed.set(0);
        for label in [&self.others, &self.left, &self.lost] {
            label.set_visible(false);
        }
    }

    /// Whether the user can choose now.
    fn set_open(&self, open: bool) {
        for entry in self.entries.borrow().values() {
            if let Some(save) = &entry.save {
                save.set_sensitive(open);
            }
        }
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.borrow().len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Shows a message in the row of its sensor.
    pub fn add(&self, message: RadioMessage) {
        let Some(sensor) = message.sensor else {
            self.heard_others.set(self.heard_others.get() + 1);
            let level = message
                .level_db
                .map_or_else(|| "?".into(), |level| format!("{level:.1} dB"));
            let now = glib::DateTime::now_local().and_then(|time| time.format("%H:%M:%S"));
            let text = fill(
                &gettext(
                    "Heard, but not a sensor, such as a remote control: {n}. The last one at \
                     {time}, with a relative level of {level}.",
                ),
                &[
                    ("n", &self.heard_others.get().to_string()),
                    ("time", &now.map(String::from).unwrap_or_default()),
                    ("level", &level),
                ],
            );
            self.others.set_label(&text);
            self.others.set_visible(true);
            return;
        };
        let mut entries = self.entries.borrow_mut();
        if let Some(entry) = entries.get_mut(&sensor.key) {
            // A message from before a choice does not undo it.
            let saved = entry.last.saved;
            entry.last = sensor;
            entry.last.saved = saved;
            entry.heard = Instant::now();
            entry.show();
            return;
        }
        if entries.len() >= MOST_SENSORS {
            let old = entries.iter().filter(|(_, own)| !own.last.saved);
            let old = old.min_by_key(|(_, own)| own.heard);
            // The ones that are saved are fewer than the limit.
            if let Some(key) = old.map(|(key, _)| key.clone())
                && let Some(entry) = entries.remove(&key)
            {
                self.rows.remove(&entry.row);
                self.removed.set(self.removed.get() + 1);
                let text = fill(
                    &gettext(
                        "There are too many, so the ones heard the longest ago left the list: \
                         {n}.",
                    ),
                    &[("n", &self.removed.get().to_string())],
                );
                self.left.set_label(&text);
                self.left.set_visible(true);
            }
        }
        let entry = self.entry(sensor);
        self.rows.append(&entry.row);
        self.rows.set_visible(true);
        self.nothing.set_visible(false);
        entries.insert(entry.last.key.clone(), entry);
    }

    fn entry(&self, sensor: SensorReading) -> Entry {
        let row = adw::ActionRow::builder()
            .use_markup(false)
            .title(key_text(&sensor.key))
            .build();
        let quiet = Rc::new(Cell::new(false));
        let save = self.choose.clone().map(|choose| {
            let save = gtk::Switch::builder()
                .valign(gtk::Align::Center)
                .active(sensor.saved)
                .build();
            let (key, quiet) = (sensor.key.clone(), Rc::clone(&quiet));
            save.connect_active_notify(move |save| {
                if !quiet.get() {
                    choose(key.clone(), save.is_active());
                }
            });
            let title = gtk::Label::new(Some(&gettext("Save")));
            row.add_suffix(&title);
            row.add_suffix(&save);
            row.set_activatable_widget(Some(&save));
            save
        });
        let entry = Entry {
            row,
            save,
            quiet,
            last: sensor,
            heard: Instant::now(),
        };
        entry.show();
        entry
    }

    fn set_saved(&self, key: &SensorKey, saved: bool) {
        if let Some(entry) = self.entries.borrow_mut().get_mut(key) {
            entry.set_saved(saved);
        }
    }

    fn show_lost(&self, lost: u64) {
        let text = gettext("Messages that are not in this list: {n}.");
        self.lost
            .set_label(&fill(&text, &[("n", &lost.to_string())]));
        self.lost.set_visible(true);
    }

    /// Shows everything that arrives, and returns why it ended.
    async fn receive(self: &Rc<Self>, daemon: &Daemon, stream: LiveStream) -> String {
        let (sender, mut records) = mpsc::channel(WAITING);
        let (missed, mut news) = mpsc::unbounded_channel();
        let _reception = Reception::start(daemon, stream, move |record| {
            // Nothing waits for the interface.
            if let Err(mpsc::error::TrySendError::Full(record)) = sender.try_send(record) {
                let _ = missed.send(match record {
                    StreamRecord::Data { .. } => None,
                    other => Some(other),
                });
            }
        });
        let (mut late, mut before, mut shown) = (0, 0, 0);
        let mut reason = String::new();
        let list = Rc::downgrade(self);
        loop {
            let record = records.recv().await;
            let Some(list) = list.upgrade() else {
                return reason;
            };
            let ended = record.is_none();
            let mut arrived: Vec<_> = record.into_iter().map(Some).collect();
            while let Ok(record) = news.try_recv() {
                arrived.push(record);
            }
            for record in arrived {
                match record {
                    Some(StreamRecord::Data { data, .. }) => match RadioMessage::decode(&data) {
                        Ok(message) => list.add(message),
                        Err(_) => late += 1,
                    },
                    None => late += 1,
                    Some(StreamRecord::Loss(losses)) => before = losses.client,
                    Some(StreamRecord::End { reason: own }) => reason = own,
                    Some(StreamRecord::Hello { .. } | StreamRecord::Errors(_)) => {}
                }
            }
            if late + before != shown {
                shown = late + before;
                list.show_lost(shown);
            }
            if ended {
                return reason;
            }
        }
    }
}

/// The sensors that another computer saves.
#[must_use]
pub fn of_another(daemon: &Daemon, stream: LiveStream) -> gtk::Widget {
    let list = List::new(None);
    let content = column();
    let ended = note("");
    announce_changes(&ended);
    content.append(&ended);
    content.append(&list.root);
    let root = scrolled(&content);
    let daemon = daemon.clone();
    let task = glib::spawn_future_local(async move {
        let reason = list.receive(&daemon, stream).await;
        let text = fill(
            &gettext("Reception ended: {reason}"),
            &[("reason", &reason)],
        );
        ended.set_label(&text);
        ended.set_visible(true);
    });
    root.connect_destroy(move |_| task.abort());
    root.upcast()
}

struct View {
    page: glib::WeakRef<BusPage>,
    group: adw::PreferencesGroup,
    prepare: gtk::Button,
    settings: gtk::Box,
    /// The usual frequencies and the one that is written.
    frequencies: Vec<(adw::ActionRow, gtk::CheckButton)>,
    written: adw::EntryRow,
    gain: adw::ComboRow,
    time: adw::ComboRow,
    receiver: RefCell<Option<RadioReceiver>>,
    start: gtk::Button,
    stop: gtk::Button,
    result: gtk::Label,
    list: Rc<List>,
}

/// Fills the page of a bus.
#[must_use]
pub fn view(page: &BusPage) -> gtk::Widget {
    let content = column();
    let view = Rc::new_cyclic(|weak: &std::rc::Weak<View>| {
        let weak = weak.clone();
        let choose: Choose = Rc::new(move |key, saved| {
            if let Some(view) = weak.upgrade() {
                glib::spawn_future_local(async move { view.choose(key, saved).await });
            }
        });
        View::new(page, &content, List::new(Some(choose)))
    });
    view.connect();
    page.keep(view);
    scrolled(&content).upcast()
}

fn time_name(seconds: u32) -> String {
    match seconds {
        3600.. => ngettext("{n} hour", "{n} hours", seconds as usize / 3600),
        _ => ngettext("{n} minute", "{n} minutes", seconds as usize / 60),
    }
}

/// How a reception ended, in the words of the user.
fn ending(capture: &SensorsCapture) -> String {
    let saved = ngettext(
        "{n} message saved",
        "{n} messages saved",
        usize::try_from(capture.saved).unwrap_or(usize::MAX),
    );
    let mut lines = Vec::new();
    if capture.complete {
        lines.push(fill(&gettext("Complete: {saved}."), &[("saved", &saved)]));
    } else {
        lines.push(fill(&gettext("INCOMPLETE: {saved}."), &[("saved", &saved)]));
        let problem = capture.problem.trim_end_matches('.');
        lines.push(format!("{problem}. {}", capture.action));
    }
    if capture.saved + capture.not_chosen + capture.others == 0 {
        lines.push(fill(
            &gettext(
                "Nothing was heard at {frequency}. Many sensors transmit only every few minutes, \
                 so this does not mean that they are off.",
            ),
            &[("frequency", &megahertz(capture.request.frequency_hz))],
        ));
    }
    let not_chosen = gettext("Messages of sensors that you did not choose: {n}.");
    let not_understood = gettext("Messages that were not understood and were discarded: {n}.");
    let not_stored = gettext("Messages that did not reach the disk: {n}.");
    for (count, text) in [
        (capture.not_chosen, not_chosen),
        (capture.not_understood, not_understood),
        (capture.not_stored, not_stored),
    ] {
        if count > 0 {
            lines.push(fill(&text, &[("n", &count.to_string())]));
        }
    }
    if !capture.receiver.is_range_known() {
        lines.push(gettext(
            "It is not known whether this tuner reaches this frequency.",
        ));
    }
    if !capture.file.is_empty() {
        lines.push(fill(
            &gettext("{file} of the session {session}. Export it in Sessions."),
            &[("file", &capture.file), ("session", &capture.session)],
        ));
    }
    lines.join("\n")
}

impl View {
    fn new(page: &BusPage, root: &gtk::Box, list: Rc<List>) -> Self {
        let group = adw::PreferencesGroup::builder()
            .title(gettext("Receiver"))
            .description(gettext(
                "It only receives. Connect an antenna, and never the output of a transmitter, \
                 which destroys it.",
            ))
            .build();
        root.append(&group);
        let prepare = action_button("system-search-symbolic", &gettext("Prepare the receiver"));
        root.append(&prepare);
        let settings = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(12)
            .visible(false)
            .build();
        let where_ = adw::PreferencesGroup::builder()
            .title(gettext("Frequency of the sensors"))
            .description(gettext("It is usually on the label of the sensor."))
            .build();
        let mut frequencies: Vec<(adw::ActionRow, gtk::CheckButton)> = Vec::new();
        let names = FREQUENCIES.map(megahertz);
        for name in names.into_iter().chain([gettext("Another frequency")]) {
            let check = gtk::CheckButton::builder()
                .valign(gtk::Align::Center)
                .build();
            check.update_property(&[gtk::accessible::Property::Label(&name)]);
            check.set_group(frequencies.first().map(|(_, first)| first));
            let row = adw::ActionRow::builder()
                .use_markup(false)
                .title(&name)
                .activatable_widget(&check)
                .build();
            row.add_prefix(&check);
            where_.add(&row);
            frequencies.push((row, check));
        }
        let written = adw::EntryRow::builder()
            .title(gettext("Frequency, in MHz"))
            .input_purpose(gtk::InputPurpose::Number)
            .visible(false)
            .build();
        where_.add(&written);
        settings.append(&where_);
        let how = adw::PreferencesGroup::new();
        let gain = adw::ComboRow::builder().title(gettext("Gain")).build();
        let names = TIMES.map(time_name);
        let names: Vec<_> = names.iter().map(String::as_str).collect();
        let time = adw::ComboRow::builder()
            .title(gettext("Time"))
            .model(&gtk::StringList::new(&names))
            .selected(USUAL_TIME)
            .build();
        how.add(&gain);
        how.add(&time);
        settings.append(&how);
        let start = action_button("media-record-symbolic", &gettext("Start"));
        settings.append(&start);
        root.append(&settings);
        let stop = action_button("process-stop-symbolic", &gettext("Stop"));
        stop.set_visible(false);
        root.append(&stop);
        let result = note("");
        result.set_selectable(true);
        announce_changes(&result);
        root.append(&result);
        list.root.set_visible(false);
        root.append(&list.root);
        Self {
            page: page.downgrade(),
            group,
            prepare,
            settings,
            frequencies,
            written,
            gain,
            time,
            receiver: RefCell::default(),
            start,
            stop,
            result,
            list,
        }
    }

    fn connect(self: &Rc<Self>) {
        when_pressed(&self.prepare, self, async |view| view.describe().await);
        when_pressed(&self.start, self, async |view| {
            view.prepare.set_sensitive(false);
            view.settings.set_sensitive(false);
            view.capture().await;
            view.stop.set_visible(false);
            view.list.set_open(false);
            view.settings.set_sensitive(true);
            view.prepare.set_sensitive(true);
        });
        when_pressed(&self.stop, self, async |view| {
            let Some(page) = view.page.upgrade() else {
                return;
            };
            let bus = page.lease().bus().to_owned();
            let daemon = page.lease().daemon();
            let stopped = daemon.call(|client| async move { client.radio_stop(&bus).await });
            page.report(stopped.await);
        });
        if let Some((_, other)) = self.frequencies.last() {
            let view = Rc::downgrade(self);
            other.connect_toggled(move |other| {
                if let Some(view) = view.upgrade() {
                    view.written.set_visible(other.is_active());
                }
            });
        }
    }

    async fn describe(&self) {
        let Some(page) = self.page.upgrade() else {
            return;
        };
        let bus = page.lease().bus().to_owned();
        let done = async {
            page.lease().take().await?;
            let daemon = page.lease().daemon();
            daemon
                .call(|client| async move { client.radio_describe(&bus).await })
                .await
        };
        let receiver = page.report(done.await);
        self.settings.set_visible(receiver.is_some());
        if let Some(receiver) = receiver {
            self.show_receiver(receiver);
        }
    }

    fn show_receiver(&self, receiver: RadioReceiver) {
        let reach = if receiver.is_range_known() {
            String::new()
        } else {
            let text = gettext("It is not known which frequencies this tuner reaches.");
            format!("\n{text}")
        };
        let text = format!("{}{reach}", receiver.tuner);
        self.group.set_description(Some(&text));
        for ((row, check), hz) in self.frequencies.iter().zip(FREQUENCIES) {
            let good = receiver.reaches(hz, hz);
            row.set_visible(good);
            if !good {
                check.set_active(false);
            }
        }
        if !self.frequencies.iter().any(|(_, check)| check.is_active()) {
            let usable = self.frequencies.iter().find(|own| own.0.is_visible());
            if let Some((_, check)) = usable {
                check.set_active(true);
            }
        }
        let mut names = vec![gettext("Automatic")];
        let gains = receiver.gains_tenths.iter().rev();
        names.extend(gains.map(|gain| format!("{:.1} dB", f64::from(*gain) / 10.0)));
        let names: Vec<_> = names.iter().map(String::as_str).collect();
        self.gain.set_model(Some(&gtk::StringList::new(&names)));
        self.receiver.replace(Some(receiver));
    }

    /// What the form says, or why it cannot be done.
    fn request(&self) -> Result<SensorsRequest, String> {
        let chosen = self.frequencies.iter().position(|own| own.1.is_active());
        let ready = chosen.and_then(|place| FREQUENCIES.get(place)).copied();
        let written = ready.or_else(|| hertz(&self.written.text()));
        let frequency_hz = written
            .ok_or_else(|| gettext("Write the frequency of the sensor in MHz, such as 868.3."))?;
        let receiver = self.receiver.borrow();
        let gains = receiver.as_ref().map(|own| own.gains_tenths.as_slice());
        let place = usize::try_from(self.gain.selected()).unwrap_or_default();
        let place = place.checked_sub(1);
        let gain = place.and_then(|place| gains.unwrap_or_default().iter().rev().nth(place));
        let time = usize::try_from(self.time.selected()).unwrap_or(usize::MAX);
        Ok(SensorsRequest {
            frequency_hz,
            automatic_gain: gain.is_none(),
            gain_tenths: gain.copied().unwrap_or_default(),
            seconds: TIMES.get(time).copied().unwrap_or(TIMES[0]),
            // The identifiers can change, so each reception starts without any.
            saved: Vec::new(),
        })
    }

    async fn choose(self: Rc<Self>, key: SensorKey, saved: bool) {
        let Some(page) = self.page.upgrade() else {
            return;
        };
        let bus = page.lease().bus().to_owned();
        let asked = key.clone();
        let daemon = page.lease().daemon();
        let done = daemon
            .call(|client| async move { client.radio_choose(&bus, asked, saved).await })
            .await;
        let done = page.report(done).is_some();
        // What it says is what the daemon does.
        self.list.set_saved(&key, saved == done);
    }

    async fn capture(self: &Rc<Self>) {
        let Some(page) = self.page.upgrade() else {
            return;
        };
        self.result.set_visible(false);
        self.result.set_label("");
        self.result.remove_css_class("error");
        let request = match self.request() {
            Ok(request) => request,
            Err(text) => {
                self.result.set_label(&text);
                self.result.set_visible(true);
                return;
            }
        };
        // They must not keep the page: if it is closed, the daemon ends the reception.
        let daemon = page.lease().daemon().clone();
        let bus = page.lease().bus().to_owned();
        let started = async {
            page.lease().take().await?;
            let bus = bus.clone();
            daemon
                .call(|client| async move { client.radio_receive(&bus, request).await })
                .await
        };
        let Some((_, stream)) = page.report(started.await) else {
            return;
        };
        drop(page);
        self.list.clear();
        self.list.root.set_visible(true);
        self.stop.set_visible(true);
        focus_new(&self.stop);
        self.list.receive(&daemon, stream).await;
        self.stop.set_visible(false);
        let done = daemon
            .call(|client| async move { client.radio_sensors(&bus).await })
            .await;
        let done = self.page.upgrade().and_then(|page| page.report(done));
        let Some(capture) = done else { return };
        if !capture.complete {
            self.result.add_css_class("error");
        }
        self.result.set_label(&ending(&capture));
        self.result.set_visible(true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_battery_that_says_nothing_is_not_good() {
        assert_eq!(battery(None), "Battery: not reported");
        assert_eq!(battery(Some(1.0)), "Battery: good");
        assert_eq!(battery(Some(0.0)), "Battery: low");
        assert_eq!(battery(Some(0.4)), "Battery: 40 %");
    }
}
