// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What was recorded: finding a session, reading it and giving it to somebody.

use std::{
    cell::{Cell, RefCell},
    fmt::Write as _,
    fs::{OpenOptions, remove_file},
    os::unix::fs::OpenOptionsExt as _,
    path::{Path, PathBuf},
    rc::Rc,
};

use adw::prelude::*;
use gtk::{gdk, gio, glib};
use interpres_client::{
    ApiError, ErrorCode, RecordFilter, SessionFilter, SessionState, SessionSummary,
};
use interpres_common::{
    package,
    session::{Line, METADATA, Metadata, Outcome, Record, Request, Status, parse_metadata},
};

use crate::{
    daemon::Daemon,
    error_view::ErrorView,
    log::printable,
    report,
    text::{fill, gettext, level, ngettext},
    widgets::{
        action_button, announce_changes, column, line_direction, name_field, note, scrolled,
        switcher, text_box, when_pressed,
    },
};

/// Rows that are added at a time.
pub const PART: usize = 50;

/// The list, which stays under the session that is open.
struct List {
    daemon: Daemon,
    navigation: adw::NavigationView,
    error: ErrorView,
    current: adw::PreferencesGroup,
    recording: adw::ActionRow,
    start: gtk::Button,
    close: gtk::Button,
    text: gtk::SearchEntry,
    bridge: adw::EntryRow,
    bus: adw::EntryRow,
    from: adw::EntryRow,
    to: adw::EntryRow,
    count: gtk::Label,
    rows: gtk::ListBox,
    more: gtk::Button,
    found: RefCell<Vec<SessionSummary>>,
    /// Only the answer to the last search is shown.
    search: Cell<u64>,
}

/// The page with every session.
#[must_use]
pub fn page(daemon: &Daemon) -> adw::NavigationPage {
    let field = |title: String| adw::EntryRow::builder().title(title).build();
    let list = Rc::new(List {
        daemon: daemon.clone(),
        navigation: adw::NavigationView::new(),
        error: glib::Object::new(),
        current: adw::PreferencesGroup::new(),
        recording: adw::ActionRow::builder().use_markup(false).build(),
        start: action_button("list-add-symbolic", &gettext("Start a session…")),
        close: gtk::Button::builder()
            .label(gettext("Close it"))
            .valign(gtk::Align::Center)
            .build(),
        text: gtk::SearchEntry::builder()
            .placeholder_text(gettext("Name, note or number"))
            .build(),
        bridge: field(gettext("Bridge, such as cp2112")),
        bus: field(gettext("Bus, such as i2c")),
        from: field(gettext("First day, such as 2026-12-23")),
        to: field(gettext("Last day")),
        count: note(""),
        rows: gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .css_classes(["boxed-list"])
            .build(),
        more: gtk::Button::with_label(&gettext("Show more")),
        found: RefCell::default(),
        search: Cell::default(),
    });
    list.navigation.add(&list.build());
    list.connect();
    let page = adw::NavigationPage::builder()
        .title(gettext("Sessions"))
        .tag("sessions")
        .child(&list.navigation)
        .build();
    let weak = Rc::downgrade(&list);
    // The list lives as long as its page.
    page.connect_destroy(move |_| {
        let _ = &list;
    });
    daemon.follow(&page, move |_, state| {
        if let Some(list) = weak.upgrade() {
            let ready = state.equipment().is_some();
            list.start.set_sensitive(ready);
            list.close.set_sensitive(ready);
            if ready {
                list.search();
            }
        }
    });
    page
}

/// A page of this navigation with its own bar.
pub fn in_page(title: &str, content: &impl IsA<gtk::Widget>) -> adw::NavigationPage {
    let view = adw::ToolbarView::builder()
        .content(&scrolled(content))
        .build();
    view.add_top_bar(&adw::HeaderBar::new());
    adw::NavigationPage::builder()
        .title(title)
        .child(&view)
        .build()
}

impl List {
    fn build(&self) -> adw::NavigationPage {
        let content = column();
        self.error.set_visible(false);
        content.append(&self.error);
        self.recording
            .add_prefix(&gtk::Image::from_icon_name("media-record-symbolic"));
        self.recording.add_suffix(&self.close);
        self.current.add(&self.recording);
        content.append(&self.current);
        content.append(&self.start);
        name_field(&self.text, &gettext("Name, note or number"));
        content.append(&self.text);
        let filters = adw::PreferencesGroup::new();
        let more = adw::ExpanderRow::builder()
            .title(gettext("More filters"))
            .build();
        for row in [&self.bridge, &self.bus, &self.from, &self.to] {
            more.add_row(row);
        }
        filters.add(&more);
        content.append(&filters);
        content.append(&self.count);
        content.append(&self.rows);
        content.append(&self.more);
        in_page(&gettext("Sessions"), &content)
    }

