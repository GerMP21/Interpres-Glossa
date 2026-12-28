// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Capturing signals, looking at them, decoding them and measuring.

use std::{
    cell::Cell,
    fs,
    rc::Rc,
    sync::{Arc, RwLock},
    time::{Duration, Instant},
};

use adw::prelude::*;
use glossa::wave::{
    Waveform,
    summary::{Shape, Summary, Window},
};
use gtk::gdk;
use interpres::{
    bridges::Analyzer,
    devices::Node,
    hardware::Adapters,
    logic::{Board, Source},
    sim::I2cBus,
};
use interpres_decoders::logic::{Annotation, Problem, What};
use interpres_testing::{SIGROK, Signals};

use crate::{
    Case, ENGLISH, SPANISH,
    stage::{Equipment, Stand, User},
};

pub const CASES: &[Case] = &[
    ("logic_from_capture_to_measurement", ENGLISH, whole),
    ("logic_incomplete_capture_says_why", ENGLISH, incomplete),
    ("logic_capture_can_be_stopped", ENGLISH, stopped),
    ("logic_moves_by_touch_mouse_and_keyboard", ENGLISH, hands),
    ("logic_long_captures_are_smooth", ENGLISH, long),
    ("logic_in_spanish", SPANISH, spanish),
    ("logic_waits_for_a_trigger", ENGLISH, trigger),
    (
        "logic_waits_for_a_trigger_in_spanish",
        SPANISH,
        spanish_trigger,
    ),
];

/// Samples of a cycle of the clock.
const CYCLE: usize = 8;

fn open(driver: String, width: i32) -> (Equipment, User) {
    let mut equipment = Equipment::new();
    equipment.sysfs.plug_analyzer("1-3", true);
    let adapters = Adapters {
        logic: Arc::new(move |_| {
            Ok(Source {
                program: SIGROK.into(),
                driver: driver.clone(),
                board: None,
            })
        }),
        ..I2cBus::new().adapters()
    };
    equipment.start("logic_analyzer = true\n", adapters);
    let user = User::start(&equipment, width);
    (equipment, user)
}

/// Writes to a chip that answers and to one that does not.
pub fn traffic() -> Signals {
    let mut signals = Signals::new(0b11, 100);
    signals.i2c_start(CYCLE);
    signals.i2c_byte(0xa0, true, CYCLE);
    signals.i2c_byte(0x3c, true, CYCLE);
    signals.i2c_stop(CYCLE);
    signals.wait(50);
    signals.i2c_start(CYCLE);
    signals.i2c_byte(0xa2, false, CYCLE);
    signals.i2c_stop(CYCLE);
    signals
}

fn wave(user: &User) -> Waveform {
    let mut widgets = user.widgets().into_iter();
    let found = widgets.find_map(|widget| widget.downcast::<Waveform>().ok());
    found.expect("the signals are shown")
}

