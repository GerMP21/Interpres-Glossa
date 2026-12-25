// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The rows of a log, in a circular buffer. An object exists only for the rows
//! that the list shows.

use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
};

use gtk::{gio, glib, prelude::*, subclass::prelude::*};

/// What a row has.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Content {
    /// The bytes as they arrived.
    Data(Vec<u8>),
    /// What some bytes mean, already translated.
    Event { text: String, data: Vec<u8> },
    /// A loss, an error or another event, already translated.
    Note(String),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Line {
    /// Nanoseconds since 1970.
    pub time_ns: u64,
    pub content: Content,
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Row {
        pub line: RefCell<Option<Line>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Row {
        const NAME: &'static str = "GlossaLogRow";
        type Type = super::Row;
    }

    impl ObjectImpl for Row {}

    #[derive(Default)]
    pub struct Lines {
        pub lines: RefCell<VecDeque<Line>>,
        pub limit: Cell<usize>,
        /// Rows that were removed to respect the limit.
        pub removed: Cell<u64>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Lines {
        const NAME: &'static str = "GlossaLogLines";
        type Type = super::Lines;
        type Interfaces = (gio::ListModel,);
    }

    impl ObjectImpl for Lines {}

    impl ListModelImpl for Lines {
        fn item_type(&self) -> glib::Type {
            super::Row::static_type()
        }

        fn n_items(&self) -> u32 {
            u32::try_from(self.lines.borrow().len()).unwrap_or(u32::MAX)
        }

        fn item(&self, position: u32) -> Option<glib::Object> {
            let line = self.lines.borrow().get(position as usize)?.clone();
            let row: super::Row = glib::Object::new();
            row.imp().line.replace(Some(line));
            Some(row.upcast())
        }
    }
}

glib::wrapper! {
    pub struct Row(ObjectSubclass<imp::Row>);
}

impl Row {
    /// Its content.
    ///
    /// # Panics
    ///
    /// Panics if it was not created by [`Lines`].
    #[must_use]
    pub fn line(&self) -> Line {
        self.imp().line.borrow().clone().expect("the model sets it")
    }
}

glib::wrapper! {
    pub struct Lines(ObjectSubclass<imp::Lines>) @implements gio::ListModel;
}

impl Lines {
    /// An empty log that always has the newest `limit` rows, and never more than a
    /// tenth above that. Old rows leave in groups, because GTK creates its widgets
    /// again each time and one by one that takes most of the time.
    #[must_use]
    pub fn new(limit: usize) -> Self {
        let lines: Self = glib::Object::new();
        lines.imp().limit.set(limit);
        lines
    }

    #[must_use]
    pub fn limit(&self) -> usize {
        self.imp().limit.get()
    }

    /// How many old rows are not here any more.
    #[must_use]
    pub fn removed(&self) -> u64 {
        self.imp().removed.get()
    }

    /// Adds rows at the end, with at most one notification of each kind.
    /// `skipped` rows came before them and were already discarded.
    pub fn append(&self, mut new: VecDeque<Line>, skipped: u64) {
        let own = self.imp();
        let limit = own.limit.get();
        let excess = new.len().saturating_sub(limit);
        new.drain(..excess);
        let old = own.lines.borrow().len();
        // Old rows cannot stay if something between them and the new ones is missing.
        let leaving = if skipped > 0 || excess > 0 {
            old
        } else {
            let excess = (old + new.len()).saturating_sub(limit);
            if excess > limit / 10 { excess } else { 0 }
        };
        let gone = skipped + (leaving + excess) as u64;
        own.removed.set(own.removed.get() + gone);
        let count = |number: usize| u32::try_from(number).unwrap_or(u32::MAX);
        if leaving > 0 {
            own.lines.borrow_mut().drain(..leaving);
            self.items_changed(0, count(leaving), 0);
        }
        if !new.is_empty() {
            let added = new.len();
            own.lines.borrow_mut().append(&mut new);
            self.items_changed(count(old - leaving), 0, count(added));
        }
    }

    /// A separate log with the rows that `matches` accepts.
    #[must_use]
    pub fn search(&self, matches: impl Fn(&Line) -> bool) -> Self {
        let lines = self.imp().lines.borrow();
        let found = lines.iter().filter(|line| matches(line)).cloned().collect();
        let result = Self::new(self.limit());
        result.append(found, 0);
        result
    }

    pub fn clear(&self) {
        let old = self.n_items();
        self.imp().lines.borrow_mut().clear();
        self.imp().removed.set(0);
        self.items_changed(0, old, 0);
    }
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use super::*;

    fn line(number: u64) -> Line {
        Line {
            time_ns: number,
            content: Content::Data(number.to_le_bytes().into()),
        }
    }

    fn numbers(lines: &Lines) -> Vec<u64> {
        let rows = lines.iter::<Row>().map(|row| row.expect("it is a row"));
        rows.map(|row| row.line().time_ns).collect()
    }

    #[test]
    fn the_newest_rows_stay_in_order() {
        let lines = Lines::new(50_000);
        // What a list would believe if it only listened.
        let (believed, notices) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
        let (count, heard) = (Rc::clone(&believed), Rc::clone(&notices));
        lines.connect_items_changed(move |lines, position, removed, added| {
            assert!(position + removed <= count.get());
            count.set(count.get() - removed + added);
            heard.set(heard.get() + 1);
            assert_eq!(count.get(), lines.n_items());
        });
        for start in (0..200_000).step_by(1000) {
            lines.append((start..start + 1000).map(line).collect(), 0);
        }
        let first = lines.removed();
        assert_eq!(numbers(&lines), (first..200_000).collect::<Vec<_>>());
        assert!((145_000..=150_000).contains(&first), "{first}");
        assert_eq!(u64::from(believed.get()), 200_000 - first);
        // One for each batch, and only a few when old rows leave.
        assert!(notices.get() <= 200 + 30, "{}", notices.get());
    }

    #[test]
    fn a_batch_can_exceed_the_limit() {
        let lines = Lines::new(3);
        lines.append((0..2).map(line).collect(), 0);
        lines.append((2..9).map(line).collect(), 0);
        assert_eq!((numbers(&lines), lines.removed()), (vec![6, 7, 8], 6));
        // Seven rows never arrived here, so the previous ones cannot stay.
        lines.append((16..18).map(line).collect(), 7);
        assert_eq!((numbers(&lines), lines.removed()), (vec![16, 17], 16));
    }

    #[test]
    fn a_search_does_not_touch_the_log() {
        let lines = Lines::new(10);
        lines.append((0..10).map(line).collect(), 0);
        let found = lines.search(|line| line.time_ns % 4 == 1);
        lines.append((10..14).map(line).collect(), 0);
        assert_eq!(numbers(&found), [1, 5, 9]);
        assert_eq!(numbers(&lines), (4..14).collect::<Vec<_>>());
    }
}
