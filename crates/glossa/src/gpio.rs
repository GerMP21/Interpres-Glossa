// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! GPIO: the state of each line, outputs and changes.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use adw::prelude::*;
use gtk::glib;
use interpres_client::{ApiError, GpioDirection, GpioEdge, GpioLine};

use crate::{
    bus_page::BusPage,
    daemon::State,
    edges::EdgeList,
    log::{Content, Line, LogView, Marks, now_ns},
    text::{self, fill, gettext},
    widgets::{action_button, column, note, scrolled, when_pressed},
};

/// Time between readings of a line that is watched. Shorter changes are lost.
const WATCH: Duration = Duration::from_millis(50);

/// What is known about a line, always from the daemon.
#[derive(Clone, Debug, Eq, PartialEq)]
enum Known {
    /// Nobody knows it now, whatever it was before.
    Unknown,
    Input(bool),
    Output(bool),
    UsedBy(String),
    /// It cannot be read, and why.
    Failed(String),
}

impl Known {
    fn describe(&self) -> String {
        match self {
            Self::Unknown => gettext("State unknown"),
            Self::Input(false) => gettext("Input, low"),
            Self::Input(true) => gettext("Input, high"),
            Self::Output(false) => gettext("Output, low"),
            Self::Output(true) => gettext("Output, high"),
            Self::UsedBy(program) => fill(
                &gettext("In use by {program}"),
                &[("program", &keeper(program))],
            ),
            Self::Failed(reason) => reason.clone(),
        }
    }
}

/// Who keeps a line of a bridge. Another program keeps its own name.
fn keeper(name: &str) -> String {
    match name {
        "the I2C bus" => gettext("the I2C bus"),
        "the SPI bus" => gettext("the SPI bus"),
        "the serial ports" => gettext("the serial ports"),
        "the Pico itself" => gettext("the Pico itself"),
        other => other.to_owned(),
    }
}

struct Entry {
    number: u32,
    row: adw::ExpanderRow,
    low: gtk::Button,
    high: gtk::Button,
    watch: gtk::ToggleButton,
    changes: adw::ActionRow,
    /// Whether its edges are wanted, if the bridge announces them.
    chosen: adw::SwitchRow,
    options: adw::ActionRow,
}

/// What only bridges that announce edges have.
struct Edges {
    group: adw::PreferencesGroup,
    which: adw::ComboRow,
    lines: adw::ActionRow,
    start: gtk::Button,
    stop: gtk::Button,
    list: Rc<EdgeList>,
}

/// In the order of the list where they are chosen.
const EDGES: [GpioEdge; 3] = [GpioEdge::Both, GpioEdge::Rising, GpioEdge::Falling];

impl Edges {
    fn new() -> Self {
        let group = adw::PreferencesGroup::builder()
            .title(gettext("Edges"))
            .description(gettext(
                "Every change of the lines that you choose above, in the order of the board. They \
                 are inputs meanwhile.",
            ))
            .visible(false)
            .build();
        let names = [gettext("Both"), gettext("Rising"), gettext("Falling")];
        let names = names.each_ref().map(String::as_str);
        let which = adw::ComboRow::builder()
            .title(gettext("Which edges"))
            .model(&gtk::StringList::new(&names))
            .build();
        group.add(&which);
        let lines = adw::ActionRow::builder()
            .title(gettext("Chosen lines"))
            .use_markup(false)
            .build();
        let start = action_button("media-playback-start-symbolic", &gettext("Watch the edges"));
        let stop = action_button("media-playback-stop-symbolic", &gettext("Stop watching"));
        for button in [&start, &stop] {
            button.set_valign(gtk::Align::Center);
            button.set_margin_top(6);
        }
        stop.set_visible(false);
        group.add(&lines);
        group.add(&start);
        group.add(&stop);
        let list = EdgeList::new();
        list.root.set_visible(false);
        list.root.set_margin_top(12);
        group.add(&list.root);
        Self {
            group,
            which,
            lines,
            start,
            stop,
            list,
        }
    }
}

