// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Live activity: always the same list, whatever the protocol.

mod feed;
mod model;

use std::{
    cell::{Cell, OnceCell, RefCell},
    rc::Rc,
    time::Duration,
};

use adw::{prelude::*, subclass::prelude::*};
use gtk::glib;

pub use feed::{Inbox, Marks, Reception, now_ns};
pub use model::{Content, Line, Lines, Row};

use crate::text::{gettext, ngettext};

/// Rows that a log keeps. The session has everything.
pub const LIMIT: usize = 50_000;

/// At most one update for each picture of a usual screen.
const FRAME: Duration = Duration::from_millis(16);

/// How a protocol writes its data.
pub type Format = Rc<dyn Fn(&[u8]) -> String>;

/// The part of the data that arrived, when the source adds something to it.
pub type Payload = fn(&[u8]) -> &[u8];

mod imp {
    use super::*;

    #[derive(Default, gtk::CompositeTemplate)]
    #[template(resource = "/eco/interpres/Glossa/log.ui")]
    pub struct LogView {
        #[template_child]
        pub pause: TemplateChild<gtk::ToggleButton>,
        #[template_child]
        pub find: TemplateChild<gtk::ToggleButton>,
        #[template_child]
        pub copy: TemplateChild<gtk::Button>,
        #[template_child]
        pub count: TemplateChild<gtk::Label>,
        #[template_child]
        pub search: TemplateChild<gtk::SearchEntry>,
        #[template_child]
        pub notice: TemplateChild<gtk::Label>,
        #[template_child]
        pub scrolled: TemplateChild<gtk::ScrolledWindow>,
        #[template_child]
        pub list: TemplateChild<gtk::ListView>,
        #[template_child]
        pub full: TemplateChild<gtk::Label>,
        pub lines: OnceCell<Lines>,
        pub inbox: OnceCell<Inbox>,
        pub format: RefCell<Option<Format>>,
        pub payload: Cell<Option<Payload>>,
        pub searching: Cell<bool>,
        pub without_times: Cell<bool>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for LogView {
        const NAME: &'static str = "GlossaLogView";
        type Type = super::LogView;
        type ParentType = gtk::Box;

        fn class_init(class: &mut Self::Class) {
            class.bind_template();
        }

        fn instance_init(object: &glib::subclass::InitializingObject<Self>) {
            object.init_template();
        }
    }

    impl ObjectImpl for LogView {
        fn constructed(&self) {
            self.parent_constructed();
            self.obj().start(LIMIT);
        }
    }
    impl WidgetImpl for LogView {}
    impl BoxImpl for LogView {}
}

glib::wrapper! {
    pub struct LogView(ObjectSubclass<imp::LogView>)
        @extends gtk::Box, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::Orientable;
}

impl Default for LogView {
    fn default() -> Self {
        glib::Object::new()
    }
}

/// The local time of a row, with microseconds.
#[must_use]
pub fn clock(time_ns: u64) -> String {
    let (seconds, rest) = (time_ns / 1_000_000_000, time_ns % 1_000_000_000);
    let time = i64::try_from(seconds)
        .ok()
        .and_then(|seconds| glib::DateTime::from_unix_local(seconds).ok())
        .and_then(|time| time.format("%H:%M:%S").ok());
    format!("{}.{:06}", time.unwrap_or_default(), rest / 1000)
}

/// Says the newest loss or event of some rows to a screen reader. The data itself
/// is never announced.
pub fn announce_note<'a>(
    widget: &impl IsA<gtk::Widget>,
    lines: impl IntoIterator<Item = &'a Line, IntoIter: DoubleEndedIterator>,
) {
    let mut notes = lines.into_iter().filter_map(|line| match &line.content {
        Content::Note(note) => Some(note),
        _ => None,
    });
    if let Some(note) = notes.next_back() {
        crate::widgets::announce_event(widget, note);
    }
}

/// Bytes as pairs of hexadecimal digits.
#[must_use]
pub fn hex(data: &[u8]) -> String {
    let pairs: Vec<_> = data.iter().map(|byte| format!("{byte:02X}")).collect();
    pairs.join(" ")
}

