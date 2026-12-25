// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! CU-03: copying a flash memory, and free SPI transfers.

use std::time::Duration;

use adw::prelude::*;
use interpres::sim::{Accident, Flash, SpiBus};
use interpres_testing::Answer;

use crate::{
    Case, ENGLISH, SPANISH,
    stage::{Equipment, User},
};

pub const CASES: &[Case] = &[
    ("spi_memory_is_copied_and_verified", ENGLISH, verified),
    ("spi_memory_can_be_unknown_or_silent", ENGLISH, unknown),
    ("spi_bad_copies_are_not_hidden", ENGLISH, bad_copies),
    ("spi_copy_can_be_stopped", ENGLISH, stopped),
    ("spi_leaving_ends_the_copy", ENGLISH, leaving),
    ("spi_console_sends_what_it_says", ENGLISH, console),
    ("spi_signals_must_be_measured", ENGLISH, signals),
    ("spi_in_spanish", SPANISH, spanish),
];

const KIB: usize = 1024;

pub fn memory(size: usize) -> Flash {
    Flash {
        identity: [0xef, 0x40, 0x13],
        memory: (0..size).map(|at| (at ^ at >> 8) as u8).collect(),
        parameters: Flash::parameters(size.try_into().expect("it is small"), false),
        ..Flash::default()
    }
}

fn open(spi: &SpiBus, width: i32) -> (Equipment, User) {
    let mut equipment = Equipment::new();
    equipment.sysfs.plug_spi("1-5", Some("0001"), 0, 1);
    equipment.start("", spi.adapters());
    let user = User::start(&equipment, width);
    user.press("SPI");
    (equipment, user)
}

/// Identifies the memory of a page that was just opened.
fn identify(user: &User) {
    user.press("Identify the memory");
    user.press("3.3 V");
    user.expect("JEDEC ID");
}

fn verified() {
    let spi = SpiBus::memory(memory(200 * KIB));
    let (equipment, user) = open(&spi, 360);
    assert!(!user.button("Copy the memory").is_sensitive());
    user.expect("Turn the equipment off");
    user.expect_usable();
    user.picture("spi-prepare-360");
    // Nothing is sent without the voltage.
    user.press("Identify the memory");
    user.expect("Measure it before you choose.");
    user.press("Cancel");
    user.rest();
    assert!(spi.log().is_empty());
    assert!(!user.button("Copy the memory").is_sensitive());

    identify(&user);
    user.expect("Winbond");
    user.expect("200 KiB, the memory says it");
    user.expect("EF 40 13");
    user.picture("spi-identified-360");
    user.press("Copy the memory");
    user.expect("Verified copy");
    user.expect("memoria-1.bin");
    user.expect("SHA-256");
    user.expect_usable();
    user.picture("spi-verified-360");
    assert!(user.button("Copy the memory").is_sensitive());
    assert_eq!(equipment.polkit.confirmations().len(), 1);
    // Only commands that read, and nothing on the page that does another thing.
    for entry in spi.log() {
        let command = entry.split(['[', ',', ']']).nth(1).expect("a command");
        assert!(["9f", "5a", "05", "03"].contains(&command), "{entry}");
    }
    for word in ["rase", "rogram the"] {
        let texts = user.texts();
        assert!(!texts.iter().any(|text| text.contains(word)), "{texts:?}");
    }
}

fn unknown() {
    let spi = SpiBus::flash([0x12, 0x34, 0x56], &[7; 64 * KIB]);
    let (_equipment, user) = open(&spi, 360);
    identify(&user);
    user.expect("Not known. Choose the one of its datasheet, below.");
    assert!(!user.button("Copy the memory").is_sensitive());
    let widgets = user.widgets();
    let mut rows = widgets
        .iter()
        .filter_map(|w| w.downcast_ref::<adw::ComboRow>());
    let row = rows.find(|row| row.title() == "Capacity in the datasheet");
    let row = row.expect("it can be chosen");
    // The first one is 64 KiB.
    row.set_selected(1);
    user.rest();
    user.expect_usable();
    user.picture("spi-unknown-360");
    user.press("Copy the memory");
    user.expect("You chose 64 KiB. If the memory has another capacity, the copy is wrong.");

    let (_equipment, user) = open(&SpiBus::default(), 360);
    user.press("Identify the memory");
    user.press("3.3 V");
    user.expect("No response observed");
    user.expect("that pin 1 is where it must be");
    assert!(!user.button("Copy the memory").is_sensitive());
    user.expect_no_overflow();
    user.picture("spi-silent-360");
}

