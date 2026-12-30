// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The list of what sends measurements by radio, with one row for each one. Only the ones
//! that the user chooses are saved.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    hash::Hash,
    rc::Rc,
    time::{Duration, Instant},
};

use adw::prelude::*;
use gtk::glib;
use interpres_client::{LiveStream, SensorValue, StreamRecord};
use interpres_common::sensors::value_text;
use tokio::sync::mpsc;

use crate::{
    daemon::Daemon,
    log::Reception,
    text::{fill, gettext, ngettext},
    widgets::{announce_changes, column, note, scrolled},
};

/// Rows in the list. In a city, hundreds can pass by in a day.
pub const MOST: usize = 100;
/// Records that wait for the interface.
const WAITING: usize = 256;
/// How often the age of the values is written again.
const REFRESH: Duration = Duration::from_secs(10);

/// The last message of something that measures.
pub trait Reading: 'static {
    /// What tells it apart from the others.
    type Key: Clone + Eq + Hash + 'static;

    fn key(&self) -> Self::Key;
    /// How it is called.
    fn title(&self) -> String;
    /// What its row says, some time after it arrived.
    fn about(&self, since: Duration) -> String;
    fn is_saved(&self) -> bool;
    fn set_saved(&mut self, saved: bool);
}

/// What a message is for the list.
pub enum Heard<R> {
    Reading(R),
    /// Something else, with its level.
    Other(Option<f64>),
    /// Nothing that the list shows.
    Nothing,
}

/// What a list says, in the language of the interface.
pub struct Words {
    /// Name of the list for the tests.
    pub name: &'static str,
    pub title: String,
    pub description: String,
    /// While nothing was heard, after so long.
    pub nothing: fn(Duration) -> String,
    /// How many times something else was heard, and the level of the last one.
    pub others: fn(u64, Option<f64>) -> String,
}

/// The values of a message in a line.
#[must_use]
pub fn values_text(values: &[SensorValue]) -> String {
    let values = values.iter();
    let values = values.map(|own| format!("{} {}", measurement(&own.name), value_text(own)));
    values.collect::<Vec<_>>().join(" · ")
}

/// Whether it is being saved, in words.
#[must_use]
pub fn saved_text(saved: bool) -> String {
    if saved {
        gettext("Chosen to be saved")
    } else {
        gettext("Not chosen, so it is not saved")
    }
}

/// What a device calls its measurement, in the language of the interface. The rest are
/// the names of gases.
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
        "battery" => gettext("battery"),
        "supply voltage" => gettext("supply voltage"),
        // One of several, such as `voltage 2`.
        _ => match name.rsplit_once(' ') {
            Some((of, number)) if number.bytes().all(|b| b.is_ascii_digit()) => {
                format!("{} {number}", measurement(of))
            }
            _ => name.to_owned(),
        },
    }
}

#[must_use]
pub fn age(since: Duration) -> String {
    let minutes = usize::try_from(since.as_secs() / 60).unwrap_or(usize::MAX);
    match minutes {
        0 => gettext("Less than a minute ago"),
        1..60 => ngettext("{n} minute ago", "{n} minutes ago", minutes),
        _ => ngettext("{n} hour ago", "{n} hours ago", minutes / 60),
    }
}

/// Asks the daemon to save something or not.
pub type Choose<K> = Rc<dyn Fn(K, bool)>;

struct Entry<R> {
    row: adw::ActionRow,
    save: Option<gtk::Switch>,
    /// So that writing the switch does not ask for anything.
    quiet: Rc<Cell<bool>>,
    last: R,
    heard: Instant,
}

impl<R: Reading> Entry<R> {
    fn show(&self) {
        let (title, text) = (self.last.title(), self.last.about(self.heard.elapsed()));
        if self.row.subtitle().as_deref() == Some(text.as_str()) && self.row.title() == title {
            return;
        }
        self.row.set_title(&title);
        self.row.set_subtitle(&text);
        if let Some(save) = &self.save {
            // With everything, for who hears the screen.
            let name = fill(&gettext("Save {sensor}"), &[("sensor", &title)]);
            save.update_property(&[
                gtk::accessible::Property::Label(&name),
                gtk::accessible::Property::Description(&text),
            ]);
        }
    }

    fn set_saved(&mut self, saved: bool) {
        self.last.set_saved(saved);
        if let Some(save) = &self.save {
            self.quiet.set(true);
            save.set_active(saved);
            self.quiet.set(false);
        }
        self.show();
    }
}

