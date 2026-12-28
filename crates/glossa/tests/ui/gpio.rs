// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! CU-05: buttons, relays and analog inputs.

use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

use adw::prelude::*;
use interpres::sim::{AdcInput, GpioChip, I2cBus, adapters};
use interpres_testing::Answer;

use crate::{
    Case, ENGLISH, SPANISH,
    stage::{Equipment, User},
};

pub const CASES: &[Case] = &[
    ("gpio_shows_what_the_daemon_knows", ENGLISH, states),
    ("gpio_outputs_are_deliberate", ENGLISH, outputs),
    ("gpio_failed_release_is_not_hidden", ENGLISH, stuck),
    ("gpio_changes_are_logged", ENGLISH, watch),
    ("gpio_edges_show_every_loss", ENGLISH, edges),
    (
        "gpio_edges_show_every_loss_in_spanish",
        SPANISH,
        spanish_edges,
    ),
    ("gpio_edges_do_not_slow_the_window", ENGLISH, many_edges),
    ("adc_explains_its_volts", ENGLISH, adc),
    (
        "adc_shows_the_channels_of_the_bridge",
        ENGLISH,
        other_bridge,
    ),
    (
        "adc_translates_the_note_of_the_bridge",
        SPANISH,
        spanish_adc,
    ),
    ("gpio_does_not_offer_kept_lines", ENGLISH, kept),
    ("adc_measures_a_loop", ENGLISH, current_loop),
    ("adc_measures_a_loop_in_spanish", SPANISH, spanish_loop),
    ("i2c_measures_a_loop", ENGLISH, ads1115_loop),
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

fn open_pico(width: i32) -> (Equipment, GpioChip, User) {
    let mut equipment = Equipment::new();
    equipment.sysfs.plug_pico("1-2", "0015", 0);
    let drivers = ["pico-i2c", "dln2-spi", "pico-gpio", "pico-adc"];
    equipment.sysfs.load_pico("1-2", drivers, 9);
    equipment.sysfs.pico_edges("1-2", 0);
    let chip = GpioChip::new(29);
    let all = adapters(&I2cBus::new(), &chip, &AdcInput::default());
    equipment.start("pico = true", all);
    let user = User::start(&equipment, width);
    user.press("GPIO");
    (equipment, chip, user)
}

fn edges() {
    let (equipment, chip, user) = open_pico(360);
    user.expect("Chosen lines");
    user.expect("None. Open a line above and choose it.");
    assert!(!user.button("Watch the edges").is_sensitive());
    user.press_nth("Input, low", 0);
    // There is no periodic reading where every edge is announced.
    assert!(!user.sees("Changes"));
    user.press("Watch its edges");
    user.expect_gone("None. Open a line above and choose it.");
    user.press("Watch the edges");
    user.expect("Edges: 0");
    user.expect("If the board lost the last ones, it did not say so.");
    user.until("it watches", |_| chip.is_watched());
    chip.drive(2, true);
    chip.drive(2, false);
    user.expect("Line 2: rising");
    user.expect("Line 2: falling");
    user.expect("Edges: 2");
    assert!(!user.sees("⚠"));
    chip.drop_edges(2, 20);
    equipment.sysfs.pico_edges("1-2", 3);
    chip.drive(2, true);
    user.expect("Linux lost 20 edges of line 2 here.");
    user.expect("The bridge lost some edges. How many, and of which line, is not known.");
    user.expect("Edges: 3 · ⚠ lost by Linux: 20 · ⚠ times that the bridge lost some: 3");
    user.expect_usable();
    user.picture("gpio-edges-360");
    user.resize(1200);
    user.picture("gpio-edges-1200");
    user.press("Stop watching");
    user.expect("Reception ended: stopped");
    user.until("it stops", |_| !chip.is_watched());
    // The total stays, and it can start again.
    assert!(user.sees("lost by Linux: 20"));
    user.expect("Watch the edges");
}

fn spanish_edges() {
    let (equipment, chip, user) = open_pico(360);
    user.press_nth("Entrada, nivel bajo", 0);
    user.press("Observar sus flancos");
    user.press("Observar los flancos");
    user.until("it watches", |_| chip.is_watched());
    chip.drop_edges(2, 20);
    equipment.sysfs.pico_edges("1-2", 3);
    chip.drive(2, true);
    user.expect("Flancos: 1 · ⚠ perdidos por Linux: 20 · ⚠ veces que el puente perdió algunos: 3");
    user.expect("Línea 2: subida");
    user.expect_usable();
    user.picture("gpio-flancos-360");
    user.resize(1200);
    user.picture("gpio-flancos-1200");
}

/// 1,000 edges per second for some seconds, while the window is drawn.
fn many_edges() {
    let (_equipment, chip, user) = open_pico(1200);
    user.press_nth("Input, low", 0);
    user.press("Watch its edges");
    user.press("Watch the edges");
    user.until("it watches", |_| chip.is_watched());
    const TOTAL: u64 = 3000;
    let line = chip.clone();
    let source = std::thread::spawn(move || {
        let start = Instant::now();
        for number in 0..TOTAL {
            while start.elapsed() < Duration::from_millis(number) {
                std::thread::sleep(Duration::from_micros(200));
            }
            line.drive(2, number % 2 == 0);
        }
    });
    let frames = Rc::<Cell<u32>>::default();
    let counted = Rc::clone(&frames);
    let clock = user.widgets()[0].frame_clock().expect("it is visible");
    clock.connect_after_paint(move |_| counted.set(counted.get() + 1));
    let start = Instant::now();
    while !source.is_finished() {
        user.wait(Duration::from_millis(50));
    }
    let rate = f64::from(frames.get()) / start.elapsed().as_secs_f64();
    source.join().expect("it ends");
    user.expect(&format!("Edges: {TOTAL}"));
    assert!(!user.sees("⚠"), "nothing is lost at this speed");
    println!("{rate:.0} frames per second");
    // A busy computer must not fail this one. `log_is_smooth` measures the list.
    assert!(rate > 5.0, "{rate:.0} frames per second");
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

fn open_board(bus: &str) -> (Equipment, GpioChip, User) {
    let mut equipment = Equipment::new();
    let driver = Some("simboard-i2c");
    equipment.sysfs.plug_board("1-2", "0014", driver, 10);
    let (chip, input) = (GpioChip::new(4), AdcInput::default());
    for (channel, raw) in [(0, 1024), (1, -100), (2, 2047), (3, -2048)] {
        input.set(channel, raw, Some(0.5));
    }
    equipment.start("", adapters(&I2cBus::new(), &chip, &input));
    let user = User::start(&equipment, 360);
    user.press(bus);
    (equipment, chip, user)
}

fn other_bridge() {
    let (_equipment, _, user) = open_board("Analog inputs");
    user.expect("Channel 0: 0.512 V");
    user.expect("Channel 1: -0.050 V");
    user.expect("Raw -100, from -2048 to 2047");
    user.expect("Channel 2: 1.024 V");
    user.expect("⚠ At the maximum, so the real voltage may be higher.");
    user.expect("Channel 3: -1.024 V");
    user.expect("⚠ At the minimum, so the real voltage may be lower.");
    assert!(!user.sees("GP1") && !user.sees("GP3"), "it is no MCP2221");
    user.expect_usable();
}

fn spanish_adc() {
    let (_equipment, _, _, user) = open("Entradas analógicas");
    user.expect("El canal 0 es el número 1 de los pines configurados como analógicos");
}

fn kept() {
    let (_equipment, chip, user) = open_board("GPIO");
    user.expect("In use by the SPI bus of the bridge");
    user.press("In use by the SPI bus of the bridge");
    assert!(!user.button("High").is_sensitive());
    assert!(chip.outputs().is_empty());
    user.expect_usable();
}

fn operations(equipment: &Equipment) -> String {
    let sessions = equipment.bus.directory().join("sessions");
    let sessions = std::fs::read_dir(sessions).expect("it exists");
    sessions
        .filter_map(|own| {
            let path = own.expect("it is readable").path();
            std::fs::read_to_string(path.join("transacciones.jsonl")).ok()
        })
        .collect()
}

fn current_loop() {
    let (equipment, _, input, user) = open("Analog inputs");
    input.set(0, 600, Some(2.0));
    user.press("Measure a loop…");
    // What it can damage goes before the action.
    user.expect("makes its PLC see 0 mA");
    user.expect("destroy it");
    assert!(!user.sees("Measure the loop"));
    user.press("It is connected like this");
    user.expect("Write the value of the resistor. It is never assumed.");
    assert!(!user.button("Measure the loop").is_sensitive());
    let resistor = user.entry("Resistor, in ohms");
    resistor.set_text("250");
    user.expect("21 mA give 5.25 V");
    resistor.set_text("100");
    user.press("Measure the loop");
    user.expect("Normal");
    user.expect("12.00 mA · 50.0 %");
    user.expect("The uncertainty is not known");
    user.expect("loop read mcp2221-usb1-2/adc 0 --resistor 100");
    user.entry("Its value with 4 mA, optional").set_text("0");
    user.expect("Write both values of the sensor, or none.");
    user.entry("Its value with 20 mA, optional").set_text("10");
    user.entry("Its unit, optional").set_text("bar");
    user.entry("Tolerance of the resistor in %, optional")
        .set_text("1");
    user.press("Measure the loop");
    user.expect("12.00 ± 0.15 mA · 5.00 ± 0.09 bar");
    user.expect_usable();

    input.set(0, 175, Some(2.0));
    user.press("Measure the loop");
    user.expect("Possible fault signal");
    user.expect("3.50 ± 0.06 mA");
    assert!(!user.sees("bar ·") && !user.sees("± 0.09 bar"));
    input.set(0, 1023, Some(2.0));
    user.press("Measure the loop");
    user.expect("Over the scale");
    user.expect("The current is not known");

    input.set(0, 600, Some(2.0));
    resistor.set_text("96");
    user.press("Correct the readings before it too");
    user.press("Repeat every second");
    user.press("Measure the loop");
    user.expect("12.50 ± 0.15 mA");
    user.expect("Readings: 2 · failed, without a value: 0");
    // Another form is another loop.
    resistor.set_text("95");
    user.until("it stops", |user| {
        user.button("Measure the loop").is_sensitive()
    });
    let recorded = operations(&equipment);
    assert_eq!(recorded.matches(r#""corrects":true"#).count(), 1);
    assert!(recorded.contains(r#""resistor_ohm":"96""#));
}

fn spanish_loop() {
    let (_equipment, _, input, user) = open("Entradas analógicas");
    input.set(0, 1, Some(2.0));
    user.press("Medir un lazo…");
    user.expect("hace que su PLC vea 0 mA");
    user.press("Está conectado así");
    user.entry("Resistencia, en ohms").set_text("99,5");
    user.press("Medir el lazo");
    user.expect("Posiblemente abierto");
    user.expect("Esto no dice que el sensor esté fallado");
    user.expect_usable();
}

fn ads1115_loop() {
    let mut equipment = Equipment::new();
    equipment.sysfs.plug_mcp2221("1-2", None, 10);
    let i2c = equipment.start_simple();
    crate::i2c::add_words(&i2c);
    let user = User::start(&equipment, 360);
    user.press("I2C");
    user.press("Measure a loop…");
    user.press("It is connected like this");
    user.entry("Resistor, in ohms").set_text("100");
    let address = user.entry("Address of the ADS1115, hexadecimal");
    address.set_text("zz");
    user.expect("The address of the ADS1115 is not valid.");
    address.set_text("48");
    user.press("Measure the loop");
    user.press("3.3 V");
    user.expect("15.00 mA · 68.8 %");
    user.expect("loop read mcp2221-usb1-2/i2c 0x48:0 --resistor 100 --voltage 3.3");
    user.expect_usable();
}