    fn connect(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        let search = move || {
            if let Some(list) = weak.upgrade() {
                list.search();
            }
        };
        let own = search.clone();
        self.text.connect_search_changed(move |_| own());
        for row in [&self.bridge, &self.bus, &self.from, &self.to] {
            let own = search.clone();
            row.connect_changed(move |_| own());
        }
        // Its name or its state may have changed.
        self.navigation.connect_popped(move |_, _| search());
        when_pressed(&self.start, self, async |list| list.start().await);
        when_pressed(&self.close, self, async |list| {
            let closed = list.daemon.call(|c| async move { c.close_session().await });
            list.error.report(closed.await);
            list.search();
        });
        let weak = Rc::downgrade(self);
        self.more.connect_clicked(move |_| {
            if let Some(list) = weak.upgrade() {
                list.show_part();
            }
        });
    }

    async fn start(self: &Rc<Self>) {
        let title = gettext("Start a session");
        let text = gettext("A name, such as the client and the machine, makes it easy to find.");
        let Some(name) = ask_text(&self.rows, &title, &text, &gettext("Start")).await else {
            return;
        };
        let open =
            |client: interpres_client::Client| async move { client.open_session(&name).await };
        self.error.report(self.daemon.call(open).await);
        self.search();
    }

    fn search(self: &Rc<Self>) {
        let filter = SessionFilter {
            text: self.text.text().into(),
            bridge: self.bridge.text().into(),
            bus: self.bus.text().into(),
            from: self.from.text().into(),
            to: self.to.text().into(),
        };
        // A day that is being written is not an error.
        for (row, day) in [(&self.from, &filter.from), (&self.to, &filter.to)] {
            if is_day(day) {
                row.remove_css_class("error");
            } else {
                row.add_css_class("error");
            }
        }
        if !is_day(&filter.from) || !is_day(&filter.to) {
            self.count
                .set_label(&gettext("Write the days as 2026-12-23."));
            self.count.set_visible(true);
            return;
        }
        let number = self.search.get() + 1;
        self.search.set(number);
        let filtered = filter != SessionFilter::default();
        let list = Rc::clone(self);
        glib::spawn_future_local(async move {
            let find = |client: interpres_client::Client| async move {
                client.find_sessions(&filter).await
            };
            let found = list.daemon.call(find).await;
            if list.search.get() == number
                && let Some(found) = list.error.report(found)
            {
                list.show(found, filtered);
            }
        });
    }

    fn show(self: &Rc<Self>, found: Vec<SessionSummary>, filtered: bool) {
        if !filtered {
            let open = found.iter().find(|s| s.info.state == SessionState::Open);
            self.current.set_visible(open.is_some());
            // One with a name must be closed before starting another.
            let named = open.is_some_and(|session| !session.info.name.is_empty());
            self.start.set_visible(!named);
            if let Some(session) = open {
                self.recording.set_title(&fill(
                    &gettext("Recording: {name}"),
                    &[("name", &name(session))],
                ));
            }
        }
        let count = match found.len() {
            0 if filtered => gettext("No session matches."),
            0 => gettext("Nothing was recorded yet. The first operation starts a session."),
            n => ngettext("{n} session", "{n} sessions", n),
        };
        self.count.set_label(&count);
        self.count.set_visible(true);
        self.rows.remove_all();
        self.rows.set_visible(!found.is_empty());
        self.found.replace(found);
        self.show_part();
    }

    fn show_part(self: &Rc<Self>) {
        let found = self.found.borrow();
        let shown = self.rows.observe_children().n_items() as usize;
        for session in found.iter().skip(shown).take(PART) {
            let row = adw::ActionRow::builder()
                .use_markup(false)
                .title(name(session))
                .subtitle(subtitle(session))
                .activatable(true)
                .build();
            if let Some(icon) = warning_icon(session) {
                row.add_suffix(&gtk::Image::from_icon_name(icon));
            }
            row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
            let (list, session) = (Rc::downgrade(self), session.clone());
            row.connect_activated(move |_| {
                if let Some(list) = list.upgrade() {
                    list.navigation.push(&detail(&list.daemon, &session));
                }
            });
            self.rows.append(&row);
        }
        self.more.set_visible(found.len() > shown + PART);
    }
}

/// Asks for a line of text.
pub async fn ask_text(
    parent: &impl IsA<gtk::Widget>,
    title: &str,
    text: &str,
    accept: &str,
) -> Option<String> {
    let entry = gtk::Entry::builder().activates_default(true).build();
    entry.update_property(&[gtk::accessible::Property::Label(title)]);
    let dialog = adw::AlertDialog::builder()
        .heading(title)
        .body(text)
        .extra_child(&entry)
        .close_response("cancel")
        .default_response("accept")
        .build();
    dialog.add_responses(&[("cancel", &gettext("Cancel")), ("accept", accept)]);
    dialog.set_response_enabled("accept", false);
    entry.connect_changed(glib::clone!(
        #[weak]
        dialog,
        move |entry| {
            dialog.set_response_enabled("accept", !entry.text().trim().is_empty());
        }
    ));
    crate::widgets::wrap_answers(&dialog);
    let answer = dialog.choose_future(Some(parent)).await;
    (answer == "accept").then(|| entry.text().trim().to_owned())
}

