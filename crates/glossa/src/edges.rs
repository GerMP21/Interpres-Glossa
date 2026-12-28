// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The edges of GPIO lines as they arrive, with every loss in its place and a total
//! that is always visible.

use std::{
    cell::RefCell,
    rc::Rc,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use adw::prelude::*;
use gtk::glib;
use interpres_client::{EdgeEvent, EdgeRecord, LiveStream, StreamRecord};
use interpres_common::edges::Totals;

use crate::{
    daemon::Daemon,
    log::{Content, Inbox, Line, LogView, Marks, Reception, now_ns},
    text::{fill, gettext},
    widgets::note,
};

/// How often the total is written again.
const REFRESH: Duration = Duration::from_millis(100);

/// What arrived until now.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct Count {
    totals: Totals,
    /// Edges that Glossa was too slow to receive.
    not_received: u64,
    ended: bool,
}

/// The list of the edges and their total.
pub struct EdgeList {
    pub root: gtk::Box,
    total: gtk::Label,
    log: LogView,
    reception: RefCell<Option<Reception>>,
}

impl EdgeList {
    #[must_use]
    pub fn new() -> Rc<Self> {
        let root = gtk::Box::new(gtk::Orientation::Vertical, 6);
        let total = gtk::Label::builder()
            .xalign(0.0)
            .wrap(true)
            .css_classes(["heading"])
            .build();
        root.append(&total);
        root.append(&note(&gettext(
            "The times are when each edge reached the computer, so they do not give a frequency \
             or the length of a pulse. If the board lost the last ones, it did not say so.",
        )));
        let log = LogView::default();
        log.set_height_request(280);
        log.set_vexpand(true);
        log.set_format(Rc::new(describe));
        root.append(&log);
        Rc::new(Self {
            root,
            total,
            log,
            reception: RefCell::default(),
        })
    }

    /// Shows a stream from now on. `ended` is called when it ends.
    pub fn start(
        self: &Rc<Self>,
        daemon: &Daemon,
        stream: LiveStream,
        marks: Marks,
        ended: impl Fn() + 'static,
    ) {
        self.log.clear();
        let count = Arc::new(Mutex::new(Count::default()));
        self.show(&Count::default());
        let sink = sink(self.log.inbox(), marks, Arc::clone(&count));
        self.reception
            .replace(Some(Reception::start(daemon, stream, sink)));
        let (weak, mut shown) = (Rc::downgrade(self), Count::default());
        glib::timeout_add_local(REFRESH, move || {
            let Some(list) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            let now = count.lock().unwrap_or_else(PoisonError::into_inner).clone();
            if now != shown {
                shown = now;
                list.show(&shown);
            }
            if shown.ended {
                ended();
                return glib::ControlFlow::Break;
            }
            // Another reception has its own count.
            if Arc::strong_count(&count) == 1 {
                return glib::ControlFlow::Break;
            }
            glib::ControlFlow::Continue
        });
    }

    fn show(&self, count: &Count) {
        self.total.set_label(&total(count));
    }
}

fn total(count: &Count) -> String {
    let mut parts = vec![(gettext("Edges: {n}"), count.totals.edges())];
    for (text, amount) in [
        (gettext("lost by Linux: {n}"), count.totals.lost()),
        (
            gettext("times that the bridge lost some: {n}"),
            count.totals.bridge_lost,
        ),
        (gettext("not shown: {n}"), count.not_received),
    ] {
        if amount > 0 {
            parts.push((format!("⚠ {text}"), amount));
        }
    }
    let parts: Vec<_> = parts
        .iter()
        .map(|(text, amount)| fill(text, &[("n", &amount.to_string())]))
        .collect();
    parts.join(" · ")
}

/// Each edge as a row, with a mark before the ones that follow a loss.
fn sink(
    inbox: Inbox,
    mut marks: Marks,
    count: Arc<Mutex<Count>>,
) -> impl FnMut(StreamRecord) + Send + 'static {
    move |record| {
        let mut count = count.lock().unwrap_or_else(PoisonError::into_inner);
        let time_ns = match &record {
            StreamRecord::Data { time_ns, .. } => *time_ns,
            _ => now_ns(),
        };
        let content = match record {
            StreamRecord::Data { data, .. } => {
                let Some(edge) = EdgeRecord::decode(&data) else {
                    return;
                };
                count.totals.add(&edge);
                let lost = &[
                    ("n", edge.lost.to_string()),
                    ("line", edge.line.to_string()),
                ];
                let lost = lost.each_ref().map(|(name, value)| (*name, value.as_str()));
                if edge.event == EdgeEvent::BridgeLost {
                    vec![Content::Note(gettext(
                        "The bridge lost some edges. How many, and of which line, is not known.",
                    ))]
                } else if edge.lost > 0 {
                    let text = gettext("Linux lost {n} edges of line {line} here.");
                    vec![Content::Note(fill(&text, &lost)), Content::Data(data)]
                } else {
                    vec![Content::Data(data)]
                }
            }
            StreamRecord::Loss(mut losses) => {
                count.not_received = losses.client;
                // Each one of these is already in its place.
                (losses.source, losses.source_unknown) = (0, false);
                marks.lines(StreamRecord::Loss(losses))
            }
            other => {
                count.ended |= matches!(other, StreamRecord::End { .. });
                marks.lines(other)
            }
        };
        for content in content {
            inbox.push(Line { time_ns, content });
        }
    }
}

fn describe(data: &[u8]) -> String {
    let Some(edge) = EdgeRecord::decode(data) else {
        return String::new();
    };
    let text = if edge.event == EdgeEvent::Rising {
        gettext("Line {line}: rising")
    } else {
        gettext("Line {line}: falling")
    };
    fill(&text, &[("line", &edge.line.to_string())])
}

/// The edges that another computer watches.
#[must_use]
pub fn of_another(daemon: &Daemon, stream: LiveStream) -> gtk::Widget {
    let list = EdgeList::new();
    list.start(daemon, stream, Marks::of_another(), || {});
    let root = list.root.clone();
    root.connect_destroy(move |_| {
        let _ = &list;
    });
    root.upcast()
}
