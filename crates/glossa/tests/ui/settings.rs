// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Settings, and the USB power problems that the window announces.

use adw::prelude::*;
use glossa::preferences::Preferences;

use crate::{
    Case, ENGLISH, SPANISH,
    stage::{Equipment, User},
};

pub const CASES: &[Case] = &[
    ("settings_flags", ENGLISH, flags),
    ("settings_voltage_still_asks", ENGLISH, voltage),
    ("settings_renderer", ENGLISH, renderer),
    ("settings_usb_power", ENGLISH, power),
    ("settings_spanish", SPANISH, spanish),
    ("settings_about", ENGLISH, about),
    ("settings_about_spanish", SPANISH, about),
];

pub fn open(user: &User) {
    WidgetExt::activate_action(&user.window, "win.settings", None).expect("it exists");
    user.rest();
}

pub fn combo(user: &User, title: &str) -> adw::ComboRow {
    let widgets = user.widgets();
    let mut rows = widgets
        .iter()
        .filter_map(|w| w.downcast_ref::<adw::ComboRow>());
    let row = rows.find(|row| row.title() == title);
    row.expect("it is there").clone()
}

/// A row that opens, by its title.
fn expander(user: &User, title: &str) -> adw::ExpanderRow {
    let widgets = user.widgets();
    let mut rows = widgets
        .iter()
        .filter_map(|w| w.downcast_ref::<adw::ExpanderRow>());
    let row = rows.find(|row| row.title() == title);
    row.expect("it is there").clone()
}

fn flags() {
    let mut equipment = Equipment::new();
    equipment.start(
        "modbus_read = true",
        interpres::sim::I2cBus::new().adapters(),
    );
    let user = User::start(&equipment, 360);
    open(&user);
    user.expect("Functions of Interpres");
    // One of each state.
    let state = |title: &str| expander(&user, title).subtitle();
    assert_eq!(state("CAN, J1939 and ISOBUS"), "Off");
    assert_eq!(state("Modbus RTU"), "On");
    assert_eq!(state("Bluetooth LE"), "On");
    user.expect("Off. Nothing listens on the network.");

    user.press("CAN, J1939 and ISOBUS");
    user.expect("It can never transmit.");
    user.expect("can disturb the machine");
    user.expect("To turn it on, write in /etc/interpres/flags.toml");
    user.expect("can_listen = true");
    user.expect("sudo systemctl restart interpres");
    user.expect_usable();
    user.press("CAN, J1939 and ISOBUS");
    user.press("Modbus RTU");
    user.expect("modbus_read = false");
    user.press("Modbus RTU");
    // Nothing here changes a flag.
    let widgets = user.widgets();
    assert!(
        !widgets
            .iter()
            .any(gtk::prelude::ObjectExt::is::<gtk::Switch>)
    );

    user.expect("MIT OR Apache-2.0");
    user.expect(env!("CARGO_PKG_VERSION"));
    equipment.stop();
    user.expect("They are unknown without a connection.");
    assert!(!user.sees("Modbus RTU"));
}

/// The license is the same in the settings and in the dialog, with both texts.
fn about() {
    let mut equipment = Equipment::new();
    equipment.start("", interpres::sim::I2cBus::new().adapters());
    let user = User::start(&equipment, 360);
    open(&user);
    user.expect("MIT OR Apache-2.0");
    assert!(!user.sees("GPL"));

    WidgetExt::activate_action(&user.window, "win.about", None).expect("it exists");
    user.rest();
    let window = user.window.downcast_ref::<adw::ApplicationWindow>();
    let dialog = window.expect("it is ours").visible_dialog();
    let dialog = dialog.expect("it is open");
    let dialog = dialog.downcast::<adw::AboutDialog>().expect("it is About");
    let license = dialog.license();
    let texts = [
        "MIT OR Apache-2.0",
        "Permission is hereby granted, free of charge",
        "Version 2.0, January 2004",
    ];
    for text in texts {
        assert!(license.contains(text), "{text}");
    }
    // A mistake in the markup would leave the page empty.
    adw::gtk::pango::parse_markup(&license, '\0').expect("it is valid");
}