/// Whether it is empty or looks like `2026-12-23`. The daemon checks the rest.
fn is_day(text: &str) -> bool {
    let text = text.trim();
    text.is_empty() || glib::DateTime::from_iso8601(&format!("{text}T00:00:00Z"), None).is_ok()
}

/// How the user calls it.
fn name(session: &SessionSummary) -> String {
    let given = [&session.notes.name, &session.info.name];
    match given.iter().find(|name| !name.trim().is_empty()) {
        Some(name) => printable(name),
        None if session.info.state == SessionState::Unreadable => session.info.id.clone(),
        None => gettext("Automatic session"),
    }
}

fn state(state: SessionState) -> String {
    match state {
        SessionState::Open => gettext("Recording"),
        SessionState::Closed => gettext("Complete"),
        SessionState::Interrupted => gettext("Interrupted"),
        SessionState::Unreadable => gettext("Cannot be read"),
    }
}

fn warning_icon(session: &SessionSummary) -> Option<&'static str> {
    let wrong = session.info.losses > 0
        || !session.problem.is_empty()
        || matches!(
            session.info.state,
            SessionState::Interrupted | SessionState::Unreadable
        );
    wrong.then_some("dialog-warning-symbolic")
}

fn subtitle(session: &SessionSummary) -> String {
    let info = &session.info;
    let mut parts = vec![date(&info.started)];
    if info.state != SessionState::Closed {
        parts.push(state(info.state));
    }
    if !matches!(info.state, SessionState::Open | SessionState::Unreadable) {
        parts.push(duration(session.duration_s));
    }
    if info.losses > 0 {
        let count = usize::try_from(info.losses).unwrap_or(usize::MAX);
        parts.push(ngettext("{n} loss", "{n} losses", count));
    }
    if !session.bridges.is_empty() {
        parts.push(session.bridges.join(", "));
    }
    parts.retain(|part| !part.is_empty());
    printable(&parts.join(" · "))
}

/// In the zone where it was recorded.
fn date(time: &str) -> String {
    let time = glib::DateTime::from_iso8601(time, None).ok();
    let text = time.and_then(|time| time.format("%x %H:%M").ok());
    text.map(Into::into).unwrap_or_default()
}

fn duration(seconds: u64) -> String {
    match (seconds / 3600, seconds / 60 % 60, seconds % 60) {
        (0, 0, s) => format!("{s} s"),
        (0, m, s) => format!("{m} min {s} s"),
        (h, m, _) => format!("{h} h {m} min"),
    }
}

/// Why something is missing, in words.
fn loss_reason(reason: &str) -> String {
    match reason {
        "bridge_disconnected" => gettext("the bridge was disconnected"),
        "daemon_stopped" => gettext("Interpres stopped suddenly"),
        "output_state_unknown" => gettext("it is unknown how some outputs were left"),
        "overrun" => gettext("the computer did not read a port in time"),
        "adapter_overrun" => gettext("the adapter received more than it could deliver"),
        "disk_too_slow" => gettext("the disk was too slow"),
        "kernel_queue_full" => gettext("they arrived faster than the program read them"),
        "bridge_queue_full" => gettext("the bridge had no room for some edges"),
        other => printable(other),
    }
}

/// A session that is open in the window.
struct Detail {
    daemon: Daemon,
    id: String,
    error: ErrorView,
    session: RefCell<SessionSummary>,
    page: glib::WeakRef<adw::NavigationPage>,
    warnings: gtk::Box,
    facts: adw::PreferencesGroup,
    fact_rows: RefCell<Vec<adw::ActionRow>>,
    /// With what it was recorded, which few people need.
    equipment: adw::ExpanderRow,
    equipment_rows: RefCell<Vec<adw::ActionRow>>,
    /// What only a session that can be read has.
    own: gtk::Box,
    name: adw::EntryRow,
    notes: gtk::TextView,
    edited: gtk::Label,
    save: gtk::Button,
    close: gtk::Button,
    export: gtk::Button,
    report: gtk::Button,
    exported: adw::PreferencesGroup,
    hash: adw::ActionRow,
    /// The exported file, only once it was verified.
    file: RefCell<Option<gio::File>>,
    /// What happened when sharing it.
    shared: gtk::Label,
    records: gtk::ListBox,
    nothing: gtk::Label,
    more: gtk::Button,
    filter: Cell<RecordFilter>,
    last: Cell<u64>,
    reading: Cell<u64>,
}