/// The list of what was heard. It also shows what another computer saves.
pub struct List<R: Reading> {
    pub root: gtk::Box,
    rows: gtk::ListBox,
    entries: RefCell<HashMap<R::Key, Entry<R>>>,
    words: Words,
    started: Cell<Instant>,
    nothing: gtk::Label,
    others: gtk::Label,
    heard_others: Cell<u64>,
    left: gtk::Label,
    removed: Cell<u64>,
    lost: gtk::Label,
    choose: Option<Choose<R::Key>>,
}

impl<R: Reading> List<R> {
    /// Without `choose`, nothing can be saved from here.
    #[must_use]
    pub fn new(words: Words, choose: Option<Choose<R::Key>>) -> Rc<Self> {
        let root = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(12)
            .build();
        let title = adw::PreferencesGroup::builder()
            .title(&words.title)
            .description(&words.description)
            .build();
        let nothing = note(&(words.nothing)(Duration::ZERO));
        let rows = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .css_classes(["boxed-list"])
            .name(words.name)
            .visible(false)
            .build();
        rows.update_property(&[gtk::accessible::Property::Label(&words.title)]);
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
            words,
            started: Cell::new(Instant::now()),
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
                list.show_waiting();
                glib::ControlFlow::Continue
            }
            None => glib::ControlFlow::Break,
        });
        list
    }

    /// How long nothing was heard.
    fn show_waiting(&self) {
        let waited = self.started.get().elapsed();
        self.nothing.set_label(&(self.words.nothing)(waited));
    }

    pub fn clear(&self) {
        self.started.set(Instant::now());
        self.show_waiting();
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
    pub fn set_open(&self, open: bool) {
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

    /// Shows a message in the row of who sent it.
    pub fn add(&self, message: Heard<R>) {
        let reading = match message {
            Heard::Reading(reading) => reading,
            Heard::Nothing => return,
            Heard::Other(level) => {
                self.heard_others.set(self.heard_others.get() + 1);
                let text = (self.words.others)(self.heard_others.get(), level);
                self.others.set_label(&text);
                self.others.set_visible(true);
                return;
            }
        };
        let mut entries = self.entries.borrow_mut();
        if let Some(entry) = entries.get_mut(&reading.key()) {
            // A message from before a choice does not undo it.
            let saved = entry.last.is_saved();
            entry.last = reading;
            entry.last.set_saved(saved);
            entry.heard = Instant::now();
            entry.show();
            return;
        }
        if entries.len() >= MOST {
            let old = entries.iter().filter(|(_, own)| !own.last.is_saved());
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
        let entry = self.entry(reading);
        self.rows.append(&entry.row);
        self.rows.set_visible(true);
        self.nothing.set_visible(false);
        entries.insert(entry.last.key(), entry);
    }

    fn entry(&self, reading: R) -> Entry<R> {
        let row = adw::ActionRow::builder()
            .use_markup(false)
            .title(reading.title())
            .build();
        let quiet = Rc::new(Cell::new(false));
        let save = self.choose.clone().map(|choose| {
            let save = gtk::Switch::builder()
                .valign(gtk::Align::Center)
                .active(reading.is_saved())
                .build();
            let (key, quiet) = (reading.key(), Rc::clone(&quiet));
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
            last: reading,
            heard: Instant::now(),
        };
        entry.show();
        entry
    }

    pub fn set_saved(&self, key: &R::Key, saved: bool) {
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

    /// Shows everything that arrives, once `read` understands it, and returns why it ended.
    pub async fn receive(
        self: &Rc<Self>,
        daemon: &Daemon,
        stream: LiveStream,
        read: impl Fn(&[u8]) -> Result<Heard<R>, String>,
    ) -> String {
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
                    Some(StreamRecord::Data { data, .. }) => match read(&data) {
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

/// What another computer saves.
#[must_use]
pub fn of_another<R: Reading>(
    daemon: &Daemon,
    stream: LiveStream,
    words: Words,
    read: impl Fn(&[u8]) -> Result<Heard<R>, String> + 'static,
) -> gtk::Widget {
    let list = List::new(words, None);
    let content = column();
    let ended = note("");
    announce_changes(&ended);
    content.append(&ended);
    content.append(&list.root);
    let root = scrolled(&content);
    let daemon = daemon.clone();
    let task = glib::spawn_future_local(async move {
        let reason = list.receive(&daemon, stream, read).await;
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