fn whole() {
    let file = tempfile::NamedTempFile::new().expect("it is created");
    let mut signals = traffic();
    signals.wait(1_000_000);
    fs::write(file.path(), &signals.samples).expect("it is written");
    let (_equipment, user) = open(format!("x-file:{}", file.path().display()), 360);
    user.press("Logic analyzer");
    user.expect("The analyzer only listens.");
    user.press("Prepare the analyzer");
    user.expect("Samples of each channel: 1000000");
    assert!(!user.sees("Wait for some levels"), "an FX2 cannot do it");
    user.expect_usable();
    user.picture("logic-prepared-360");
    user.press("Capture");
    user.press("3.3 V");
    user.expect("captura-1.sr of the session");
    assert!(!user.sees("INCOMPLETE"));
    let wave = wave(&user);
    user.until("all of it is shown", |_| wave.samples() == 1_000_000);
    user.expect_no_overflow();
    user.picture("logic-captured-360");

    user.press("Decode");
    user.expect("10 results · 1 problem");
    user.press("Nobody answered");
    // The ninth bit of the second address, where the chip had to answer.
    let from = signals_before_second_address();
    let answer = from + 8 * CYCLE + CYCLE / 2;
    let width = f64::from(wave.width()) - 56.0;
    let middle = wave.window().pixel_of(answer as f64);
    let bit = CYCLE as f64 / wave.window().per_pixel;
    assert!((middle - width / 2.0).abs() < bit / 2.0, "{middle}");
    user.expect_usable();
    user.picture("logic-problem-360");
    user.press("Next problem");
    user.press("Previous problem");

    // A period of the clock. Each tap goes to the edge that is next to it.
    let rise = |bit: usize| from + bit * CYCLE + CYCLE / 4;
    for (button, bit) in [("Move the cursor A", 5), ("Move the cursor B", 6)] {
        user.press(button);
        let x = wave.window().pixel_of(rise(bit) as f64) + 56.0;
        wave.tap(x + 1.0, 40.0);
    }
    assert_eq!(wave.cursors(), [5, 6].map(|bit| Some(rise(bit) as u64)));
    user.expect("Difference: 8 µs, with a resolution of 1 µs");
    user.expect("As a period: 125.0 kHz, between 111.1 kHz and 142.9 kHz");
    user.picture("logic-measured-360");
    user.resize(1200);
    user.expect_no_overflow();
    user.picture("logic-measured-1200");
}

/// Where the second address starts.
fn signals_before_second_address() -> usize {
    // Everything but its nine bits and the stop.
    traffic().samples.len() - 9 * CYCLE - 7 * CYCLE / 4
}

fn incomplete() {
    let (_equipment, user) = open("x-short".into(), 360);
    user.press("Logic analyzer");
    user.press("Prepare the analyzer");
    user.press("Capture");
    user.press("3.3 V");
    user.expect("INCOMPLETE: it ends after 250.000 ms, and 750000 samples are missing.");
    let wave = wave(&user);
    user.until("only what arrived is shown", |_| wave.samples() == 250_000);
    // It cannot be moved past its end.
    wave.press_key(gdk::Key::End, false);
    let width = f64::from(wave.width()) - 56.0;
    assert!(wave.window().sample_at(width) <= 250_000.5);
    user.picture("logic-incomplete-360");

    // Without a channel there is nothing to do.
    for channel in 0..8 {
        user.press(&format!("D{channel}"));
    }
    user.press("Capture");
    user.expect("Choose at least one channel.");
}

fn stopped() {
    let (_equipment, user) = open("x-endless".into(), 360);
    user.press("Logic analyzer");
    user.press("Prepare the analyzer");
    user.press("Capture");
    user.press("3.3 V");
    user.expect("Captured: ");
    user.press("Stop the capture");
    user.expect("INCOMPLETE");
    user.until("it can start again", |user| {
        user.button("Prepare the analyzer").is_sensitive()
    });
}

fn spanish() {
    let (_equipment, user) = open("x-short".into(), 360);
    user.press("Analizador lógico");
    user.press("Preparar el analizador");
    user.press("Capturar");
    user.press("3.3 V");
    user.expect("INCOMPLETA");
    user.press("Decodificar");
    user.expect("1 resultado · 1 problema");
    user.expect_no_overflow();
    user.expect_whole_actions();
    user.picture("logic-es-360");
}

type Find = Arc<dyn Fn(&Node) -> std::io::Result<Source> + Send + Sync>;

/// The analyzer of a Pico, whose captures behave in a way that the fake program knows.
pub fn board(equipment: &Equipment, behavior: &str) -> Find {
    let driver = format!("{}-{behavior}", equipment.bus.directory().display());
    Arc::new(move |node| {
        let Some(Analyzer::Board(facts)) = node.bridge().analyzer else {
            panic!("it is a board");
        };
        Ok(Source {
            program: SIGROK.into(),
            driver: driver.clone(),
            board: Some(Board {
                model: node.bridge().name,
                facts,
                present: "/".into(),
            }),
        })
    })
}