fn detail(daemon: &Daemon, session: &SessionSummary) -> adw::NavigationPage {
    let view = Rc::new(Detail {
        daemon: daemon.clone(),
        id: session.info.id.clone(),
        error: glib::Object::new(),
        session: RefCell::new(session.clone()),
        page: glib::WeakRef::new(),
        warnings: gtk::Box::new(gtk::Orientation::Vertical, 6),
        facts: adw::PreferencesGroup::new(),
        fact_rows: RefCell::default(),
        equipment: adw::ExpanderRow::builder()
            .title(gettext("Equipment and settings"))
            .use_markup(false)
            .build(),
        equipment_rows: RefCell::default(),
        own: gtk::Box::new(gtk::Orientation::Vertical, 12),
        name: adw::EntryRow::builder().title(gettext("Name")).build(),
        notes: text_box(&gettext("Notes")),
        edited: note(""),
        save: gtk::Button::with_label(&gettext("Save notes")),
        close: action_button(
            "media-playback-stop-symbolic",
            &gettext("Close the session"),
        ),
        export: action_button("document-save-symbolic", &gettext("Export…")),
        report: action_button(
            "x-office-document-symbolic",
            &gettext("Report for a client…"),
        ),
        exported: adw::PreferencesGroup::new(),
        file: RefCell::default(),
        shared: note(""),
        hash: adw::ActionRow::builder()
            .title("SHA-256")
            .use_markup(false)
            .subtitle_selectable(true)
            .css_classes(["property"])
            .build(),
        records: gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .css_classes(["boxed-list"])
            .build(),
        nothing: note(""),
        more: gtk::Button::with_label(&gettext("Show more")),
        filter: Cell::default(),
        last: Cell::default(),
        reading: Cell::default(),
    });
    let page = in_page(&name(session), &view.build());
    view.page.set(Some(&page));
    view.connect();
    view.show_session();
    view.start_equipment();
    let owner = Rc::clone(&view);
    page.connect_destroy(move |_| {
        let _ = &owner;
    });
    page
}

/// The title of a part of a page.
pub fn heading(text: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .xalign(0.0)
        .wrap(true)
        .margin_top(6)
        .css_classes(["heading"])
        .build()
}

impl Detail {
    fn build(self: &Rc<Self>) -> gtk::Box {
        let content = column();
        self.error.set_visible(false);
        content.append(&self.error);
        content.append(&self.warnings);
        content.append(&self.facts);
        let equipment = adw::PreferencesGroup::new();
        equipment.add(&self.equipment);
        content.append(&equipment);

        let own = &self.own;
        own.append(&heading(&gettext("Give it to somebody")));
        own.append(&self.close);
        own.append(&self.report);
        own.append(&self.export);
        own.append(&note(&gettext(
            "It can contain firmware, passwords, serial numbers, Bluetooth traffic and other data \
             of the client. Nothing is removed, so check it before you share it.",
        )));
        let copy = gtk::Button::builder()
            .icon_name("edit-copy-symbolic")
            .tooltip_text(gettext("Copy the number"))
            .valign(gtk::Align::Center)
            .css_classes(["flat"])
            .build();
        copy.connect_clicked(glib::clone!(
            #[weak(rename_to = hash)]
            self.hash,
            move |copy| copy
                .clipboard()
                .set_text(&hash.subtitle().unwrap_or_default())
        ));
        self.hash.add_suffix(&copy);
        self.exported.add(&self.hash);
        let share = gtk::Box::builder()
            .orientation(line_direction())
            .spacing(6)
            .homogeneous(true)
            .margin_top(12)
            .build();
        let copy_file = action_button("edit-copy-symbolic", &gettext("Copy the file"));
        let folder = action_button("folder-open-symbolic", &gettext("Open its folder"));
        share.append(&copy_file);
        share.append(&folder);
        self.exported.add(&share);
        when_pressed(&copy_file, self, async |view: Rc<Self>| {
            let Some(file) = view.file.borrow().clone() else {
                return;
            };
            let files = gdk::FileList::from_array(&[file]);
            view.hash.clipboard().set(&files);
            let text = gettext("Copied. Paste it in a folder, an e-mail or a chat.");
            view.shared.set_label(&text);
            view.shared.set_visible(true);
        });
        when_pressed(&folder, self, async |view: Rc<Self>| {
            let Some(file) = view.file.borrow().clone() else {
                return;
            };
            let window = view.hash.root().and_downcast::<gtk::Window>();
            let launcher = gtk::FileLauncher::new(Some(&file));
            let opened = launcher
                .open_containing_folder_future(window.as_ref())
                .await;
            if let Err(error) = opened {
                let text = gettext("The folder cannot be opened: {reason}");
                let text = fill(&text, &[("reason", &error.to_string())]);
                view.shared.set_label(&text);
                view.shared.set_visible(true);
            }
        });
        announce_changes(&self.shared);
        self.exported.add(&self.shared);
        self.exported.set_visible(false);
        own.append(&self.exported);

        own.append(&heading(&gettext("Your notes")));
        own.append(&note(&gettext(
            "They are kept apart from what was recorded, which never changes.",
        )));
        let names = adw::PreferencesGroup::new();
        names.add(&self.name);
        own.append(&names);
        own.append(&self.notes);
        own.append(&self.edited);
        own.append(&self.save);
        content.append(own);

        content.append(&heading(&gettext("Records")));
        let choice = gtk::Stack::new();
        for name in ["all", "writes", "problems"] {
            choice.add_named(&gtk::Box::builder().build(), Some(name));
        }
        choice.set_visible(false);
        content.append(&switcher(
            &choice,
            &[
                ("all", gettext("All")),
                ("writes", gettext("Writes")),
                ("problems", gettext("Problems")),
            ],
        ));
        // It keeps the stack, which only says what was chosen.
        content.append(&choice);
        content.append(&self.nothing);
        content.append(&self.records);
        content.append(&self.more);
        content
    }

