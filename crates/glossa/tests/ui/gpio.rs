// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! CU-05: buttons, relays and analog inputs.

use adw::prelude::*;
use interpres::sim::{AdcInput, GpioChip, I2cBus, adapters};
use interpres_testing::Answer;

use crate::{
    Case, ENGLISH,
    stage::{Equipment, User},
};

pub const CASES: &[Case] = &[
    ("gpio_shows_what_the_daemon_knows", ENGLISH, states),
    ("gpio_outputs_are_deliberate", ENGLISH, outputs),
    ("gpio_failed_release_is_not_hidden", ENGLISH, stuck),
    ("gpio_changes_are_logged", ENGLISH, watch),
    ("adc_explains_its_volts", ENGLISH, adc),
];

fn open(bus: &str) -> (Equipment, GpioChip, AdcInput, User) {
    let mut equipment = Equipment::new();
    equipment.sysfs.plug_mcp2221("1-2", None, 10);
    let (chip, input) = (GpioChip::new(4), AdcInput::default());
    input.set(0, 731, Some(2.0));
    equipment.start("", adapters(&I2cBus::new(), &chip, &input));
    let user = User::start(&equipment, 360);
    user.press(bus);
    (equipment, chip, input, user)
}

fn states() {
    let (mut equipment, chip, _, user) = open("GPIO");
    user.expect("Input, low");
    chip.drive(1, true);
    chip.set_other_function(3);
    user.press("Read again");
    user.expect("Input, high");
    user.expect("another function");
    user.expect_usable();
    user.picture("gpio-360");
    equipment.sysfs.unplug("1-2");
    equipment.changed();
    user.expect("State unknown");
    assert!(
        !user.sees("Input, high"),
        "an old level is not the current one"
    );
    equipment.sysfs.plug_mcp2221("1-2", None, 10);
    equipment.changed();
    user.expect("Input, high");
    // The declared voltage was about what was connected before.
    user.expect("Voltage: Unknown");
    equipment.stop();
    user.expect("State unknown");
}

fn outputs() {
    let (equipment, chip, _, user) = open("GPIO");
    user.expect("Input, low");
    // Opening a line changes nothing.
    user.press_nth("Input, low", 0);
    user.expect("Use as an output");
    assert!(chip.outputs().is_empty());
    equipment.polkit.answer(Answer::Decline);
    user.press("High");
    user.press("3.3 V");
    user.expect("Not allowed");
    user.expect("Input, low");
    assert!(chip.outputs().is_empty() && !user.sees("Output, high"));
    equipment.polkit.answer(Answer::Allow);
    user.press("High");
    user.expect("Output, high");
    user.expect("Change the level");
    assert!(!user.sees("Not allowed"));
    user.expect("Active outputs. mcp2221-usb1-2/gpio: 0");
    user.picture("gpio-output-360");
    user.press("Low");
    user.expect("Output, low");
    assert_eq!(chip.outputs(), [0]);

    // The notice goes with the user, even when another bus is opened.
    user.back();
    user.expect("Active outputs. mcp2221-usb1-2/gpio: 0");
    user.picture("gpio-output-home");
    user.press("I2C");
    user.expect("Scan the bus");
    user.expect("Active outputs. mcp2221-usb1-2/gpio: 0");
    assert_eq!(chip.outputs(), [0]);
    user.press("Release all");
    user.expect_gone("Active outputs.");
    assert!(chip.outputs().is_empty());
    // Closing the page also releases them.
    user.back();
    user.press("GPIO");
    user.expect("Input, low");
}

fn stuck() {
    let (mut equipment, chip, _, user) = open("GPIO");
    user.expect("Input, low");
    user.press_nth("Input, low", 2);
    user.press("High");
    user.press("5 V");
    user.expect("Active outputs. mcp2221-usb1-2/gpio: 2");
    chip.fail_release(2);
    user.press("Release all");
    user.expect("The bus or the device failed");
    user.press("Close");
    user.expect("Active outputs. mcp2221-usb1-2/gpio: 2");
    assert_eq!(chip.outputs(), [2]);
    equipment.stop();
    user.expect("these outputs may still be active. mcp2221-usb1-2/gpio: 2");
}

fn watch() {
    let (_equipment, chip, _, user) = open("GPIO");
    user.expect("Input, low");
    user.press_nth("Input, low", 1);
    user.press("Watch");
    user.expect("Reading line 1 every 50 ms. Shorter changes are lost.");
    user.expect("Line 1: low");
    chip.drive(1, true);
    user.expect("Line 1: high");
    user.expect("Input, high");
    user.picture("gpio-watch");
    user.press("Watch");
    user.rest();
    chip.drive(1, false);
    user.rest();
    let levels = user
        .texts()
        .iter()
        .filter(|t| t.contains("Line 1: low"))
        .count();
    assert_eq!(levels, 1, "it stopped");
}

fn adc() {
    let (_equipment, _, input, user) = open("Analog inputs");
    user.expect("Channel 0: 1.462 V");
    user.expect("Raw 731 of 1023");
    assert!(!user.sees("Channel 1"), "the chip has only one");
    user.expect_usable();
    user.picture("adc-360");
    input.set(0, 1023, Some(2.0));
    user.expect("⚠ At the maximum, so the real voltage may be higher.");
    input.set(0, 731, None);
    user.expect("Channel 0: volts unknown");
    user.expect("Measure the supply of the bridge and write it in the settings.");
    user.expect("Reference: the one of the bridge");
    user.open_settings();
    let reference = user.entry("Reference that you measured, in volts");
    reference.set_text("five");
    reference.emit_by_name::<()>("apply", &[]);
    assert!(reference.has_css_class("error"));
    reference.set_text("5,04");
    reference.emit_by_name::<()>("apply", &[]);
    assert!(!reference.has_css_class("error"));
    user.close_settings();
    user.expect("Reference: 5.04 V, measured by you");
    user.expect("Channel 0: 3.598 V");
    user.expect("reference: 5.04 V");
    // Nobody looks, nobody reads.
    user.back();
}