fn open_pico(behavior: &str, width: i32) -> (Equipment, User) {
    let mut equipment = Equipment::new();
    equipment.sysfs.plug_pico("1-2", "0015", 0);
    let adapters = Adapters {
        logic: board(&equipment, behavior),
        ..I2cBus::new().adapters()
    };
    equipment.start("logic_analyzer = true\npico = true\n", adapters);
    let user = User::start(&equipment, width);
    (equipment, user)
}

fn choose(user: &User, title: &str, place: u32) {
    let find = |user: &User| {
        let rows = user.widgets().into_iter();
        let mut rows = rows.filter_map(|widget| widget.downcast::<adw::ComboRow>().ok());
        rows.find(|row| row.title() == title)
    };
    user.until("the row is shown", |user| find(user).is_some());
    find(user).expect("it is shown").set_selected(place);
    user.rest();
}

pub fn wait_for_levels(user: &User) {
    let find = |user: &User| {
        let rows = user.widgets().into_iter();
        let mut rows = rows.filter_map(|widget| widget.downcast::<adw::ExpanderRow>().ok());
        rows.find(ExpanderRowExt::shows_enable_switch)
    };
    // The analyzer takes a moment to be prepared.
    user.until("the trigger is shown", |user| find(user).is_some());
    let row = find(user).expect("it is shown");
    row.set_enable_expansion(true);
    user.wait(Duration::from_millis(400));
}

fn trigger() {
    let (_equipment, user) = open_pico("board-hang", 360);
    user.press("Logic analyzer");
    user.press("Prepare the analyzer");
    user.expect("only for 3.3 V");
    // The usual rate, with the longest time that fits.
    user.expect("Samples of each channel: 100000");
    choose(&user, "Time", 3);
    user.expect("With these channels, at most 110880");
    assert!(!user.button("Capture").is_sensitive());
    choose(&user, "Time", 2);
    wait_for_levels(&user);
    user.press("Capture");
    user.expect("Choose the level of at least one channel.");
    choose(&user, "Channel 4", 1);
    choose(&user, "From before that moment", 2);
    user.expect_usable();
    user.picture("logic-trigger-360");
    user.resize(1200);
    user.picture("logic-trigger-1200");
    user.press("Capture");
    user.press("3.3 V");
    user.expect("Nothing arrived yet, after 1 s");
    assert!(!user.sees("Captured: 0"));
    user.picture("logic-waiting-1200");
    user.press("Stop the capture");
    user.expect("It was stopped");
}

fn spanish_trigger() {
    let (_equipment, user) = open_pico("board", 360);
    user.press("Analizador lógico");
    user.press("Preparar el analizador");
    wait_for_levels(&user);
    choose(&user, "Canal 4", 2);
    user.expect_usable();
    user.picture("logic-disparo-360");
    user.press("Capturar");
    user.press("3.3 V");
    user.expect("captura-1.sr de la sesión");
    assert!(!user.sees("INCOMPLETA"));
}

/// A part of the application with some samples.
fn stand(summary: Summary, channels: usize, width: i32) -> (Stand, Waveform) {
    crate::stage::prepare();
    let wave = Waveform::default();
    let user = Stand::new(&wave, width);
    let names = (0..channels).map(|own| (own, format!("D{own}"))).collect();
    wave.show(Arc::new(RwLock::new(summary)), 1_000_000, names);
    user.rest();
    (user, wave)
}

fn controller<T: IsA<gtk::glib::Object>>(wave: &Waveform) -> T {
    let all = wave.observe_controllers();
    let mut items = (0..all.n_items()).filter_map(|place| all.item(place));
    items
        .find_map(|own| own.downcast::<T>().ok())
        .expect("it has one")
}

