// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! CU-02: finding a sensor, reading its registers and its values, and writing.

use adw::prelude::*;
use interpres::sim::I2cBus;
use interpres_testing::Answer;

use crate::{
    Case, ENGLISH, SPANISH,
    stage::{Equipment, User},
};

pub const CASES: &[Case] = &[
    ("i2c_map_shows_each_address", ENGLISH, map),
    ("i2c_registers_are_read_and_written", ENGLISH, registers),
    ("i2c_memory_needs_its_own_answer", ENGLISH, memory),
    ("i2c_chip_values_have_units", ENGLISH, chip),
    ("i2c_chips_without_an_identifier", ENGLISH, unconfirmed),
    ("i2c_history_only_fills_the_form", ENGLISH, history),
    ("i2c_settings_say_the_limits", ENGLISH, settings),
    ("i2c_in_spanish", SPANISH, spanish),
];

/// The example of the datasheet, in a chip that is asleep.
fn add_bme280(i2c: &I2cBus) {
    let calibration = [
        0x70, 0x6b, 0x43, 0x67, 0x18, 0xfc, 0x7d, 0x8e, 0x43, 0xd6, 0xd0, 0x0b, 0x27, 0x0b, 0x8c,
        0x00, 0xf9, 0xff, 0x8c, 0x3c, 0xf8, 0xc6, 0x70, 0x17, 0x00, 0x4b,
    ];
    i2c.add(
        0x76,
        &[
            (0xd0, &[0x60]),
            (0x88, &calibration),
            (0xe1, &[0x72, 0x01, 0x00, 0x13, 0x29, 0x03, 0x1e]),
            (0xf7, &[0x65, 0x5a, 0xc0, 0x7e, 0xed, 0x00, 0x6d, 0x60]),
        ],
    );
}

fn open(width: i32) -> (Equipment, I2cBus, User) {
    let mut equipment = Equipment::new();
    equipment.sysfs.plug_mcp2221("1-2", None, 10);
    let i2c = equipment.start_simple();
    add_bme280(&i2c);
    let user = User::start(&equipment, width);
    user.press("I2C");
    (equipment, i2c, user)
}

fn map() {
    let (mut equipment, i2c, user) = open(360);
    i2c.add(0x50, &[]);
    i2c.set_used_by_kernel(0x68);
    user.press("Scan the bus");
    user.expect("Present: 2. Errors: 0. Not scanned: 0.");
    for text in ["76\n●", "50\n●", "68\nK", "20\n–"] {
        user.expect(text);
    }
    user.expect_usable();
    user.picture("i2c-map-360");
    user.press("Only the present ones");
    user.expect_gone("20\n–");
    // An address of the map goes to the form.
    user.press("76\n●");
    user.expect("Address 76, register none, read bytes: 1");
    user.press("Only the present ones");

    i2c.fail_with(Some(rustix::io::Errno::IO));
    user.press("Scan the bus");
    user.until("errors are shown", |user| {
        user.sees("!") || user.sees("Technical details")
    });
    user.picture("i2c-map-errors");
    i2c.fail_with(None);
    equipment.stop();
    user.expect("There is no connection with Interpres. Trying again…");
    user.press("Scan the bus");
    user.expect("Technical details");
}

fn registers() {
    let (equipment, i2c, user) = open(360);
    assert!(!user.button("Read from the device").is_sensitive());
    user.entry("Address, hexadecimal").set_text("A0");
    user.expect("The address has 7 bits");
    assert!(!user.button("Read from the device").is_sensitive());
    user.picture("i2c-wrong-address");
    // Only with the keypad of the screen.
    user.entry("Address, hexadecimal").set_text("");
    user.entry("Address, hexadecimal").grab_focus();
    for key in ["7", "6", "⇥", "D", "0"] {
        user.press(key);
    }
    user.expect("Address 76, register D0, read bytes: 1");
    user.press("Read from the device");
    user.expect("Read from 76, register D0: 60");
    user.picture("i2c-read-360");

    user.press("Write");
    user.entry("Register, hexadecimal, optional").set_text("F4");
    user.entry("Bytes to write, hexadecimal").set_text("27");
    user.expect("Address 76, register F4, write 27");
    let write = user.button("Write to the device");
    assert!(write.has_css_class("destructive-action"));
    user.picture("i2c-write-360");
    let before = i2c.log();
    user.press("Write to the device");
    // The voltage first, and nothing without it.
    user.expect("Measure it before you choose.");
    user.press("Cancel");
    user.rest();
    assert_eq!(i2c.log(), before);
    assert!(equipment.polkit.confirmations().is_empty());

    equipment.polkit.answer(Answer::Decline);
    user.press("Write to the device");
    user.press("3.3 V");
    user.expect("Not allowed");
    assert_eq!(i2c.log(), before);
    equipment.polkit.answer(Answer::Allow);
    user.press("Write to the device");
    user.expect("Written to 76, register F4: 27.");
    assert!(!user.sees("Technical details"));
    let log = i2c.log();
    assert_eq!(log.len(), before.len() + 1, "{log:?}");
    assert_eq!(equipment.polkit.confirmations().len(), 2);
}