    fn connect(self: &Rc<Self>) {
        when_pressed(&self.save, self, async |view| view.save().await);
        when_pressed(&self.close, self, async |view| {
            let close =
                |client: interpres_client::Client| async move { client.close_session().await };
            view.error.report(view.daemon.call(close).await);
            view.refresh().await;
        });
        when_pressed(&self.export, self, async |view| view.export().await);
        when_pressed(&self.report, self, async |view| {
            let page = report::page(&view.daemon, &view.id);
            let navigation = view.records.ancestor(adw::NavigationView::static_type());
            if let Some(navigation) = navigation.and_downcast::<adw::NavigationView>() {
                navigation.push(&page);
            }
        });
        when_pressed(&self.more, self, async |view| view.read().await);
        let choice = self.nothing.prev_sibling().and_downcast::<gtk::Stack>();
        let weak = Rc::downgrade(self);
        let choose = move |choice: &gtk::Stack| {
            let Some(view) = weak.upgrade() else { return };
            view.filter
                .set(match choice.visible_child_name().as_deref() {
                    Some("writes") => RecordFilter::Writes,
                    Some("problems") => RecordFilter::Problems,
                    _ => RecordFilter::All,
                });
            view.start_reading();
        };
        if let Some(choice) = choice {
            choose(&choice);
            choice.connect_visible_child_notify(choose);
        }
    }

    fn show_session(&self) {
        let session = self.session.borrow();
        let info = &session.info;
        if let Some(page) = self.page.upgrade() {
            page.set_title(&name(&session));
        }
        while let Some(old) = self.warnings.first_child() {
            self.warnings.remove(&old);
        }
        for text in warnings(&session) {
            let line = gtk::Box::new(gtk::Orientation::Horizontal, 9);
            let icon = gtk::Image::from_icon_name("dialog-warning-symbolic");
            icon.set_valign(gtk::Align::Start);
            line.append(&icon);
            let label = note(&text);
            label.remove_css_class("caption");
            line.append(&label);
            self.warnings.append(&line);
        }
        self.warnings
            .set_visible(self.warnings.first_child().is_some());
        for row in self.fact_rows.take() {
            self.facts.remove(&row);
        }
        for (title, value) in facts(&session) {
            let row = property(&title, &value);
            self.facts.add(&row);
            self.fact_rows.borrow_mut().push(row);
        }
        self.name.set_text(if session.notes.name.is_empty() {
            &info.name
        } else {
            &session.notes.name
        });
        self.notes.buffer().set_text(&session.notes.text);
        self.show_edited(&session.notes.edited);
        self.own.set_visible(info.state != SessionState::Unreadable);
        self.close.set_visible(info.state == SessionState::Open);
        self.export.set_visible(info.state != SessionState::Open);
        self.report.set_visible(info.state != SessionState::Open);
    }

    fn start_equipment(self: &Rc<Self>) {
        self.equipment.set_visible(false);
        let view = Rc::clone(self);
        glib::spawn_future_local(async move { view.show_equipment().await });
    }

    /// Says with what it was recorded. Without an answer the part is not shown,
    /// since the rest of the page already explains a damaged session.
    async fn show_equipment(&self) {
        let id = self.id.clone();
        let read =
            |client: interpres_client::Client| async move { client.session_metadata(&id).await };
        let text = self.daemon.call(read).await.ok();
        let metadata = text.and_then(|text| parse_metadata(&text, METADATA).ok());
        for row in self.equipment_rows.take() {
            self.equipment.remove(&row);
        }
        self.equipment.set_visible(metadata.is_some());
        for (title, value) in metadata.iter().flat_map(equipment) {
            let row = property(&title, &value);
            self.equipment.add_row(&row);
            self.equipment_rows.borrow_mut().push(row);
        }
    }

    fn show_edited(&self, time: &str) {
        let text = fill(&gettext("Changed on {date}"), &[("date", &date(time))]);
        self.edited.set_label(&text);
        self.edited.set_visible(!time.is_empty());
    }

    async fn refresh(self: &Rc<Self>) {
        let filter = SessionFilter {
            text: self.id.clone(),
            ..SessionFilter::default()
        };
        let find =
            |client: interpres_client::Client| async move { client.find_sessions(&filter).await };
        // The last error stays visible.
        if let Ok(found) = self.daemon.call(find).await
            && let Some(session) = found.into_iter().find(|s| s.info.id == self.id)
        {
            self.session.replace(session);
            self.show_session();
            self.start_equipment();
            self.start_reading();
        }
    }