/// What GTK tells the widget when somebody uses it. The compositor of the tests has no
/// mouse, keyboard or screen to touch.
fn hands() {
    let mut summary = Summary::new(1);
    let samples: Vec<u8> = (0..100_000_u32).map(|at| (at / 50 % 2) as u8).collect();
    summary.push(&samples);
    let (_user, wave) = stand(summary, 2, 656);
    let all = wave.window();
    assert!((all.per_pixel - 100_000.0 / 600.0).abs() < 1e-6, "{all:?}");

    // Two fingers that separate leave what is between them in its place.
    let pinch: gtk::GestureZoom = controller(&wave);
    pinch.emit_by_name::<()>("begin", &[&None::<gdk::EventSequence>]);
    for scale in [2.0, 10.0, 100.0] {
        pinch.emit_by_name::<()>("scale-changed", &[&scale]);
    }
    let near = wave.window();
    assert!((near.per_pixel * 100.0 - all.per_pixel).abs() < 1e-6);
    assert!((near.sample_at(300.0) - all.sample_at(300.0)).abs() < 1.0);

    // Dragging takes the signal with the finger, and does not place a cursor.
    let drag: gtk::GestureDrag = controller(&wave);
    let under = near.sample_at(144.0);
    drag.emit_by_name::<()>("drag-begin", &[&200.0, &40.0]);
    for x in [-20.0, -60.0, -100.0] {
        drag.emit_by_name::<()>("drag-update", &[&x, &3.0]);
    }
    drag.emit_by_name::<()>("drag-end", &[&-100.0, &3.0]);
    assert!((wave.window().sample_at(44.0) - under).abs() < 1.0);
    assert_eq!(wave.cursors(), [None, None]);
    // A tap does.
    drag.emit_by_name::<()>("drag-begin", &[&200.0, &40.0]);
    drag.emit_by_name::<()>("drag-end", &[&1.0, &0.0]);
    let placed = wave.cursors()[0].expect("it is placed");
    // At an edge, because one is near.
    assert_eq!(placed % 50, 0);

    // The wheel scrolls the page, except with Ctrl, which zooms at the pointer.
    let wheel: gtk::EventControllerScroll = controller(&wave);
    let before = wave.window();
    let used: bool = wheel.emit_by_name("scroll", &[&0.0, &1.0]);
    assert!(!used && wave.window() == before);
    let used: bool = wheel.emit_by_name("scroll", &[&1.0, &0.0]);
    assert!(used && wave.window().start > before.start);

    // Everything can also be done with the keys.
    let keys: gtk::EventControllerKey = controller(&wave);
    let press = |key: gdk::Key, state: gdk::ModifierType| -> bool {
        keys.emit_by_name(
            "key-pressed",
            &[
                &gtk::glib::translate::IntoGlib::into_glib(key),
                &0_u32,
                &state,
            ],
        )
    };
    let (none, shift) = (gdk::ModifierType::empty(), gdk::ModifierType::SHIFT_MASK);
    assert!(press(gdk::Key::_0, none));
    assert_eq!(wave.window(), all);
    assert!(press(gdk::Key::plus, none) && press(gdk::Key::plus, none));
    assert!((wave.window().per_pixel * 4.0 - all.per_pixel).abs() < 1e-6);
    assert!(press(gdk::Key::Home, none));
    assert!(wave.window().start.abs() < 1e-9);
    assert!(press(gdk::Key::Right, none));
    assert!((wave.window().start - 60.0 * wave.window().per_pixel).abs() < 1e-6);
    assert!(press(gdk::Key::End, none));
    assert!((wave.window().sample_at(600.0) - 100_000.0).abs() < 1.0);
    for _ in 0..12 {
        press(gdk::Key::plus, none);
    }
    // The cursor moves one sample, and the view goes with it.
    wave.place(0, 500);
    assert!(press(gdk::Key::Right, shift));
    assert_eq!(wave.cursors()[0], Some(501));
    assert!((0.0..600.0).contains(&wave.window().pixel_of(501.0)));
    assert!(press(gdk::Key::minus, none));
    // The others are for the rest of the window.
    assert!(!press(gdk::Key::Tab, none));
}