struct View {
    page: glib::WeakRef<BusPage>,
    group: adw::PreferencesGroup,
    entries: RefCell<Vec<Rc<Entry>>>,
    /// Lines that this page tried to make outputs.
    ours: RefCell<Vec<u32>>,
    log: LogView,
    edges: Edges,
    /// Whether its edges are being watched.
    watching: Cell<bool>,
    /// Connection of the last reading.
    generation: Cell<Option<u64>>,
}

/// Fills the page of a bus.
#[must_use]
pub fn view(page: &BusPage) -> gtk::Widget {
    let content = column();
    let group = adw::PreferencesGroup::builder()
        .title(gettext("Lines"))
        .description(gettext(
            "A pin only gives a few milliamperes. Use a module with a transistor to control a \
             relay.",
        ))
        .build();
    content.append(&group);
    let refresh = action_button("view-refresh-symbolic", &gettext("Read again"));
    content.append(&refresh);
    content.append(&note(&gettext(
        "The numbers are those of the chip: in an MCP2221, line 0 is GP0, and in a CP2112, \
         GPIO.0. They are not the numbers of its legs.",
    )));
    let log = LogView::default();
    log.set_visible(false);
    log.set_height_request(280);
    log.set_format(Rc::new(|data| {
        let text = if data[1] == 1 {
            gettext("Line {line}: high")
        } else {
            gettext("Line {line}: low")
        };
        fill(&text, &[("line", &data[0].to_string())])
    }));
    content.append(&log);
    let edges = Edges::new();
    content.append(&edges.group);

    let view = Rc::new(View {
        page: page.downgrade(),
        group,
        entries: RefCell::default(),
        ours: RefCell::default(),
        log,
        edges,
        watching: Cell::default(),
        generation: Cell::default(),
    });
    when_pressed(&view.edges.start, &view, async |view| {
        view.watch_edges().await
    });
    when_pressed(&view.edges.stop, &view, async |view| {
        view.stop_edges().await
    });
    when_pressed(&refresh, &view, async |view| {
        if let Some(page) = view.page.upgrade() {
            page.report(Ok(()));
        }
        view.refresh().await;
    });
    let weak = Rc::downgrade(&view);
    page.connect_released(move |_| {
        if let Some(view) = weak.upgrade() {
            glib::spawn_future_local(async move { view.refresh().await });
        }
    });
    let weak = Rc::downgrade(&view);
    page.lease().daemon().follow(page, move |page, state| {
        if let Some(view) = weak.upgrade() {
            view.follow(page, state);
        }
    });
    page.keep(view);
    scrolled(&content).upcast()
}

impl View {
    /// A line cannot keep its last level when nobody can read it.
    fn follow(self: &Rc<Self>, page: &BusPage, state: &State) {
        if page.is_ready() {
            let generation = state.equipment().map(|e| e.generation);
            if self.generation.replace(generation) != generation {
                let view = Rc::clone(self);
                glib::spawn_future_local(async move { view.refresh().await });
            }
        } else {
            self.generation.set(None);
            for entry in self.entries.borrow().iter() {
                entry.show(&Known::Unknown);
                entry.watch.set_active(false);
            }
        }
    }

    /// Asks the daemon for the state of every line.
    async fn refresh(self: &Rc<Self>) {
        let Some(page) = self.page.upgrade() else {
            return;
        };
        // A previous error stays, because this reading does not solve it.
        let (lines, has_edges) = match read_lines(&page).await {
            Ok(found) => found,
            Err(error) => {
                page.report::<()>(Err(error));
                return;
            }
        };
        if self.entries.borrow().len() != lines.len() {
            self.create(&lines);
        }
        self.edges.group.set_visible(has_edges);
        for ((line, known), entry) in lines.iter().zip(self.entries.borrow().iter()) {
            let name = if line.name.is_empty() {
                line.line.to_string()
            } else {
                format!("{} ({})", line.line, line.name)
            };
            let title = fill(&gettext("Line {line}"), &[("line", &name)]);
            entry.row.set_title(&title);
            entry.show(known);
            entry.changes.set_visible(!has_edges);
            entry.chosen.set_visible(has_edges);
        }
        let mut ours = self.ours.borrow_mut();
        ours.retain(|number| {
            let line = lines.iter().find(|(line, _)| line.line == *number);
            line.is_some_and(|(line, _)| line.direction == GpioDirection::Output)
        });
        page.set_outputs(ours.clone());
        drop(ours);
        self.show_chosen();
    }