    async fn save(&self) {
        let buffer = self.notes.buffer();
        let (start, end) = buffer.bounds();
        let text = buffer.text(&start, &end, false).to_string();
        let mut new = self.name.text().trim().to_owned();
        if new == self.session.borrow().info.name {
            // The original name does not need another copy.
            new.clear();
        }
        let id = self.id.clone();
        let save = |client: interpres_client::Client| async move {
            client.annotate_session(&id, &new, &text).await
        };
        if let Some(notes) = self.error.report(self.daemon.call(save).await) {
            self.show_edited(&notes.edited);
            self.session.borrow_mut().notes = notes;
            // The package has the notes, so the previous number is of another file.
            self.exported.set_visible(false);
            if let Some(page) = self.page.upgrade() {
                page.set_title(&name(&self.session.borrow()));
            }
        }
    }

    async fn export(&self) {
        let dialog = gtk::FileDialog::builder()
            .title(gettext("Export the session"))
            .initial_name(format!("interpres-{}.tar.zst", self.id))
            .build();
        let window = self.records.root().and_downcast::<gtk::Window>();
        let file = match dialog.save_future(window.as_ref()).await {
            Ok(file) => file,
            // Closing the dialog is not an error.
            Err(error) if error.matches(gtk::DialogError::Dismissed) => return,
            Err(error) => {
                self.error
                    .report(Err::<(), _>(file_error(&error.to_string())));
                return;
            }
        };
        self.exported.set_visible(false);
        self.file.take();
        let result = match file.path() {
            Some(path) => export_to(&self.daemon, &self.id, path).await,
            None => Err(file_error("this place has no path")),
        };
        if let Some(checked) = self.error.report(result) {
            let count = checked.files.len();
            self.exported.set_title(&gettext("Exported and verified"));
            let text = ngettext(
                "{n} file is as it was recorded.",
                "{n} files are as they were recorded.",
                count,
            );
            let advice = gettext(
                "Send this number by another way, so that whoever receives the file can check \
                 that it did not change.",
            );
            self.exported
                .set_description(Some(&format!("{text} {advice}")));
            self.hash.set_subtitle(&checked.hash);
            self.file.replace(Some(file));
            self.shared.set_visible(false);
            self.exported.set_visible(true);
        }
    }

    fn start_reading(self: &Rc<Self>) {
        self.records.remove_all();
        self.records.set_visible(false);
        self.nothing.set_visible(false);
        self.more.set_visible(false);
        self.last.set(0);
        let view = Rc::clone(self);
        glib::spawn_future_local(async move { view.read().await });
    }

    /// Adds the next records.
    async fn read(&self) {
        let number = self.reading.get() + 1;
        self.reading.set(number);
        let (id, last, filter) = (self.id.clone(), self.last.get(), self.filter.get());
        let read = |client: interpres_client::Client| async move {
            let count = u32::try_from(PART).unwrap_or(u32::MAX);
            client.session_records(&id, last, count, filter).await
        };
        let result = self.daemon.call(read).await;
        if self.reading.get() != number {
            return;
        }
        // The warnings already say that it is damaged.
        let lines = if self.session.borrow().problem.is_empty() {
            self.error.report(result).unwrap_or_default()
        } else {
            result.unwrap_or_default()
        };
        for line in &lines {
            self.records.append(&record_row(line));
        }
        if let Some(line) = lines.last() {
            self.last.set(line.seq);
        }
        let empty = self.records.first_child().is_none();
        self.records.set_visible(!empty);
        self.nothing.set_label(&gettext("There is nothing here."));
        self.nothing.set_visible(empty);
        self.more.set_visible(lines.len() == PART);
    }
}

/// Exports a session and checks the file that was written.
///
/// # Errors
///
/// Fails if it cannot be written, or if the file is not what was exported.
pub async fn export_to(
    daemon: &Daemon,
    id: &str,
    path: PathBuf,
) -> Result<package::Checked, ApiError> {
    let write = |path: &Path| {
        // The dialog already asked before replacing one.
        OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(path)
    };
    let file = write(&path).map_err(|error| file_error(&error.to_string()))?;
    let id = id.to_owned();
    let export = |client: interpres_client::Client| async move {
        client.export_session(&id, file.into()).await
    };
    let exported = match daemon.call(export).await {
        Ok(exported) => exported,
        Err(error) => {
            // It is not complete.
            let _ = remove_file(&path);
            return Err(error);
        }
    };
    let checked = gio::spawn_blocking(move || package::verify(&path)).await;
    let checked = checked
        .map_err(|_| file_error("the check ended by an internal error"))?
        .map_err(|error| file_error(&error.to_string()))?;
    if checked.hash != exported.hash || !checked.problems.is_empty() {
        return Err(file_error("the file is not what was exported"));
    }
    Ok(checked)
}

fn file_error(text: &str) -> ApiError {
    ApiError::new(
        ErrorCode::Internal,
        format!("The session was not exported: {text}"),
        "Choose another place and check its free space.",
    )
}

