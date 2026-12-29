// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Home, the protocol selector and the voltage of a circuit.

use interpres::sim::I2cBus;

use crate::{
    Case, ENGLISH,
    stage::{Equipment, User},
};

pub const CASES: &[Case] = &[
    ("bridges_come_and_go", ENGLISH, hotplug),
    ("protocols_say_what_is_missing", ENGLISH, protocols),
    (
        "experimental_bridges_say_what_is_missing",
        ENGLISH,
        experimental,
    ),
    ("voltage_is_declared", ENGLISH, voltage),
    ("voltage_mismatch_is_shown", ENGLISH, mismatch),
];

/// CU-01, from an empty table to an open bus.
fn hotplug() {
    let mut equipment = Equipment::new();
    equipment.start_simple();
    let user = User::start(&equipment, 360);
    user.expect("No equipment connected");
    user.picture("devices-empty");
    equipment.sysfs.plug_mcp2221("1-2", None, 10);
    equipment.changed();
    user.expect("MCP2221");
    assert!(!user.sees("No equipment connected"));
    user.expect("Its I2C clock is fixed at 400 kHz");
    user.press("Details and limits");
    user.expect("i2c effective speed");
    user.expect("unmeasured");
    user.press("Details and limits");
    user.press("I2C");
    user.expect("mcp2221-usb1-2/i2c");
    equipment.sysfs.unplug("1-2");
    equipment.changed();
    user.expect("The bridge is not connected.");
    user.back();
    user.expect("No equipment connected");
}

fn protocols() {
    let mut equipment = Equipment::new();
    equipment.sysfs.plug_mcp2221("1-2", None, 10);
    equipment.start_simple();
    let user = User::start(&equipment, 360);
    user.press("Choose by protocol");
    user.expect("Off");
    user.picture("protocols-360");
    user.press("SPI");
    user.expect("Connect a programmer with a CH341A, or a CH347 with its kernel module.");
    user.press("SPI");
    user.press("CAN, J1939, ISOBUS");
    user.expect("turn on can_listen in /etc/interpres/flags.toml");
    user.picture("protocols-off");
    user.press("CAN, J1939, ISOBUS");
    user.press("I2C");
    user.press("mcp2221-usb1-2/i2c");
    user.expect("Voltage: Unknown");

    // The same, with CAN on and no adapter.
    equipment.stop();
    equipment.start("can_listen = true", I2cBus::new().adapters());
    user.back();
    user.press("Choose by protocol");
    user.press("CAN, J1939, ISOBUS");
    user.expect("Connect a CAN adapter with candleLight or CANnectivity firmware.");
}

fn experimental() {
    for (flags, loaded, text) in [
        (
            "",
            true,
            "Experimental, so it is off. To try it, turn on pico in",
        ),
        (
            "pico = true",
            false,
            "so it only has serial ports and the logic analyzer.",
        ),
        ("pico = true", true, "do not trust its results"),
    ] {
        let mut equipment = Equipment::new();
        equipment.sysfs.plug_pico("1-2", "0015", 0);
        if loaded {
            let drivers = ["pico-i2c", "dln2-spi", "pico-gpio", "pico-adc"];
            equipment.sysfs.load_pico("1-2", drivers, 9);
        }
        equipment.start(flags, I2cBus::new().adapters());
        let user = User::start(&equipment, 360);
        user.expect("Pico USB I/O Board");
        user.expect(text);
        assert_eq!(user.sees("Serial port (uart1)"), !flags.is_empty());
        user.window.close();
    }
}

fn voltage() {
    let mut equipment = Equipment::new();
    equipment.sysfs.plug_mcp2221("1-2", None, 10);
    equipment.start_simple();
    let user = User::start(&equipment, 360);
    user.press("I2C");
    user.expect("Voltage: Unknown");
    user.open_settings();
    user.press("Declare…");
    user.expect("Measure it before you choose.");
    user.picture("voltage-choice");
    user.press("Cancel");
    user.expect_gone("Measure it before you choose.");
    assert!(user.sees("Voltage: Unknown"));
    user.press("Declare…");
    user.press("3.3 V");
    user.expect("Voltage: 3.3 V declared, not measured");
    user.close_settings();
    user.expect("Voltage: 3.3 V declared, not measured");
    user.back();
    user.expect("Open in Glossa");
    // A new connection knows nothing about the circuit.
    equipment.stop();
    equipment.start_simple();
    user.press("I2C");
    user.expect("Voltage: Unknown");
}

fn mismatch() {
    for (measured, text) in [
        (5010, "Voltage: 5 V declared, 5.01 V measured"),
        (
            3300,
            "but the bridge measures 3.3 V. Check the circuit before you write.",
        ),
    ] {
        let mut equipment = Equipment::new();
        equipment.sysfs.plug_mcp2221("1-2", None, 10);
        let mut adapters = I2cBus::new().adapters();
        adapters.target_voltage = std::sync::Arc::new(move |_| Some(measured));
        equipment.start("", adapters);
        let user = User::start(&equipment, 360);
        user.press("I2C");
        user.open_settings();
        user.press("Declare…");
        user.press("5 V");
        user.expect(text);
        user.window.close();
    }
}

use gtk::prelude::GtkWindowExt as _;