/// Makes control characters visible, so that a device cannot use them to do
/// anything, or to stop Glossa.
#[must_use]
pub fn printable(text: &str) -> String {
    let show = |character: char| match u32::from(character) {
        code @ 0..0x20 => char::from_u32(0x2400 + code).unwrap_or('\u{fffd}'),
        0x7f => '\u{2421}',
        // The other control characters, and those that reorder the text.
        0x80..0xa0 | 0x200e | 0x200f | 0x202a..=0x202e | 0x2066..=0x2069 => '\u{fffd}',
        _ => character,
    };
    text.chars().map(show).collect()
}

impl LogView {
    /// Where to leave the rows, from any thread.
    #[must_use]
    pub fn inbox(&self) -> Inbox {
        self.imp().inbox.get().expect("start sets it").clone()
    }

    #[must_use]
    pub fn lines(&self) -> &Lines {
        self.imp().lines.get().expect("start sets it")
    }

    /// Chooses how the data is written. Without it, in hexadecimal.
    pub fn set_format(&self, format: Format) {
        self.imp().format.replace(Some(format));
    }

    /// Chooses which bytes the chosen row shows. Without it, all of them.
    pub fn set_payload(&self, payload: Payload) {
        self.imp().payload.set(Some(payload));
    }

    /// Writes every row again, because the format changed.
    pub fn rewrite(&self) {
        self.imp().list.set_factory(Some(&self.factory()));
    }

    /// Chooses whether every row starts with its time, as it does at first.
    pub fn show_times(&self, show: bool) {
        let own = self.imp();
        if own.without_times.replace(!show) == show {
            self.rewrite();
        }
    }

    /// The text of a row.
    #[must_use]
    pub fn describe(&self, line: &Line) -> String {
        let text = match &line.content {
            Content::Note(note) => format!("⚠ {note}"),
            Content::Event { text, .. } => text.clone(),
            Content::Data(data) => match &*self.imp().format.borrow() {
                Some(format) => format(data),
                None => hex(data),
            },
        };
        if self.imp().without_times.get() {
            return printable(&text);
        }
        format!("{}  {}", clock(line.time_ns), printable(&text))
    }

    pub fn clear(&self) {
        let _ = self.inbox().take();
        self.lines().clear();
        self.update_count();
    }

    fn start(&self, limit: usize) {
        let own = self.imp();
        let (lines, inbox) = (Lines::new(limit), Inbox::new(limit));
        own.list.set_factory(Some(&self.factory()));
        self.show_lines(&lines);
        let _ = own.lines.set(lines);
        let _ = own.inbox.set(inbox.clone());

        let view = self.downgrade();
        own.pause.connect_toggled(glib::clone!(
            #[strong]
            view,
            move |pause| {
                let Some(view) = view.upgrade() else { return };
                if !pause.is_active() {
                    view.receive();
                    view.go_to_end();
                }
                view.update_count();
            }
        ));
        own.find.connect_toggled(glib::clone!(
            #[strong]
            view,
            move |find| {
                let Some(view) = view.upgrade() else { return };
                let search = &view.imp().search;
                search.set_visible(find.is_active());
                if find.is_active() {
                    search.grab_focus();
                } else {
                    search.set_text("");
                    view.search();
                }
            }
        ));
        own.search.connect_search_changed(glib::clone!(
            #[strong]
            view,
            move |_| if let Some(view) = view.upgrade() {
                view.search();
            }
        ));
        // Enter searches again, in what arrived since.
        own.search.connect_activate(glib::clone!(
            #[strong]
            view,
            move |_| if let Some(view) = view.upgrade() {
                view.search();
            }
        ));
        own.copy.connect_clicked(glib::clone!(
            #[strong]
            view,
            move |_| if let Some(view) = view.upgrade()
                && let Some(text) = view.selection()
            {
                view.clipboard().set_text(&text);
            }
        ));
        self.update_count();

        glib::spawn_future_local(async move {
            loop {
                inbox.arrived().await;
                match view.upgrade() {
                    Some(view) => view.receive(),
                    None => return,
                }
                // What arrives meanwhile goes in the next update.
                glib::timeout_future(FRAME).await;
            }
        });
    }

