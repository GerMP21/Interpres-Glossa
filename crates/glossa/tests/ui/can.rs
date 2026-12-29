// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! CU-06: a machine that does not start, only by listening.

use std::{
    fs,
    sync::atomic::{AtomicBool, Ordering::Relaxed},
    thread,
    time::{Duration, Instant},
};

use adw::prelude::*;
use interpres::sim::CanBus;

use crate::{
    Case, ENGLISH, SPANISH,
    stage::{Equipment, User},
};

pub const CASES: &[Case] = &[
    ("can_recorded_machine", ENGLISH, machine),
    ("can_faults_are_not_invented", ENGLISH, faults),
    ("can_mode_loss_stops_the_view", ENGLISH, mode_loss),
    ("can_new_rows_are_in_sight", ENGLISH, in_sight),
    ("can_heavy_traffic", ENGLISH, heavy),
    ("can_in_spanish", SPANISH, spanish),
];

const RECORDING: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/data/machine.log");

fn open(protocol: &str) -> (Equipment, CanBus, User) {
    let mut equipment = Equipment::new();
    equipment.sysfs.plug_can("1-3", Some("0001"), 0);
    let can = CanBus::new();
    equipment.start("can_listen = true", can.adapters());
    let user = User::start(&equipment, 360);
    user.press(protocol);
    (equipment, can, user)
}

/// The frames of the recording, all at once.
fn replay(can: &CanBus) {
    let recording = fs::read_to_string(RECORDING).expect("it exists");
    for line in recording.lines() {
        can.send(line.rsplit(' ').next().expect("it has a frame"));
    }
}

/// Identifiers appear in any order, and the list must not start halfway.
fn in_sight() {
    let (equipment, can, user) = open("CAN, J1939, ISOBUS");
    user.press("Listen");
    user.expect("Listen-only, confirmed · 250 kbit/s");
    user.press("Traffic");
    let position = || {
        let lists = user.widgets();
        let mut lists = lists
            .iter()
            .filter_map(|w| w.downcast_ref::<gtk::ListView>());
        let shown = lists
            .find(|list| list.is_mapped())
            .expect("there is a list");
        gtk::prelude::ScrollableExt::vadjustment(shown).expect("it scrolls")
    };
    for group in (0..6_u32).rev() {
        for id in 0..8 {
            can.send(&format!("{:08X}#00", (group << 8) | id));
        }
        user.expect(&format!("Frames: {}", (6 - group) * 8));
        user.rest();
        assert!(position().value() < 1.0, "the first row is in sight");
    }

    // Whoever scrolled is reading something.
    position().set_value(300.0);
    user.rest();
    can.send("1FFFFFFF#00");
    user.expect("Frames: 49");
    user.rest();
    assert!(position().value() > 1.0, "the list does not jump");
    drop(equipment);
}

fn machine() {
    let (equipment, can, user) = open("CAN, J1939, ISOBUS");
    user.expect("Use an adapter with galvanic isolation");
    user.expect_usable();
    user.picture("can-start-360");
    assert!(!can.is_up(), "nothing is opened before the reminder");
    user.press("Listen");
    user.expect("Listen-only, confirmed · 250 kbit/s");
    user.expect("No traffic. Check the wiring, the speed");
    replay(&can);
    // The four states of a value.
    user.expect("Engine oil pressure");
    user.expect("60 kPa");
    user.expect("not available");
    user.expect("Frames: 150 · Lost: 0 · Errors: 0");
    user.expect_usable();
    user.picture("can-summary-360");

    for tab in ["Faults", "Devices", "Traffic"] {
        user.press(tab);
        user.expect("Listen-only, confirmed · 250 kbit/s");
        user.expect("Lost: 0");
        user.expect_usable();
        user.picture(&format!("can-{}-360", tab.to_lowercase()));
    }
    let lists = user.widgets();
    let list = lists.iter().find_map(|w| w.downcast_ref::<gtk::ListView>());
    // The keyboard went to the last row, and not all of them fit.
    let position = list.and_then(|list| list.vadjustment());
    position.expect("it scrolls").set_value(0.0);
    user.expect("0CF00400");
    let rows = list.and_then(gtk::ListView::model).expect("there are rows");
    rows.select_item(0, true);
    user.expect("As J1939: PGN 61444, from 00 to everybody, priority 3");
    let entries = user.widgets();
    let filter = entries
        .iter()
        .find_map(|w| w.downcast_ref::<gtk::SearchEntry>())
        .expect("there is a filter");
    filter.set_text("feef");
    user.expect_gone("0CF00400");
    user.expect("18FEEF00");
    filter.set_text("");
    user.press("In order");
    user.expect("150 rows");
    user.press("Devices");
    user.expect("engine, agriculture and forestry, manufacturer 341, serial 7");
    user.expect("26 asked 80 for PGN 65253");
    user.expect("No response observed.");
    assert!(can.log().iter().all(|request| {
        ["state", "up", "down", "receive"].contains(&request.as_str())
            || request.starts_with("configure")
    }));
    drop(equipment);
}

