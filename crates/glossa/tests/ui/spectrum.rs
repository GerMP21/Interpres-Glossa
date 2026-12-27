// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Looking at the radio spectrum with the simulated receiver.

use std::{
    fs,
    os::unix::fs::symlink,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use adw::prelude::*;
use glossa::spectrum::{chart::SpectrumChart, history::MOST_SWEEPS};
use gtk::gdk;
use interpres::{hardware::Adapters, radio::Source, sim::I2cBus};
use interpres_client::{SpectrumPart, SpectrumSweep};
use interpres_testing::RTL_SDR;

use crate::{
    Case, ENGLISH, SPANISH,
    stage::{Equipment, Stand, User},
};

pub const CASES: &[Case] = &[
    ("spectrum_from_start_to_stop", ENGLISH, whole),
    ("spectrum_own_range_and_errors", ENGLISH, written),
    ("spectrum_incomplete_says_why", ENGLISH, incomplete),
    ("spectrum_unknown_tuner_is_said", ENGLISH, unknown),
    ("spectrum_reads_by_touch_and_keyboard", ENGLISH, hands),
    ("spectrum_longest_capture_is_smooth", ENGLISH, long),
    ("spectrum_in_spanish", SPANISH, spanish),
];

type Receiver = Arc<dyn Fn(&interpres::devices::Node) -> Source + Send + Sync>;

fn programs(equipment: &Equipment) -> PathBuf {
    equipment.bus.directory().join("programs")
}

/// A receiver that behaves as `crates/testing/programs/rtl-sdr` says.
pub fn receiver(equipment: &Equipment, behavior: &str) -> Receiver {
    let programs = programs(equipment);
    fs::create_dir(&programs).expect("it is created");
    for name in ["rtl_test", "rtl_power", "rtl_433"] {
        symlink(RTL_SDR, programs.join(name)).expect("it is linked");
    }
    behave(&programs, behavior);
    Arc::new(move |node| Source {
        test: programs.join("rtl_test"),
        power: programs.join("rtl_power"),
        sensors: programs.join("rtl_433"),
        ..Source::usb(node)
    })
}

fn behave(programs: &Path, behavior: &str) {
    fs::write(programs.join("behavior"), behavior).expect("it is written");
}

fn open(behavior: &str) -> (Equipment, User) {
    let mut equipment = Equipment::new();
    equipment.sysfs.plug_receiver("1-3", "00000001", None);
    let adapters = Adapters {
        radio: receiver(&equipment, behavior),
        ..I2cBus::new().adapters()
    };
    equipment.start("radio_spectrum = true\n", adapters);
    let user = User::start(&equipment, 360);
    (equipment, user)
}

fn chart(user: &User) -> SpectrumChart {
    let mut widgets = user.widgets().into_iter();
    let found = widgets.find_map(|widget| widget.downcast::<SpectrumChart>().ok());
    found.expect("the chart is shown")
}

fn whole() {
    let (_equipment, user) = open("good");
    user.press("Radio spectrum");
    user.expect("It only receives.");
    user.press("Prepare the receiver");
    user.expect("This tuner usually reaches 22 MHz – 1100 MHz.");
    // Nothing has to be written, and nothing asks for a voltage.
    user.expect_usable();
    user.press("Start");
    user.expect("Sweeps: 5");
    user.expect("not calibrated");
    // The strongest ones are text, and what the receiver can produce says so.
    user.expect("MHz · 10.2 dB");
    user.expect("434 MHz · -5.0 dB");
    user.expect("? The receiver itself can have produced it.");
    assert!(!user.sees("dBm"));
    user.expect_usable();
    user.picture("spectrum-running-360");
    user.press("434 MHz · -5.0 dB");
    user.expect("434 MHz: now -5.0 dB, highest -5.0 dB");
    user.press("Stop");
    user.expect("INCOMPLETE:");
    user.expect("espectro-1.csv of the session");
    user.until("it can start again", |user| {
        user.button("Prepare the receiver").is_sensitive()
    });
    // What was measured stays, and another one starts from nothing.
    assert!(!chart(&user).with_history(|own| own.is_empty()));
    user.press("Start");
    user.expect_gone("INCOMPLETE");
    user.expect("Sweeps: 3");
    user.back();
    user.expect("Radio spectrum");
}

fn written() {
    let (equipment, user) = open("good");
    user.press("Radio spectrum");
    user.press("Prepare the receiver");
    user.expect("Another range");
    user.press("Another range");
    user.press("Start");
    user.expect("Write where the range starts and ends");
    user.entry("From, in MHz").set_text("1500");
    user.entry("To, in MHz").set_text("1502");
    user.press("Start");
    user.expect("The details say what the limit is.");
    user.entry("From, in MHz").set_text("868,1");
    user.entry("To, in MHz").set_text("869.1");
    user.press("Start");
    user.expect("Sweeps: 2");
    let asked = fs::read_to_string(programs(&equipment).join("arguments")).expect("it exists");
    let asked = asked.lines().last().expect("it has some");
    assert!(asked.contains("868100000:869100000:2500"), "{asked}");
    // The highest gain, and never the voltage of the antenna.
    assert!(
        asked.contains("-g 19.7") && !asked.contains("-T"),
        "{asked}"
    );
}

fn incomplete() {
    let (equipment, user) = open("busy");
    user.press("Radio spectrum");
    user.press("Prepare the receiver");
    user.expect("Bus: rtlsdr-00000001/radio");
    behave(&programs(&equipment), "ends");
    user.press("Prepare the receiver");
    user.press("Start");
    user.expect("INCOMPLETE: 3 sweeps.");
    user.expect("MHz · 10.2 dB");
    user.expect_no_overflow();
    user.picture("spectrum-incomplete-360");
}

fn unknown() {
    let (_equipment, user) = open("unknown");
    user.press("Radio spectrum");
    user.press("Prepare the receiver");
    user.expect("It is not known which frequencies this tuner reaches.");
}

fn spanish() {
    let (_equipment, user) = open("ends");
    user.press("Espectro de radio");
    user.press("Preparar el receptor");
    user.press("Iniciar");
    user.expect("INCOMPLETO: 3 barridos.");
    user.expect("El propio receptor la pudo producir.");
    user.expect_usable();
    user.expect_whole_actions();
    user.picture("spectrum-es-360");
}

fn sweep(number: u32, levels: usize) -> SpectrumSweep {
    let level = |at: usize| -20.0 + ((at * 7 + number as usize) % 13) as f32 / 4.0;
    SpectrumSweep {
        number,
        parts: vec![SpectrumPart {
            low_hz: 100_000_000,
            step_hz: 1000.0,
            samples: 100,
            levels: (0..levels).map(level).collect(),
        }],
    }
}

fn stand() -> (Stand, SpectrumChart) {
    crate::stage::prepare();
    let chart = SpectrumChart::default();
    let user = Stand::new(&chart, 656);
    user.rest();
    (user, chart)
}

fn controller<T: IsA<gtk::glib::Object>>(chart: &SpectrumChart) -> T {
    let all = chart.observe_controllers();
    let mut items = (0..all.n_items()).filter_map(|place| all.item(place));
    items
        .find_map(|own| own.downcast::<T>().ok())
        .expect("it has one")
}

fn hands() {
    let (_user, chart) = stand();
    let keys: gtk::EventControllerKey = controller(&chart);
    let press = |key: gdk::Key| -> bool {
        let key = gtk::glib::translate::IntoGlib::into_glib(key);
        let none = gdk::ModifierType::empty();
        keys.emit_by_name("key-pressed", &[&key, &0_u32, &none])
    };
    // There is nothing to read yet.
    assert!(!press(gdk::Key::Right));
    assert_eq!(chart.reading(), "");
    chart.add(&sweep(1, 600));
    chart.add(&sweep(2, 600));
    chart.draw(&gtk::Snapshot::new());

    // A pixel for each level.
    let drag: gtk::GestureDrag = controller(&chart);
    drag.emit_by_name::<()>("drag-begin", &[&156.5, &60.0]);
    assert!(chart.reading().starts_with("100.1 MHz: now "));
    assert!(press(gdk::Key::Right));
    assert!(chart.reading().starts_with("100.101 MHz: "));
    assert!(press(gdk::Key::Left) && press(gdk::Key::Page_Down));
    assert!(chart.reading().starts_with("100.13 MHz: "));
    assert!(press(gdk::Key::Home) && press(gdk::Key::Left));
    assert!(chart.reading().starts_with("100 MHz: "));
    assert!(press(gdk::Key::End) && press(gdk::Key::Right));
    assert!(chart.reading().starts_with("100.599 MHz: "));
    chart.place_at(100_300_400);
    // In the middle there is a mark, which is also said.
    let reading = chart.reading();
    assert!(reading.starts_with("100.3 MHz: "), "{reading}");
    assert!(reading.contains("The receiver itself can have produced it."));
    assert!(!press(gdk::Key::Tab), "it is for the rest of the window");
    // Another range has other levels.
    chart.add(&sweep(3, 100));
    assert_eq!(chart.reading(), "");
}

/// One hour at one sweep each second, as fast as this computer can.
fn long() {
    let (user, chart) = stand();
    let mut slowest = Duration::ZERO;
    for number in 1..=3600 {
        let start = Instant::now();
        chart.add(&sweep(number, 8192));
        if number % 20 == 0 {
            chart.draw(&gtk::Snapshot::new());
            slowest = slowest.max(start.elapsed());
            user.turn();
        }
    }
    assert_eq!(chart.with_history(|own| own.sweeps()), MOST_SWEEPS);
    println!("the slowest sweep took {slowest:?}");
    // One arrives each second, and the tests are not optimized.
    assert!(slowest < Duration::from_millis(700), "{slowest:?}");
}