    /// The lines whose edges are wanted.
    fn chosen(&self) -> Vec<u32> {
        let entries = self.entries.borrow();
        let chosen = entries
            .iter()
            .filter(|entry| entry.chosen.is_active() && entry.chosen.is_sensitive());
        chosen.map(|entry| entry.number).collect()
    }

    fn show_chosen(&self) {
        let chosen = self.chosen();
        let text: Vec<_> = chosen.iter().map(u32::to_string).collect();
        let text = if text.is_empty() {
            gettext("None. Open a line above and choose it.")
        } else {
            text.join(", ")
        };
        self.edges.lines.set_subtitle(&text);
        self.edges.start.set_sensitive(!chosen.is_empty());
    }

    fn set_watching(&self, watching: bool) {
        self.watching.set(watching);
        self.edges.start.set_visible(!watching);
        self.edges.stop.set_visible(watching);
        self.edges.which.set_sensitive(!watching);
        for entry in self.entries.borrow().iter() {
            entry.row.set_sensitive(!watching);
        }
    }

    async fn watch_edges(self: &Rc<Self>) {
        let Some(page) = self.page.upgrade() else {
            return;
        };
        let (bus, lines) = (page.lease().bus().to_owned(), self.chosen());
        let which = usize::try_from(self.edges.which.selected()).unwrap_or_default();
        let edge = EDGES.get(which).copied().unwrap_or(GpioEdge::Both);
        let done = async {
            page.lease().take().await?;
            let daemon = page.lease().daemon();
            daemon
                .call(|client| async move { client.gpio_watch_edges(&bus, &lines, edge).await })
                .await
        };
        let Some((_, stream)) = page.report(done.await) else {
            return;
        };
        self.set_watching(true);
        self.edges.list.root.set_visible(true);
        let weak = Rc::downgrade(self);
        let daemon = page.lease().daemon();
        let ended = move || {
            if let Some(view) = weak.upgrade() {
                view.set_watching(false);
                glib::spawn_future_local(async move { view.refresh().await });
            }
        };
        self.edges
            .list
            .start(daemon, stream, Marks::default(), ended);
    }

    async fn stop_edges(&self) {
        let Some(page) = self.page.upgrade() else {
            return;
        };
        let bus = page.lease().bus().to_owned();
        let daemon = page.lease().daemon();
        let stopped = daemon.call(|client| async move { client.gpio_stop_edges(&bus).await });
        page.report(stopped.await);
    }

    fn create(self: &Rc<Self>, lines: &[(GpioLine, Known)]) {
        let mut entries = self.entries.borrow_mut();
        for entry in entries.drain(..) {
            self.group.remove(&entry.row);
        }
        for (line, _) in lines {
            let entry = Rc::new(Entry::new(line.line));
            self.group.add(&entry.row);
            for (button, high) in [(&entry.low, false), (&entry.high, true)] {
                let number = line.line;
                when_pressed(button, self, async move |view| view.set(number, high).await);
            }
            let view = Rc::downgrade(self);
            entry.chosen.connect_active_notify(move |_| {
                if let Some(view) = view.upgrade() {
                    view.show_chosen();
                }
            });
            let (view, watched) = (Rc::downgrade(self), Rc::downgrade(&entry));
            entry.watch.connect_toggled(move |watch| {
                if let (Some(view), Some(entry)) = (view.upgrade(), watched.upgrade())
                    && watch.is_active()
                {
                    glib::spawn_future_local(async move { view.watch(&entry).await });
                }
            });
            entries.push(entry);
        }
    }

    async fn set(self: &Rc<Self>, line: u32, high: bool) {
        let Some(page) = self.page.upgrade() else {
            return;
        };
        let done = async {
            if !page.ensure_voltage().await? {
                return Ok(());
            }
            // From here the line may be an output, even if there is an error.
            if !self.ours.borrow().contains(&line) {
                self.ours.borrow_mut().push(line);
            }
            let bus = page.lease().bus().to_owned();
            let daemon = page.lease().daemon();
            daemon
                .call(|client| async move { client.gpio_set(&bus, line, high).await })
                .await
        };
        page.report(done.await);
        self.refresh().await;
    }

