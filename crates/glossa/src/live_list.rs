// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! A list whose rows change many times per second. Only the visible ones are
//! written.

use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    rc::Rc,
};

use adw::prelude::*;
use gtk::{gio, glib};

/// What a row says.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Entry {
    pub title: String,
    pub value: String,
    pub details: String,
    /// Whether it changed a moment ago. It has a mark and more weight.
    pub recent: bool,
    /// Whether there is no value to trust.
    pub dim: bool,
}

struct Labels {
    title: gtk::Label,
    value: gtk::Label,
    details: gtk::Label,
}

pub struct LiveList<K: 'static> {
    pub root: gtk::Box,
    keys: gio::ListStore,
    entries: RefCell<BTreeMap<K, Entry>>,
    /// The rows that GTK is showing, by position in the pool of widgets.
    shown: RefCell<Vec<(gtk::ListItem, Labels)>>,
    selection: gtk::SingleSelection,
    list: gtk::ListView,
    position: gtk::Adjustment,
    empty: gtk::Label,
    full: gtk::Label,
    busy: Cell<bool>,
}

impl<K: Clone + Ord + 'static> LiveList<K> {
    #[must_use]
    pub fn new(name: &str) -> Rc<Self> {
        let keys = gio::ListStore::new::<glib::BoxedAnyObject>();
        let selection = gtk::SingleSelection::builder()
            .model(&keys)
            .autoselect(false)
            .can_unselect(true)
            .build();
        let factory = gtk::SignalListItemFactory::new();
        let list = gtk::ListView::builder()
            .model(&selection)
            .factory(&factory)
            .show_separators(true)
            .css_classes(["live"])
            .build();
        list.update_property(&[gtk::accessible::Property::Label(name)]);
        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        let empty = gtk::Label::builder()
            .wrap(true)
            .justify(gtk::Justification::Center)
            .margin_top(24)
            .margin_bottom(24)
            .margin_start(12)
            .margin_end(12)
            .build();
        root.append(&empty);
        let scrolled = gtk::ScrolledWindow::builder()
            .vexpand(true)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .child(&list)
            .build();
        root.append(&scrolled);
        let full = gtk::Label::builder()
            .wrap(true)
            .wrap_mode(gtk::pango::WrapMode::WordChar)
            .xalign(0.0)
            .selectable(true)
            .visible(false)
            .margin_top(6)
            .margin_bottom(6)
            .margin_start(12)
            .margin_end(12)
            .css_classes(["caption"])
            .build();
        root.append(&full);
        let this = Rc::new(Self {
            root,
            keys,
            entries: RefCell::default(),
            shown: RefCell::default(),
            selection,
            list,
            position: scrolled.vadjustment(),
            empty,
            full,
            busy: Cell::default(),
        });
        this.connect(&factory);
        this
    }

    fn connect(self: &Rc<Self>, factory: &gtk::SignalListItemFactory) {
        let weak = Rc::downgrade(self);
        factory.connect_setup(move |_, item| {
            let item = item.downcast_ref::<gtk::ListItem>().expect("it is a list");
            let label = |classes: &[&str]| {
                gtk::Label::builder()
                    .xalign(0.0)
                    .wrap(true)
                    .wrap_mode(gtk::pango::WrapMode::WordChar)
                    .css_classes(classes.to_vec())
                    .build()
            };
            let labels = Labels {
                title: label(&[]),
                value: label(&["numeric"]),
                details: label(&["caption", "live-details"]),
            };
            labels.title.set_hexpand(true);
            let line = gtk::Box::new(gtk::Orientation::Horizontal, 12);
            line.append(&labels.title);
            line.append(&labels.value);
            let row = gtk::Box::new(gtk::Orientation::Vertical, 0);
            row.append(&line);
            row.append(&labels.details);
            item.set_child(Some(&row));
            if let Some(this) = weak.upgrade() {
                this.shown.borrow_mut().push((item.clone(), labels));
            }
        });
        let weak = Rc::downgrade(self);
        factory.connect_bind(move |_, item| {
            if let Some(this) = weak.upgrade() {
                let shown = this.shown.borrow();
                if let Some((item, labels)) = shown.iter().find(|(own, _)| own == item) {
                    this.write(item, labels);
                }
            }
        });
        let weak = Rc::downgrade(self);
        factory.connect_teardown(move |_, item| {
            if let Some(this) = weak.upgrade()
                && let Ok(mut shown) = this.shown.try_borrow_mut()
            {
                shown.retain(|(own, _)| own != item);
            }
        });
    }

    fn write(&self, item: &gtk::ListItem, labels: &Labels) {
        let Some(key) = item.item().and_downcast::<glib::BoxedAnyObject>() else {
            return;
        };
        let entries = self.entries.borrow();
        let Some(entry) = entries.get(&*key.borrow::<K>()) else {
            return;
        };
        let title = if entry.recent {
            format!("● {}", entry.title)
        } else {
            entry.title.clone()
        };
        labels.title.set_label(&title);
        labels.value.set_label(&entry.value);
        labels.details.set_label(&entry.details);
        labels.details.set_visible(!entry.details.is_empty());
        let class = |label: &gtk::Label, name: &str, on: bool| {
            if on {
                label.add_css_class(name);
            } else {
                label.remove_css_class(name);
            }
        };
        class(&labels.title, "heading", entry.recent);
        class(&labels.value, "heading", entry.recent);
        class(&labels.value, "dim-label", entry.dim);
    }

    /// Runs `action` when somebody opens a row, instead of showing its details.
    pub fn connect_open(self: &Rc<Self>, action: impl Fn(&K) + 'static) {
        self.list.set_single_click_activate(true);
        let weak = Rc::downgrade(self);
        self.list.connect_activate(move |_, position| {
            let Some(this) = weak.upgrade() else { return };
            let key = this.keys.item(position);
            if let Some(key) = key.and_downcast::<glib::BoxedAnyObject>() {
                // The action may change the list.
                let key = key.borrow::<K>().clone();
                action(&key);
            }
        });
    }

    /// Replaces everything. `nothing` is what an empty list says, and `explain`
    /// gives the details of the chosen row.
    pub fn update(
        &self,
        entries: BTreeMap<K, Entry>,
        nothing: &str,
        explain: impl Fn(&K) -> Option<String>,
    ) {
        if self.busy.replace(true) {
            return;
        }
        let same = self.entries.borrow().keys().eq(entries.keys());
        self.entries.replace(entries);
        if !same {
            self.arrange();
        }
        self.empty.set_visible(self.keys.n_items() == 0);
        self.empty.set_label(nothing);
        for (item, labels) in &*self.shown.borrow() {
            self.write(item, labels);
        }
        let chosen = self
            .selection
            .selected_item()
            .and_downcast::<glib::BoxedAnyObject>();
        let text = chosen.and_then(|key| explain(&*key.borrow::<K>()));
        self.full.set_visible(text.is_some());
        let text = text.unwrap_or_default();
        // Writing it again would lose what the user selected.
        if self.full.label() != text {
            self.full.set_label(&text);
        }
        self.busy.set(false);
    }

    /// Adds and removes only the rows that differ, so that the rest do not move.
    fn arrange(&self) {
        // GTK keeps the row that was first in its place, so new rows above it would
        // be out of sight. Whoever scrolled is reading something, and stays there.
        let at_the_top = self.position.value() < 1.0;
        let wanted: Vec<K> = self.entries.borrow().keys().cloned().collect();
        let mut position = 0;
        for key in wanted {
            loop {
                let here = self
                    .keys
                    .item(position)
                    .and_downcast::<glib::BoxedAnyObject>();
                let order = here.map(|here| here.borrow::<K>().cmp(&key));
                match order {
                    Some(std::cmp::Ordering::Less) => self.keys.remove(position),
                    Some(std::cmp::Ordering::Equal) => break,
                    _ => {
                        let key = glib::BoxedAnyObject::new(key.clone());
                        self.keys.insert(position, &key);
                        break;
                    }
                }
            }
            position += 1;
        }
        let extra = self.keys.n_items() - position;
        self.keys
            .splice(position, extra, &[] as &[glib::BoxedAnyObject]);
        if at_the_top && position > 0 {
            self.list.scroll_to(0, gtk::ListScrollFlags::NONE, None);
        }
    }
}
