// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The live log, with rows that a test makes.

use std::{
    env, fs, thread,
    time::{Duration, Instant},
};

use adw::prelude::*;
use glossa::log::{Content, Inbox, Line, LogView, Marks};
use interpres_client::{Losses, StreamRecord};

use crate::{
    Case, ENGLISH,
    stage::{Stand, prepare},
};

pub const CASES: &[Case] = &[
    ("log_keeps_the_row_that_is_read", ENGLISH, scroll),
    ("log_pause_search_and_copy", ENGLISH, pause),
    ("log_is_smooth", ENGLISH, smooth),
];

fn line(number: u64) -> Line {
    Line {
        time_ns: number * 1_000_000,
        content: Content::Data(number.to_be_bytes()[4..].into()),
    }
}

fn stand() -> (Stand, LogView) {
    prepare();
    let view = LogView::default();
    (Stand::new(&view, 360), view)
}

/// The scrolled part of the log.
fn position(stand: &Stand) -> gtk::Adjustment {
    let widgets = stand.widgets();
    let scrolled = widgets
        .iter()
        .find_map(|w| w.downcast_ref::<gtk::ScrolledWindow>());
    scrolled.expect("the log scrolls").vadjustment()
}

/// The first row that is completely visible, with its height in the window.
fn first_row(stand: &Stand) -> (String, f32) {
    let rows = stand
        .widgets()
        .into_iter()
        .filter(|w| w.has_css_class("log-row"));
    let top = position_top(stand);
    rows.filter_map(|row| {
        let y = row.compute_bounds(&stand.window)?.y();
        let label = row.downcast::<gtk::Label>().ok()?;
        (y >= top).then(|| (label.text().to_string(), y))
    })
    .min_by(|a, b| a.1.total_cmp(&b.1))
    .expect("there are rows")
}

fn position_top(stand: &Stand) -> f32 {
    let widgets = stand.widgets();
    let list = widgets.iter().find(|w| w.is::<gtk::ScrolledWindow>());
    let list = list.expect("the log scrolls");
    list.compute_bounds(&stand.window)
        .expect("it is inside")
        .y()
}

fn scroll() {
    let (stand, view) = stand();
    let inbox = view.inbox();
    (0..60_000).for_each(|n| inbox.push(line(n)));
    stand.expect("50000 rows");
    stand.expect("The oldest rows are not here any more. The session has them.");
    // It follows what arrives.
    stand.expect("00 00 EA 5F");
    inbox.push(line(60_000));
    stand.expect("00 00 EA 60");
    // Reading something old, more rows arrive and as many leave. The list first has
    // to finish going to the last row, which takes longer in a busy computer.
    stand.rest();
    let place = position(&stand);
    place.set_value(place.upper() / 2.0);
    stand.rest();
    let before = first_row(&stand);
    for start in 0..40 {
        (0..200).for_each(|n| inbox.push(line(60_001 + start * 200 + n)));
        stand.rest();
        let now = first_row(&stand);
        assert_eq!(now.0, before.0, "after {} rows", (start + 1) * 200);
        assert!(
            (now.1 - before.1).abs() < 1.0,
            "{now:?} instead of {before:?}"
        );
    }
    // At the end again, it follows.
    let place = position(&stand);
    place.set_value(place.upper());
    stand.rest();
    inbox.push(line(0xABCDEF));
    stand.expect("00 AB CD EF");
}