fn history() {
    let (_equipment, i2c, user) = open(360);
    assert!(!user.sees("History"));
    user.entry("Address, hexadecimal").set_text("20");
    user.press("Read from the device");
    user.expect("History");
    user.entry("Address, hexadecimal").set_text("76");
    user.entry("Register, hexadecimal, optional").set_text("D0");
    user.press("Read from the device");
    user.expect("Read from 76, register D0: 60");
    let rows = |user: &User| -> Vec<(String, String)> {
        let widgets = user.widgets();
        let rows = widgets
            .iter()
            .filter_map(|w| w.downcast_ref::<adw::ActionRow>());
        rows.filter(|row| row.title().starts_with("Address "))
            .map(|row| {
                (
                    row.title().into(),
                    row.subtitle().unwrap_or_default().into(),
                )
            })
            .collect()
    };
    let done = rows(&user);
    assert_eq!(done.len(), 2, "{done:?}");
    assert_eq!(done[0].0, "Address 76, register D0, read bytes: 1");
    assert!(
        done[0].1.ends_with("Read from 76, register D0: 60"),
        "{done:?}"
    );
    assert_eq!(done[1].0, "Address 20, register none, read bytes: 1");
    assert!(done[1].1.contains("No response"), "{done:?}");
    user.expect_usable();
    user.picture("i2c-history-360");

    // A write that was not done is not in it, and one that was not allowed is.
    user.press("Write");
    user.entry("Register, hexadecimal, optional").set_text("F4");
    user.entry("Bytes to write, hexadecimal").set_text("27");
    user.press("Write to the device");
    user.press("Cancel");
    assert_eq!(rows(&user).len(), 2);
    user.press("Write to the device");
    user.press("3.3 V");
    user.expect("Written to 76, register F4: 27.");
    // The history changes a moment after the answer.
    user.until("the write is in the history", |user| {
        rows(user)[0].0 == "Address 76, register F4, write 27"
    });

    // Choosing one only fills the form.
    let log = i2c.log();
    user.press("Address 20, register none, read bytes: 1");
    assert_eq!(user.entry("Address, hexadecimal").text(), "20");
    assert_eq!(user.entry("Register, hexadecimal, optional").text(), "");
    assert!(user.button("Read from the device").is_sensitive());
    user.press("Address 76, register F4, write 27");
    assert_eq!(user.entry("Bytes to write, hexadecimal").text(), "27");
    user.wait(std::time::Duration::from_millis(200));
    assert_eq!(i2c.log(), log, "nothing was sent");
    assert_eq!(rows(&user).len(), 3);

    // Only the last hundred stay.
    user.press("Address 76, register D0, read bytes: 1");
    for n in 0..100 {
        let read = user.button("Read from the device");
        user.until("it can be read", |_| read.is_sensitive());
        read.emit_clicked();
        user.until("it is done", |user| {
            read.is_sensitive() && rows(user).len() == (4 + n).min(100)
        });
    }
    assert!(!rows(&user).iter().any(|row| row.0.contains("write")));
    user.expect("Save as a script…");
}

fn settings() {
    let (_equipment, _i2c, user) = open(360);
    user.expect("Voltage: Unknown · 400 kHz");
    user.open_settings();
    user.expect("i2c clock");
    user.expect("i2c longest write before a read");
    user.expect_usable();
    user.picture("i2c-settings-360");
    user.resize(1200);
    user.expect("i2c longest write before a read");
    user.expect("Scan the bus");
}