fn bad_copies() {
    let mut unstable = memory(200 * KIB);
    unstable.unstable = Some(0x1_2345);
    let (_equipment, user) = open(&SpiBus::memory(unstable), 360);
    identify(&user);
    user.press("Copy the memory");
    user.expect("UNRELIABLE copy");
    // Nobody has to look for it.
    let widgets = user.widgets();
    let row = widgets
        .iter()
        .filter_map(|w| w.downcast_ref::<adw::ActionRow>());
    let row = row.rev().find(|row| row.title() == "UNRELIABLE copy");
    let row = row.expect("it is a row").clone();
    user.until("it is inside the window", |user| {
        let area = row.compute_bounds(&user.window).expect("it is inside");
        area.y() > 0.0 && area.y() + area.height() < user.window.height() as f32
    });
    user.expect("different in 1 bytes, from address 12345 on");
    assert!(!user.sees("Verified copy"));
    user.picture("spi-unreliable-360");
    // It can be repeated in the same session.
    user.press("Copy the memory");
    user.expect("memoria-2.bin");

    let spi = SpiBus::memory(memory(256 * KIB));
    let (_equipment, user) = open(&spi, 1200);
    identify(&user);
    spi.after(30, Accident::Lifted);
    user.press("Copy the memory");
    user.expect("PARTIAL copy");
    user.expect("of 262144 bytes are in the file");
    user.picture("spi-partial-1200");
}

fn stopped() {
    let spi = SpiBus::memory(memory(1024 * KIB));
    let (_equipment, user) = open(&spi, 360);
    identify(&user);
    spi.after(40, Accident::Slow(Duration::from_millis(20)));
    user.press("Copy the memory");
    user.expect("Reading: ");
    user.expect("of 1048576 bytes");
    assert!(!user.button("Identify the memory").is_sensitive());
    assert!(!user.button("Copy the memory").is_sensitive());
    user.expect_usable();
    user.press("Stop the copy");
    user.expect("PARTIAL copy");
    user.expect_gone("Reading: ");
    assert!(user.button("Copy the memory").is_sensitive());
}

fn leaving() {
    let spi = SpiBus::memory(memory(1024 * KIB));
    let (_equipment, user) = open(&spi, 360);
    identify(&user);
    spi.after(40, Accident::Slow(Duration::from_millis(40)));
    user.press("Copy the memory");
    user.expect("Reading: ");
    // Going back only hides it.
    user.back();
    user.press("SPI");
    user.expect("Reading: ");
    user.back();
    user.press("Sessions");
    let reads = spi.log().len();
    assert!(reads < 300, "it was still copying: {reads}");
    user.until("nothing is read any more", |user| {
        let before = spi.log().len();
        user.wait(Duration::from_millis(300));
        spi.log().len() == before
    });
    user.back();
    user.press("SPI");
    identify(&user);
}

fn console() {
    let spi = SpiBus::memory(memory(64 * KIB));
    let (equipment, user) = open(&spi, 360);
    user.press("Console");
    let send = "Bytes to send, hexadecimal";
    user.entry(send).set_text("9F");
    let more = user.entry("Then read, how many bytes, optional");
    more.set_text("3");
    user.expect("Send 9F in mode 0, then read bytes: 3");
    user.expect("spi transfer simulated-0001/spi 0x9f --read 3");
    // It can be an order to write, so it never looks like a reading.
    let button = user.button("Send to the chip");
    assert!(button.has_css_class("destructive-action"));
    user.expect_usable();
    user.picture("spi-console-360");
    equipment.polkit.answer(Answer::Decline);
    user.press("Send to the chip");
    user.press("3.3 V");
    user.expect("Not allowed");
    assert!(spi.log().is_empty());
    equipment.polkit.answer(Answer::Allow);
    user.press("Send to the chip");
    user.expect("Received: EF 40 13");
    more.set_text("");
    user.press("Send to the chip");
    user.expect("as if nothing had answered");
}

fn signals() {
    let mut equipment = Equipment::new();
    equipment.sysfs.plug_ch341a("1-3", 0);
    let spi = SpiBus::memory(memory(64 * KIB));
    equipment.start("", spi.adapters());
    let user = User::start(&equipment, 360);
    user.press("SPI");
    user.press("Identify the memory");
    user.press("3.3 V");
    user.expect("Did you measure the signals?");
    user.picture("spi-signals-360");
    user.press("Cancel");
    user.rest();
    assert!(spi.log().is_empty());
    user.press("Identify the memory");
    user.press("They are right for the chip");
    user.expect("JEDEC ID");
    // The answer is for this voltage, so the copy does not ask again.
    user.press("Copy the memory");
    user.expect("Verified copy");
}

fn spanish() {
    let spi = SpiBus::memory(memory(64 * KIB));
    let (_equipment, user) = open(&spi, 360);
    user.expect_usable();
    user.press("Identificar la memoria");
    user.press("3.3 V");
    user.press("Copiar la memoria");
    user.expect("Copia verificada");
    user.expect_usable();
    user.picture("spi-es-360");
}