fn pause() {
    let (stand, view) = stand();
    let mut sink = Marks::default().into_sink(view.inbox());
    let mut data = |sequence: u64, data: &[u8]| {
        sink(StreamRecord::Data {
            sequence,
            time_ns: 0,
            data: data.into(),
        });
        if sequence == 1 {
            sink(StreamRecord::Loss(Losses {
                client: 40,
                ..Losses::default()
            }));
        }
    };
    data(0, b"hello");
    data(1, &[0, 0xff, 0x80]);
    data(42, b"after");
    stand.expect("4 rows");
    stand.expect("Lost records: 40.");
    stand.picture("log-losses");

    stand.press("Pause the view");
    stand.expect("Paused. Reception and recording continue.");
    data(43, b"hidden");
    stand.rest();
    assert!(!stand.sees("68 69 64 64 65 6E"));
    stand.press("Pause the view");
    stand.expect("68 69 64 64 65 6E");
    stand.expect("5 rows");

    stand.press("Search in these rows");
    let widgets = stand.widgets();
    let entry = widgets
        .iter()
        .find_map(|w| w.downcast_ref::<gtk::SearchEntry>());
    entry.expect("it is visible").set_text("ff 80");
    stand.expect("1 match");
    assert!(!stand.sees("68 65 6C 6C 6F"));
    // The live log goes on behind the result.
    data(44, b"more");
    stand.rest();
    stand.expect("1 match");
    stand.press("Search in these rows");
    stand.expect("6 rows");

    // A format that shows text must not lose the bytes.
    view.set_format(std::rc::Rc::new(|data| {
        String::from_utf8_lossy(data).into()
    }));
    let widgets = stand.widgets();
    let list = widgets
        .iter()
        .find_map(|w| w.downcast_ref::<gtk::ListView>());
    let model = list.and_then(gtk::ListView::model).expect("it has rows");
    model.select_item(1, true);
    let copied = view.selection().expect("a row is chosen");
    assert!(copied.ends_with("\n00 FF 80"), "{copied:?}");
    stand.expect("00 FF 80");
    stand.press("Copy the chosen row");
}

/// Resident memory in MB.
fn memory() -> u64 {
    let status = fs::read_to_string("/proc/self/status").expect("it exists");
    let line = status.lines().find(|line| line.starts_with("VmRSS"));
    let number = line.and_then(|line| line.split_whitespace().nth(1));
    number
        .expect("it is there")
        .parse::<u64>()
        .expect("a number")
        / 1024
}

/// Frames of CAN at the rate of a full bus of 1 Mbit/s. `LOAD_SECONDS=60` is the
/// complete test; the usual one only looks for something broken.
fn smooth() {
    const RATE: u64 = 8000;
    let seconds: u64 = env::var("LOAD_SECONDS").map_or(3, |s| s.parse().expect("a number"));
    let (stand, view) = stand();
    let inbox: Inbox = view.inbox();
    let clock = view.frame_clock().expect("it is visible");
    let frames = std::rc::Rc::new(std::cell::Cell::new(0_u32));
    let counter = std::rc::Rc::clone(&frames);
    clock.connect_after_paint(move |_| counter.set(counter.get() + 1));
    let start_memory = memory();
    let source = thread::spawn(move || {
        let start = Instant::now();
        let mut sent = 0;
        while start.elapsed() < Duration::from_secs(seconds) {
            let due =
                u64::try_from(start.elapsed().as_micros()).expect("it fits") * RATE / 1_000_000;
            (sent..due).for_each(|n| inbox.push(line(n)));
            sent = due;
            thread::sleep(Duration::from_millis(1));
        }
        sent
    });
    let mut rates = Vec::new();
    for _ in 0..seconds {
        let (start, before) = (Instant::now(), frames.get());
        while start.elapsed() < Duration::from_secs(1) {
            stand.turn();
        }
        rates.push(f64::from(frames.get() - before) / start.elapsed().as_secs_f64());
    }
    if env::var_os("LOAD_SECONDS").is_some() {
        println!("frames in each second: {rates:.0?}");
    }
    let sent = source.join().expect("it ends");
    stand.rest();
    let shown = u64::from(view.lines().n_items());
    let lost = sent - shown - view.lines().removed();
    // The first second is the start of the renderer, and it is given apart.
    let start_rate = rates.remove(0);
    let worst = rates.iter().copied().fold(f64::INFINITY, f64::min);
    let average = rates.iter().sum::<f64>() / rates.len() as f64;
    println!(
        "{}: {seconds} s, {sent} rows, {average:.0} frames/s, worst second {worst:.0}, first \
         second {start_rate:.0}, {lost} lost, memory {start_memory} to {} MB",
        env::var("GSK_RENDERER").unwrap_or_default(),
        memory()
    );
    assert_eq!(lost, 0);
    // The complete test decides; a busy computer must not fail the short one.
    if seconds >= 60 {
        assert!(worst >= 30.0, "{rates:?}");
    }
}