fn memory() {
    let (_equipment, i2c, user) = open(1200);
    i2c.add(0x50, &[(0x0010, &[1, 2, 3])]);
    user.press("Write");
    user.entry("Address, hexadecimal").set_text("50");
    user.entry("Register, hexadecimal, optional").set_text("10");
    user.entry("Bytes to write, hexadecimal").set_text("AA BB");
    user.press("Write to the device");
    user.press("5 V");
    user.expect("Memories usually have this address.");
    let before = i2c.log();
    user.press("Cancel");
    user.rest();
    assert_eq!(i2c.log(), before);
    user.press("Write to the device");
    user.press("Write anyway");
    user.expect("Written to 50, register 10: AA BB.");
    assert_eq!(i2c.log().len(), before.len() + 1);
}

fn chip() {
    let (_equipment, i2c, user) = open(360);
    user.press("Read values");
    user.expect("Choose the address of the chip first");
    user.entry("Address, hexadecimal").set_text("76");
    user.press("Read values");
    user.expect("The chip is asleep");
    let before = i2c.log();
    user.press("Write and measure");
    user.press("3.3 V");
    user.expect("Temperature: 25.08 °C");
    user.expect("Humidity:");
    user.expect("Pressure:");
    assert_ne!(i2c.log(), before);
    user.press("Temperature: 25.08 °C");
    // The bytes that give the value.
    user.expect("F7: 65 5A C0 7E ED 00 6D 60");
    user.picture("i2c-bme280");
}

/// The ones that a current and a voltage need.
pub fn add_words(i2c: &I2cBus) {
    i2c.add_words(0x40, &[(0, 0x399f), (1, 1000), (2, 1500 << 3 | 2)], false);
    i2c.add_words(0x48, &[(0, 0x2ee0), (1, 0x8583)], true);
}

fn unconfirmed() {
    let (equipment, i2c, user) = open(360);
    add_words(&i2c);
    user.entry("Address, hexadecimal").set_text("40");
    // In the order of the profiles: the first one is the BME280.
    user.press("INA219");
    user.expect("it is not assumed");
    user.entry("Shunt resistor, Ω").set_text("0");
    user.press_nth("Read values", 1);
    user.expect("Shunt resistor must be a number from 0.0001 to 1000 Ω.");
    assert!(i2c.log().is_empty());
    user.entry("Shunt resistor, Ω").set_text("");
    user.press_nth("Read values", 1);
    user.expect("Supply voltage: 6.000 V");
    user.expect("Current: Not measured");
    user.expect("it needs the shunt resistor");
    user.expect("The chip is not confirmed");
    user.expect("because it has no identifier");
    user.entry("Shunt resistor, Ω").set_text("0,1");
    user.press_nth("Read values", 1);
    user.expect("Current: 100.00 mA");
    user.expect("Chosen by the user: Shunt resistor 0.1 Ω.");
    user.expect("i2c profile mcp2221-usb1-2/i2c 0x40 ina219 --set shunt=0.1");
    assert!(equipment.polkit.confirmations().is_empty(), "it only reads");
    user.expect_usable();
    user.picture("i2c-ina219-360");
    user.press("INA219");

    user.entry("Address, hexadecimal").set_text("48");
    user.press("ADS1115");
    user.expect("No input can be over the supply of the chip plus 0.3 V");
    let before = i2c.log();
    user.press_nth("Read values", 2);
    user.expect("Write to the chip?");
    user.expect("Writing 01 C3 83 to 48 measures one input once");
    user.press("Cancel");
    user.rest();
    assert_eq!(i2c.log(), before);
    user.press_nth("Read values", 2);
    user.press("Write and measure");
    user.press("3.3 V");
    user.expect("Voltage: 1.5000 V");
    user.expect("Chosen by the user: Input 0, Range 4.096 V.");
    user.expect("Save as a script…");
}

fn spanish() {
    let (_equipment, i2c, user) = open(360);
    user.press("Escribir");
    user.expect("Bytes a escribir, hexadecimal");
    user.expect_usable();
    user.picture("i2c-es-360");
    add_words(&i2c);
    user.entry("Dirección, hexadecimal").set_text("40");
    user.press_nth("Leer valores", 1);
    user.expect("El chip no está confirmado");
    user.expect("porque no tiene identificador");
    user.expect("Corriente: Sin medir");
    user.expect("necesita la resistencia shunt");
}