/// What somebody who reads the session must know first.
fn warnings(session: &SessionSummary) -> Vec<String> {
    let mut texts = Vec::new();
    if !session.problem.is_empty() {
        texts.push(fill(
            &gettext(
                "It is damaged or comes from a later version, and was left as it is: {reason}",
            ),
            &[("reason", &printable(&session.problem))],
        ));
    }
    if session.info.state == SessionState::Interrupted {
        texts.push(gettext(
            "It was interrupted. Every complete record was kept, and the last write can be \
             unknown.",
        ));
    }
    if session.info.losses > 0 {
        let reasons: Vec<_> = session
            .loss_reasons
            .iter()
            .map(|r| loss_reason(r))
            .collect();
        texts.push(fill(
            &gettext("Data is missing: {reasons}."),
            &[("reasons", &reasons.join("; "))],
        ));
    }
    texts
}

pub fn property(title: &str, value: &str) -> adw::ActionRow {
    adw::ActionRow::builder()
        .use_markup(false)
        .title(title)
        .subtitle(value)
        .subtitle_selectable(true)
        .css_classes(["property"])
        .build()
}

/// With what a session was recorded. What it does not say is never left out, since
/// it could be taken for something that was not there.
fn equipment(metadata: &Metadata) -> Vec<(String, String)> {
    let unknown = || gettext("Not recorded");
    let known = |text: Option<&String>| text.map_or_else(unknown, |text| printable(text));
    let computer = metadata.computer.as_ref();
    let mut rows = Vec::new();
    for bridge in &metadata.bridges {
        let mut parts: Vec<_> = bridge.model.iter().map(|model| printable(model)).collect();
        if let (Some(vendor), Some(product)) = (&bridge.vendor, &bridge.product) {
            parts.push(printable(&format!("USB {vendor}:{product}")));
        }
        parts.push(match bridge.serial.as_deref() {
            None => gettext("serial number not recorded"),
            Some("") => gettext("without a serial number"),
            Some(serial) => fill(
                &gettext("serial number {serial}"),
                &[("serial", &printable(serial))],
            ),
        });
        rows.push((printable(&bridge.id), parts.join(" · ")));
    }
    for bus in &metadata.buses {
        let mut parts = Vec::new();
        if let Some(millivolts) = bus.voltage_mv {
            let level = crate::text::level(millivolts);
            parts.push(fill(&gettext("{level} declared"), &[("level", &level)]));
        }
        for (name, value) in &bus.settings {
            parts.push(match (name.as_str(), value.as_u64(), value.as_str()) {
                ("clock_hz", Some(hertz), _) => format!("{} kHz", hertz as f64 / 1000.0),
                ("bitrate", Some(bits), _) => format!("{} kbit/s", bits as f64 / 1000.0),
                ("baud", Some(baud), _) => format!("{baud} baud"),
                ("format", _, Some(format)) => printable(format),
                (_, _, Some(text)) => printable(&format!("{name}: {text}")),
                _ => printable(&format!("{name}: {value}")),
            });
        }
        if parts.is_empty() {
            parts.push(gettext("Without settings"));
        }
        rows.push((printable(&bus.id), parts.join(" · ")));
    }
    if !metadata.describes_equipment() {
        rows.push((gettext("Bridges and settings"), unknown()));
    }
    let on: Vec<_> = metadata
        .flags
        .iter()
        .filter(|(_, state)| *state == "on")
        .map(|(name, _)| printable(name))
        .collect();
    let flags = match (metadata.flags.is_empty(), on.is_empty()) {
        (true, _) => unknown(),
        (false, true) => gettext("None"),
        (false, false) => on.join(", "),
    };
    rows.extend([
        (gettext("Opened by"), known(metadata.client.as_ref())),
        (
            gettext("Computer"),
            known(computer.and_then(|computer| computer.model.as_ref())),
        ),
        (
            gettext("Linux kernel"),
            known(computer.and_then(|computer| computer.kernel.as_ref())),
        ),
        (
            gettext("Architecture"),
            known(computer.and_then(|computer| computer.architecture.as_ref())),
        ),
        (
            gettext("Interpres version"),
            printable(&metadata.program_version),
        ),
        (gettext("API version"), known(metadata.api_version.as_ref())),
        (gettext("Active flags"), flags),
    ]);
    rows
}

fn facts(session: &SessionSummary) -> Vec<(String, String)> {
    let info = &session.info;
    let mut facts = vec![(gettext("State"), state(info.state))];
    if info.state != SessionState::Unreadable {
        facts.push((gettext("Started"), date(&info.started)));
        if info.state != SessionState::Open {
            facts.push((gettext("Duration"), duration(session.duration_s)));
        }
        let none = || gettext("None");
        let list = |all: &[String]| match all {
            [] => none(),
            all => printable(&all.join(", ")),
        };
        facts.push((gettext("Bridges"), list(&session.bridges)));
        facts.push((gettext("Buses"), list(&session.buses)));
        facts.push((
            gettext("Operations"),
            fill(
                &gettext("{all}, {failed} with a failure or unknown"),
                &[
                    ("all", &info.operations.to_string()),
                    ("failed", &session.errors.to_string()),
                ],
            ),
        ));
        facts.push((gettext("Writes"), session.writes.to_string()));
        facts.push((gettext("Losses"), info.losses.to_string()));
        if session.discarded_bytes > 0 {
            let text = gettext("{n} bytes of incomplete records");
            let count = session.discarded_bytes.to_string();
            facts.push((gettext("Discarded"), fill(&text, &[("n", &count)])));
        }
    }
    facts.push((gettext("Number"), info.id.clone()));
    facts
}