    /// Reads a line until the user stops it or something fails.
    async fn watch(&self, entry: &Entry) {
        self.log.set_visible(true);
        self.log.inbox().note(fill(
            &gettext("Reading line {line} every 50 ms. Shorter changes are lost."),
            &[("line", &entry.number.to_string())],
        ));
        let mut last = None;
        while entry.watch.is_active() {
            let Some(page) = self.page.upgrade() else {
                return;
            };
            let (bus, line) = (page.lease().bus().to_owned(), entry.number);
            let daemon = page.lease().daemon();
            let level = daemon.call(|client| async move { client.gpio_get(&bus, line).await });
            match level.await {
                Ok(level) => {
                    if last.replace(level) != Some(level) {
                        let number = u8::try_from(line).unwrap_or(u8::MAX);
                        self.log.inbox().push(Line {
                            time_ns: now_ns(),
                            content: Content::Data(vec![number, level.into()]),
                        });
                        let output = page.outputs().contains(&line);
                        entry.show(&if output {
                            Known::Output(level)
                        } else {
                            Known::Input(level)
                        });
                    }
                }
                Err(error) => {
                    self.log.inbox().note(text::error(error.code).0);
                    entry.watch.set_active(false);
                    page.report::<()>(Err(error));
                }
            }
            drop(page);
            glib::timeout_future(WATCH).await;
        }
    }
}

/// The lines, and whether the bridge announces their edges.
async fn read_lines(page: &BusPage) -> Result<(Vec<(GpioLine, Known)>, bool), ApiError> {
    let lease = page.lease();
    lease.take().await?;
    let bus = lease.bus().to_owned();
    let read = |client: interpres_client::Client| async move {
        let mut known = Vec::new();
        for line in client.gpio_lines(&bus).await? {
            let output = line.direction == GpioDirection::Output;
            let state = match client.gpio_get(&bus, line.line).await {
                Ok(level) if output => Known::Output(level),
                Ok(level) => Known::Input(level),
                Err(_) if !line.used_by.is_empty() => Known::UsedBy(line.used_by.clone()),
                Err(error) => Known::Failed(error.message),
            };
            known.push((line, state));
        }
        let has_edges = client.gpio_check_edges(&bus).await.is_ok();
        Ok((known, has_edges))
    };
    lease.daemon().call(read).await
}

impl Entry {
    fn new(number: u32) -> Self {
        let row = adw::ExpanderRow::builder().use_markup(false).build();
        let button = || gtk::Button::builder().valign(gtk::Align::Center).build();
        let (low, high) = (button(), button());
        low.set_label(&gettext("Low"));
        high.set_label(&gettext("High"));
        let options = adw::ActionRow::builder().use_markup(false).build();
        options.add_prefix(&gtk::Image::from_icon_name("document-edit-symbolic"));
        options.add_suffix(&low);
        options.add_suffix(&high);
        row.add_row(&options);
        let watch = gtk::ToggleButton::builder()
            .label(gettext("Watch"))
            .valign(gtk::Align::Center)
            .build();
        let changes = adw::ActionRow::builder().title(gettext("Changes")).build();
        changes.add_prefix(&gtk::Image::from_icon_name("folder-download-symbolic"));
        changes.add_suffix(&watch);
        row.add_row(&changes);
        let chosen = adw::SwitchRow::builder()
            .title(gettext("Watch its edges"))
            .visible(false)
            .build();
        row.add_row(&chosen);
        Self {
            number,
            row,
            low,
            high,
            watch,
            changes,
            chosen,
            options,
        }
    }

    fn show(&self, known: &Known) {
        self.row.set_subtitle(&known.describe());
        let output = matches!(known, Known::Output(_));
        let title = if output {
            gettext("Change the level")
        } else {
            gettext("Use as an output")
        };
        self.options.set_title(&title);
        let usable = matches!(known, Known::Output(_) | Known::Input(_));
        self.options.set_sensitive(usable);
        self.watch.set_sensitive(usable);
        self.chosen.set_sensitive(matches!(known, Known::Input(_)));
        if output {
            self.row.add_css_class("active-output");
        } else {
            self.row.remove_css_class("active-output");
        }
    }
}