fn faults() {
    let (_equipment, can, user) = open("CAN, J1939, ISOBUS");
    user.press("Listen");
    user.expect("Listen-only, confirmed");
    user.press("Faults");
    user.expect("No device has reported whether it has faults");
    can.send("18FECA00#00FF00000000FFFF");
    user.expect("No active faults observed in");
    user.expect("Lost frames: 0.");
    can.lose(4);
    can.send("123#00");
    user.expect("Lost frames: 4.");

    // Three codes in two packets: nothing is shown before the last one.
    can.send("18ECFF00#200E0002FFCAFE00");
    can.send("18EBFF00#01041F6E0000036E");
    user.rest();
    assert!(!user.sees("SPN 110"));
    can.send("18EBFF00#020004024006FFFF");
    user.expect("Active faults observed: 3");
    user.expect("Engine coolant temperature");
    user.expect("SPN 110 · FMI 0");
    user.expect("above normal (most severe) · times: 3");
    user.expect("amber warning ON");
    user.expect_usable();
    user.picture("can-faults-long-360");

    // Then one that does not arrive whole.
    can.send("18ECFF00#200E0002FFCAFE00");
    can.send("18EBFF00#020004024006FFFF");
    user.expect("Missing packets: 1 of 2.");
    assert!(user.sees("SPN 110 · FMI 0"), "what was heard stays");

    user.press("Summary");
    can.send("18FF1200#0102030405060708");
    user.expect("PGN 65298");
    user.expect("unknown");
    user.expect("01 02 03 04 05 06 07 08");
}

fn mode_loss() {
    let (_equipment, can, user) = open("CAN, J1939, ISOBUS");
    can.announce(None);
    user.press("Listen");
    user.expect("Use an adapter with galvanic isolation");
    user.expect("Technical details");
    assert!(!user.sees("Listen-only, confirmed"));
    can.announce(Some(true));
    user.press("Listen");
    user.expect("Listen-only, confirmed");
    can.send("18FEEF00#FFFFFF64FFFFFFFF");
    user.expect("400 kPa");
    // Another program changes the controller.
    can.leave_up_in_normal_mode();
    user.expect("Not listening. The capture closed");
    user.expect_gone("Listen-only, confirmed");
    user.expect("400 kPa");
    user.expect_usable();
    user.picture("can-mode-loss-360");
    can.leave_up_in_normal_mode();
    let before = user.texts();
    user.rest();
    assert_eq!(user.texts(), before, "nothing moves any more");
    user.press("Stop listening");
    user.expect("Use an adapter with galvanic isolation");
}

/// More than a bus of 1 Mbit/s with short frames.
fn heavy() {
    let (_equipment, can, user) = open("CAN, J1939, ISOBUS");
    user.press("Listen");
    user.press("Traffic");
    let stop = AtomicBool::new(false);
    /// Also after a failure, or the test would never end.
    struct Stop<'a>(&'a AtomicBool);
    impl Drop for Stop<'_> {
        fn drop(&mut self) {
            self.0.store(true, Relaxed);
        }
    }
    thread::scope(|scope| {
        scope.spawn(|| {
            let start = Instant::now();
            let mut sent = 0_u64;
            while !stop.load(Relaxed) {
                while start.elapsed().as_micros() as u64 / 100 > sent {
                    can.send(&format!("{:08X}#{sent:016X}", 0x0cf0_0400 + sent % 200));
                    sent += 1;
                }
                thread::sleep(Duration::from_millis(1));
            }
        });
        let _stop = Stop(&stop);
        user.until("frames arrive", |user| user.sees("× "));
        user.rest();
        let clock = user.window.frame_clock().expect("it is shown");
        let mut turns = Vec::new();
        let (start, first) = (Instant::now(), clock.frame_counter());
        while start.elapsed() < Duration::from_secs(4) {
            let turn = Instant::now();
            user.turn();
            turns.push(turn.elapsed());
        }
        let frames = clock.frame_counter() - first;
        turns.sort();
        let longest = turns[turns.len() - 1];
        println!(
            "{frames} frames in 4 s, longest turn {} ms",
            longest.as_millis()
        );
        // There are ten updates per second, but fewer if the computer is busy with
        // something else. Nobody must notice a stop.
        assert!(frames >= 12, "{frames}");
        assert!(longest < Duration::from_millis(500), "{longest:?}");
        assert!(user.sees("Lost: "));
        user.picture("can-heavy-360");
    });
}

fn spanish() {
    let (_equipment, can, user) = open("CAN, J1939, ISOBUS");
    user.expect("Usar un adaptador con aislación galvánica");
    user.expect_usable();
    user.press("Escuchar");
    replay(&can);
    user.expect("Presión de aceite del motor");
    user.expect("Solo escucha, confirmada · 250 kbit/s");
    user.expect_usable();
    user.picture("can-es-360");
    can.send("18FECA00#04FF6E000003FFFF");
    user.press("Fallas");
    user.expect("Fallas activas observadas: 1");
    user.expect("Temperatura del refrigerante del motor");
    user.expect("por encima de lo normal (lo más grave)");
    user.expect_usable();
    user.picture("can-es-faults-360");
}