    fn factory(&self) -> gtk::SignalListItemFactory {
        let factory = gtk::SignalListItemFactory::new();
        factory.connect_setup(|_, item| {
            let label = gtk::Label::builder()
                .xalign(0.0)
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .css_classes(["monospace", "log-row"])
                .build();
            let item = item.downcast_ref::<gtk::ListItem>().expect("it is a list");
            item.set_child(Some(&label));
        });
        let view = self.downgrade();
        factory.connect_bind(move |_, item| {
            let item = item.downcast_ref::<gtk::ListItem>().expect("it is a list");
            let label = item.child().and_downcast::<gtk::Label>();
            let row = item.item().and_downcast::<Row>();
            if let (Some(label), Some(row), Some(view)) = (label, row, view.upgrade()) {
                let line = row.line();
                label.set_label(&view.describe(&line));
                if matches!(line.content, Content::Note(_)) {
                    label.add_css_class("log-note");
                } else {
                    label.remove_css_class("log-note");
                }
            }
        });
        factory
    }

    fn show_lines(&self, lines: &Lines) {
        let own = self.imp();
        let selection = gtk::SingleSelection::builder()
            .model(lines)
            .autoselect(false)
            .can_unselect(true)
            .build();
        selection.connect_selected_item_notify(glib::clone!(
            #[weak(rename_to = view)]
            self,
            move |_| {
                let text = view.selection();
                let own = view.imp();
                own.copy.set_sensitive(text.is_some());
                own.full.set_visible(text.is_some());
                own.full.set_label(&text.unwrap_or_default());
            }
        ));
        own.list.set_model(Some(&selection));
        own.copy.set_sensitive(false);
        own.full.set_visible(false);
    }

    /// The chosen row, always with its original bytes.
    #[must_use]
    pub fn selection(&self) -> Option<String> {
        let selection = self.imp().list.model()?;
        let selection = selection.downcast::<gtk::SingleSelection>().ok()?;
        let line = selection.selected_item().and_downcast::<Row>()?.line();
        let mut text = self.describe(&line);
        if let Content::Data(data) | Content::Event { data, .. } = &line.content {
            let bytes = match (&line.content, self.imp().payload.get()) {
                (Content::Data(data), Some(payload)) => hex(payload(data)),
                _ => hex(data),
            };
            if !text.contains(&bytes) {
                text += &format!("\n{bytes}");
            }
        }
        Some(text)
    }

    /// Shows what arrived, unless the view is paused.
    fn receive(&self) {
        let own = self.imp();
        if own.pause.is_active() {
            return;
        }
        let follow = self.is_at_end() && !own.searching.get();
        let (lines, skipped) = self.inbox().take();
        announce_note(self, &lines);
        self.lines().append(lines, skipped);
        if follow {
            self.go_to_end();
        }
        self.update_count();
    }

    fn is_at_end(&self) -> bool {
        let position = self.imp().scrolled.vadjustment();
        position.value() + position.page_size() >= position.upper() - 4.0
    }

    fn go_to_end(&self) {
        let own = self.imp();
        if let Some(last) = own.list.model().and_then(|m| m.n_items().checked_sub(1)) {
            own.list.scroll_to(last, gtk::ListScrollFlags::NONE, None);
        }
    }

    fn search(&self) {
        let own = self.imp();
        let wanted = own.search.text().to_lowercase();
        let active = !wanted.is_empty();
        if active {
            let found = self
                .lines()
                .search(|line| self.describe(line).to_lowercase().contains(&wanted));
            self.show_lines(&found);
        } else if own.searching.get() {
            self.show_lines(self.lines());
            self.go_to_end();
        }
        own.searching.set(active);
        self.update_count();
    }

    fn update_count(&self) {
        let own = self.imp();
        let shown = own.list.model().map_or(0, |model| model.n_items()) as usize;
        let count = if own.searching.get() {
            ngettext("{n} match", "{n} matches", shown)
        } else {
            ngettext("{n} row", "{n} rows", shown)
        };
        own.count.set_label(&count);
        let notice = if own.pause.is_active() {
            Some(gettext("Paused. Reception and recording continue."))
        } else if self.lines().removed() > 0 {
            Some(gettext(
                "The oldest rows are not here any more. The session has them.",
            ))
        } else {
            None
        };
        own.notice.set_visible(notice.is_some());
        own.notice.set_label(&notice.unwrap_or_default());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_characters_are_only_shown() {
        assert_eq!(printable("a\0\u{1b}]0;x\u{7}\u{7f}"), "a␀␛]0;x␇␡");
        assert_eq!(printable("ñ\u{85}\u{202e}"), "ñ\u{fffd}\u{fffd}");
    }
}