/// Moves the signals in every frame for some time. Returns the frames in each second
/// that the window showed, and how long describing one takes.
fn frames(user: &Stand, wave: &Waveform, change: impl Fn(&Waveform) + 'static) -> (f64, Duration) {
    let shown = Rc::new(Cell::new(0_u32));
    let count = Rc::clone(&shown);
    let clock = wave.add_tick_callback(move |wave, _| {
        change(wave);
        count.set(count.get() + 1);
        gtk::glib::ControlFlow::Continue
    });
    let start = Instant::now();
    user.wait(Duration::from_secs(3));
    let rate = f64::from(shown.get()) / start.elapsed().as_secs_f64();
    clock.remove();
    let start = Instant::now();
    for _ in 0..10 {
        wave.draw(&gtk::Snapshot::new());
    }
    (rate, start.elapsed() / 10)
}

/// 100 million samples of eight channels, with noise in some and one pulse in another.
fn long() {
    const SAMPLES: usize = 100_000_000;
    const PULSE: usize = 61_803_398;
    let mut piece = vec![0_u8; 1 << 20];
    let mut noise = 1_u32;
    for (at, sample) in piece.iter_mut().enumerate() {
        noise ^= noise << 13;
        noise ^= noise >> 17;
        noise ^= noise << 5;
        *sample = noise as u8 & 0x07 | u8::from(at / 5000 % 2 == 1) << 3;
    }
    let start = Instant::now();
    let mut summary = Summary::new(1);
    summary.reserve(SAMPLES);
    let mut at = 0;
    while at < SAMPLES {
        let size = piece.len().min(SAMPLES - at);
        let pulse = PULSE.checked_sub(at).filter(|place| *place < size);
        if let Some(place) = pulse {
            piece[place] |= 0x80;
        }
        assert!(summary.push(&piece[..size]));
        if let Some(place) = pulse {
            piece[place] &= 0x7f;
        }
        at += size;
    }
    let built = start.elapsed();
    let memory = summary.memory();
    // The samples, and less than a sixth more.
    assert!(memory < SAMPLES * 7 / 6, "{memory} bytes");
    let whole = Window {
        start: 0.0,
        per_pixel: SAMPLES as f64 / 1144.0,
    };
    let marks = summary.runs(&[7], whole, 1144);
    assert_eq!(
        marks[0].iter().filter(|r| r.shape == Shape::Busy).count(),
        1
    );

    let (user, wave) = stand(summary, 8, 1200);
    wave.annotate(
        (0..1_000_000_u64)
            .map(|own| Annotation {
                start: own * 100,
                end: own * 100 + 80,
                what: What::Data {
                    value: own as u16 & 0xff,
                },
                problem: (own % 1000 == 0).then_some(Problem::Framing),
                doubtful: false,
            })
            .collect(),
    );
    let out = Cell::new(false);
    let zoom = frames(&user, &wave, move |wave| {
        // In to the samples and out again.
        let near = wave.window().per_pixel;
        out.set(near < 0.1 || out.get() && near < 80_000.0);
        wave.zoom(if out.get() { 0.8 } else { 1.25 }, Some(700.0));
    });
    wave.fit();
    wave.zoom(50.0, None);
    let pan = frames(&user, &wave, |wave| wave.pan(17.0));
    wave.center(PULSE as u64, PULSE as u64 + 400);
    let near = frames(&user, &wave, |wave| wave.pan(17.0));
    println!(
        "built in {built:?} with {} MB; zoom {zoom:.1?}, pan {pan:.1?}, near {near:.1?}",
        memory / 1_000_000
    );
    // Without a GPU, painting depends on the computer and not on this program.
    let gpu = std::env::var("GSK_RENDERER").is_ok_and(|own| own == "gl" || own == "vulkan");
    for (rate, described) in [zoom, pan, near] {
        assert!(described < Duration::from_millis(33), "{described:?}");
        assert!(!gpu || rate >= 30.0, "{rate} frames in a second");
    }
}