fn voltage() {
    let mut equipment = Equipment::new();
    equipment.sysfs.plug_mcp2221("1-2", Some("0001"), 10);
    let i2c = equipment.start_simple();
    i2c.add(0x76, &[(0xd0, &[0x60])]);
    let user = User::start(&equipment, 360);
    open(&user);
    combo(&user, "Usual voltage").set_selected(1);
    assert_eq!(Preferences::default().usual_voltage(), Some(3300));
    user.back();

    user.press("I2C");
    user.press("Write");
    user.entry("Address, hexadecimal").set_text("76");
    user.entry("Register, hexadecimal, optional").set_text("F4");
    user.entry("Bytes to write, hexadecimal").set_text("27");
    let before = i2c.log();
    user.press("Write to the device");
    user.expect("Measure it before you choose.");
    let widgets = user.widgets();
    let dialog = widgets
        .iter()
        .find_map(|w| w.downcast_ref::<adw::AlertDialog>());
    let chosen = dialog.expect("it asks").default_response();
    assert_eq!(chosen.as_deref(), Some("3300"));
    assert_eq!(i2c.log(), before);
    assert!(user.sees("Voltage: Unknown"), "nothing is declared yet");
    user.press("Cancel");
    assert_eq!(i2c.log(), before);
    assert!(equipment.polkit.confirmations().is_empty());
    user.press("Write to the device");
    user.press("3.3 V");
    user.expect("Written to 76, register F4: 27.");
    assert_eq!(equipment.polkit.confirmations().len(), 1);
}

fn renderer() {
    let equipment = Equipment::new();
    let user = User::start(&equipment, 360);
    open(&user);
    // The tests draw without the graphics card, or with it if somebody asks.
    let used = match std::env::var("GSK_RENDERER").as_deref() {
        Ok("gl") => "OpenGL",
        Ok("vulkan") => "Vulkan",
        _ => "Without graphics acceleration",
    };
    user.expect("Draws now with");
    user.expect(used);
    let row = combo(&user, "How to draw");
    row.set_selected(2);
    assert_eq!(Preferences::default().renderer().as_deref(), Some("vulkan"));
    row.set_selected(0);
    assert_eq!(Preferences::default().renderer(), None);
}

fn power() {
    let mut equipment = Equipment::new();
    equipment.sysfs.plug_mcp2221("1-4.1", Some("0001"), 10);
    equipment.sysfs.plug_cp2112("1-4.2", Some("0002"), 11);
    equipment.sysfs.overcurrent("1-4", 1, 3);
    equipment.start_simple();
    let user = User::start(&equipment, 360);
    user.expect("mcp2221-0001");
    assert!(!user.sees("Too much current"), "it was before the start");

    equipment.sysfs.overcurrent("1-4", 1, 4);
    equipment.changed();
    user.expect("Too much current in the USB port 1-4.1 at");
    // None of them is said to be the cause.
    user.expect("May be affected: cp2112-0002, mcp2221-0001.");
    user.expect("Disconnect the circuit and use a powered hub.");
    user.expect_usable();
    user.press("Hide");
    user.expect_gone("Too much current");
    // It does not return by itself, but a new one is shown.
    equipment.sysfs.plug_cp2112("1-3", Some("0003"), 12);
    equipment.changed();
    user.expect("cp2112-0003");
    assert!(!user.sees("Too much current"));
    equipment.sysfs.overcurrent("1-4", 2, 1);
    equipment.changed();
    user.expect("Too much current in the USB port 1-4.2 at");
}

fn spanish() {
    let mut equipment = Equipment::new();
    equipment.sysfs.plug_mcp2221("1-2", Some("0001"), 10);
    equipment.sysfs.overcurrent("usb1", 2, 0);
    equipment.start_simple();
    let user = User::start(&equipment, 360);
    user.expect("mcp2221-0001");
    equipment.sysfs.overcurrent("usb1", 2, 1);
    equipment.changed();
    user.expect("Demasiada corriente en el puerto USB 1-2 a las");
    user.expect("Pueden estar afectados: mcp2221-0001.");
    open(&user);
    user.expect("Funciones de Interpres");
    user.expect("Tensión habitual");
    user.press("CAN, J1939 e ISOBUS");
    user.expect("Nunca puede transmitir.");
    user.expect("Desactivado. Nada escucha en la red.");
    user.expect_usable();
}
