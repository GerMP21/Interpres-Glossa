// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! DS18B20 thermometers on the 1-Wire bus of a Raspberry Pi Pico.

use std::sync::Arc;

use adw::prelude::*;
use interpres::sim::{I2cBus, OneWireLine};
use interpres_testing::Answer;

use crate::{
    Case, ENGLISH, SPANISH,
    stage::{Equipment, User},
};

pub const CASES: &[Case] = &[
    (
        "onewire_measures_and_keeps_the_old_value",
        ENGLISH,
        thermometers,
    ),
    ("onewire_says_who_turns_it_on", ENGLISH, off),
    ("onewire_says_who_turns_it_on_in_spanish", SPANISH, spanish),
];

const COLD: [u8; 8] = [0x28, 0xff, 0x64, 0x01, 0x02, 0x03, 0x04, 0xb2];

fn open(line: &OneWireLine) -> (Equipment, User) {
    let mut equipment = Equipment::new();
    equipment.sysfs.plug_pico("1-2", "0015", 0);
    let drivers = ["pico-i2c", "dln2-spi", "pico-gpio", "pico-adc"];
    equipment.sysfs.load_pico("1-2", drivers, 9);
    equipment.sysfs.pico_onewire("1-2", Some(1));
    let line = line.clone();
    let mut adapters = I2cBus::new().adapters();
    adapters.onewire = Arc::new(move |_| Box::new(line.clone()));
    equipment.start("pico = true", adapters);
    let user = User::start(&equipment, 360);
    user.press("1-Wire");
    (equipment, user)
}

fn thermometers() {
    let line = OneWireLine::default();
    let (equipment, user) = open(&line);
    user.until("the bus is known", |user| {
        user.button("Look for devices").is_sensitive()
    });
    assert!(line.log().is_empty(), "opening it sends nothing");

    equipment.polkit.answer(Answer::Decline);
    user.press("Look for devices");
    user.press("3.3 V");
    user.expect("Not allowed");
    assert!(line.log().is_empty());
    equipment.polkit.answer(Answer::Allow);
    user.press("Look for devices");
    user.expect("No response observed. Check the resistor");

    line.thermometer(COLD, -162);
    user.press("Look for devices");
    user.expect("28-0403020164ff");
    user.expect("DS18B20");
    user.press("Measure");
    user.expect("-10.1250 °C");
    user.expect("Measured at ");
    user.expect("with 12 bits");
    user.expect_usable();
    user.expect_no_overflow();
    user.picture("onewire-360");

    // The old value stays with its time, next to the failure.
    line.leave_after(0);
    user.press("Measure");
    user.expect("There was no measurement at ");
    assert!(user.sees("-10.1250 °C") && user.sees("Measured at "));
    user.expect("No response observed");

    let line = &line;
    line.thermometer(COLD, 85 * 16);
    line.leave_after(9);
    user.press("Measure");
    user.expect("85.0000 °C");
    user.expect("It may not be the temperature");
    assert!(!user.sees("There was no measurement at "));
}

fn turned_off(user: &User, search: &str, who: &str, pin: &str) {
    user.expect(who);
    user.expect(pin);
    user.expect("echo 1 | sudo tee /sys/simulated/onewire");
    assert!(!user.button(search).is_sensitive());
    user.expect_usable();
    user.expect_no_overflow();
}

fn off() {
    let line = OneWireLine::default();
    line.turn(false);
    let (_equipment, user) = open(&line);
    turned_off(
        &user,
        "Look for devices",
        "The administrator of the computer can turn it on",
        "its pin stops being GPIO",
    );
    user.picture("onewire-off-360");
}

fn spanish() {
    let line = OneWireLine::default();
    line.turn(false);
    let (_equipment, user) = open(&line);
    turned_off(
        &user,
        "Buscar dispositivos",
        "El administrador de la computadora",
        "su pin deja de ser GPIO",
    );
}