/// `f427` as `F4 27`, without an end that nobody would read.
fn bytes(hexadecimal: &str) -> String {
    const MOST: usize = 64;
    let pairs = hexadecimal.as_bytes().chunks(2).take(MOST);
    let pairs: Vec<_> = pairs
        .map(|pair| String::from_utf8_lossy(pair).to_uppercase())
        .collect();
    let mut text = pairs.join(" ");
    if hexadecimal.len() / 2 > MOST {
        let count = (hexadecimal.len() / 2).to_string();
        text += "… ";
        text += &fill(&gettext("({n} bytes)"), &[("n", &count)]);
    }
    text
}

/// A record of a session, only to read it.
pub fn record_row(line: &Line) -> adw::ActionRow {
    let (title, text) = describe(line);
    adw::ActionRow::builder()
        .use_markup(false)
        .title(title)
        .subtitle(text)
        .subtitle_selectable(true)
        .build()
}

/// Title and content of a record.
fn describe(line: &Line) -> (String, String) {
    let time = line.time.get(11..23).unwrap_or(&line.time);
    let title = |what: &str| printable(&format!("#{} · {time} · {what}", line.seq));
    let (title, text) = match &line.record {
        Record::Intent(request) => (
            title(&request.operation),
            format!("{}\n{}", gettext("About to write"), asked(request)),
        ),
        Record::Operation {
            request, outcome, ..
        } => (
            title(&request.operation),
            format!("{}\n{}", asked(request), result(outcome)),
        ),
        Record::Data {
            bus, from, read, ..
        } => (
            title(&gettext("received")),
            match from {
                Some(from) => format!("{bus} · {from}\n{}", bytes(read)),
                None => format!("{bus}\n{}", bytes(read)),
            },
        ),
        Record::ReceptionErrors { bus, .. } => (
            title(&gettext("reception errors")),
            format!("{bus}\n{}", gettext("Some bytes before this are wrong.")),
        ),
        Record::Overcurrent {
            port,
            events,
            bridges,
        } => (
            title(&format!("⚠ {}", gettext("USB power problem"))),
            fill(
                &gettext(
                    "Too much current in the USB port {port}, {n} times. May be affected: {bridges}",
                ),
                &[
                    ("port", port),
                    ("n", &events.to_string()),
                    ("bridges", &bridges.join(", ")),
                ],
            ),
        ),
        Record::Loss {
            source,
            reason,
            amount,
        } => {
            let mut text = loss_reason(reason);
            if let Some(source) = source {
                text = format!("{source}: {text}");
            }
            if let Some(amount) = amount {
                let _ = write!(text, " ({amount})");
            }
            (title(&format!("⚠ {}", gettext("missing data"))), text)
        }
    };
    (
        title,
        text.lines().map(printable).collect::<Vec<_>>().join("\n"),
    )
}

fn asked(request: &Request) -> String {
    let mut text = request.bus.clone();
    if let Some(address) = request.address {
        let _ = write!(text, " · 0x{address:02X}");
    }
    if !request.written.is_empty() {
        let _ = write!(text, " · {} {}", gettext("sent"), bytes(&request.written));
    }
    if let Some(millivolts) = request.voltage_mv {
        let _ = write!(text, " · {}", level(millivolts));
    }
    text
}

fn result(outcome: &Outcome) -> String {
    match outcome.result {
        Status::Ok if outcome.read.is_empty() => gettext("done"),
        Status::Ok => bytes(&outcome.read),
        Status::Unknown => format!("⚠ {}", gettext("unknown: it may have happened or not")),
        Status::Error => {
            let error = outcome.error.as_ref();
            let message = error
                .map(|error| error.message.as_str())
                .unwrap_or_default();
            format!("⚠ {}: {message}", gettext("failed"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_and_durations_are_understood() {
        for day in ["", " ", "2026-12-23"] {
            assert!(is_day(day), "{day}");
        }
        for day in ["2026-1", "2026-13-01", "23/12/2026", "x"] {
            assert!(!is_day(day), "{day}");
        }
        assert_eq!(duration(59), "59 s");
        assert_eq!(duration(125), "2 min 5 s");
        assert_eq!(duration(7380), "2 h 3 min");
    }

    #[test]
    fn long_data_says_how_long_it_is() {
        assert_eq!(bytes("f427"), "F4 27");
        let long = bytes(&"00".repeat(100));
        assert!(long.ends_with("00… (100 bytes)"), "{long}");
    }
}
