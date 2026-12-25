// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! RF-34: repeat a diagnosis without typing it again.

use std::{fs, path::PathBuf};

use adw::prelude::*;
use interpres::sim::I2cBus;
use interpres_client::Client;

use crate::{
    Case, ENGLISH, SPANISH,
    stage::{Equipment, User},
};

pub const CASES: &[Case] = &[
    ("scripts_are_written_and_run", ENGLISH, runs),
    ("scripts_stop_when_asked", ENGLISH, stops),
    ("scripts_come_from_what_was_done", ENGLISH, history),
    ("scripts_in_spanish", SPANISH, spanish),
];

fn equipment() -> (Equipment, I2cBus) {
    let mut equipment = Equipment::new();
    equipment.sysfs.plug_mcp2221("1-2", Some("0001"), 10);
    let i2c = equipment.start_simple();
    i2c.add(0x76, &[(0xd0, &[0x58])]);
    (equipment, i2c)
}

fn file(name: &str) -> PathBuf {
    let data = std::env::var_os("XDG_DATA_HOME").expect("it is of this test");
    PathBuf::from(data).join(format!("glossa/scripts/{name}.txt"))
}

/// Answers the question for a name.
pub fn name(user: &User, name: &str, accept: &str) {
    let widgets = user.widgets();
    let mut entries = widgets
        .iter()
        .filter_map(|w| w.downcast_ref::<gtk::Entry>());
    let entry = entries.next_back().expect("it asks for a name");
    entry.set_text(name);
    user.press(accept);
}

fn write(user: &User, text: &str) {
    let widgets = user.widgets();
    let mut views = widgets
        .iter()
        .filter_map(|w| w.downcast_ref::<gtk::TextView>())
        .filter(|view| view.is_mapped() && view.parent().is_some_and(|p| p.is::<gtk::Box>()));
    let view = views.next_back().expect("there is a place for the text");
    view.buffer().set_text(text);
    user.rest();
}

fn runs() {
    let (equipment, _i2c) = equipment();
    let user = User::start(&equipment, 360);
    user.press("Scripts");
    user.expect("There are no scripts yet.");
    user.press("New script…");
    name(&user, "../escape", "Create");
    user.expect("This cannot be done here");
    user.press("New script…");
    name(&user, "Is it a BME280", "Create");
    user.expect("The script is empty.");
    assert!(!user.button("Run").is_sensitive());

    // Every mistake is visible before anything runs.
    write(&user, "bus i2c\n[0x76 0xd0 r\nexplode");
    user.expect("Line 2, column 13: `]` is missing\nLine 3, column 1: `explode` is not a command");
    assert!(!user.button("Run").is_sensitive());
    user.expect_usable();
    user.picture("script-errors-360");

    write(&user, "bus i2c\n[0x76 0xd0 r]\nexpect 0x60\nscan");
    user.expect("4 steps, it does not write");
    let path = file("Is it a BME280");
    user.expect(&format!("interpres-cli script run '{}'", path.display()));
    user.press("Run");
    user.expect("Expected 0x60, but received 0x58");
    user.expect("It stopped at line 3. The step after it did not run.");
    user.expect_usable();
    user.picture("script-stopped-360");
    let stored = fs::read_to_string(&path).expect("it is saved by itself");
    assert!(stored.ends_with("scan"), "{stored}");

    // Writes are listed before they are accepted.
    write(
        &user,
        "bus i2c\n[0x76 0xd0 r]\nexpect 0x58\nvoltage 3.3\n[0x76 0xf4 0x27]\nallow-fail [0x20 r]",
    );
    user.expect("6 steps, 1 write");
    user.press("Run");
    user.expect("Run a script that writes?");
    assert!(
        user.texts()
            .iter()
            .any(|text| { text.contains("5: [0x76 0xf4 0x27] · mcp2221-0001/i2c · 3.3 V") })
    );
    user.picture("script-question-360");
    user.press("Cancel");
    user.rest();
    assert!(equipment.polkit.confirmations().is_empty());
    user.press("Run");
    user.press("Run and write");
    user.expect("The script reached its end.");
    user.expect("Written. The device accepted it");
    assert!(
        user.texts()
            .iter()
            .any(|text| text.contains("the script allows it"))
    );
    assert_eq!(equipment.polkit.confirmations().len(), 1);

    user.back();
    user.expect("6 steps, 1 write");
    user.press("Is it a BME280");
    user.press("Delete the script…");
    user.press("Delete");
    user.expect("There are no scripts yet.");
    assert!(!path.exists());
}

fn stops() {
    let (equipment, _i2c) = equipment();
    // Another bridge, so it must ask which one.
    equipment.sysfs.plug_mcp2221("1-3", Some("0002"), 11);
    equipment.changed();
    let user = User::start(&equipment, 360);
    user.expect("mcp2221-0002");
    user.press("Scripts");
    user.press("New script…");
    name(&user, "Long", "Create");
    write(&user, "bus i2c\n[0x76 0xd0 r]\nwait 3000s\nscan");
    user.expect("Bus for i2c");
    user.expect_usable();
    user.press("Run");
    user.expect("2: [0x76 0xd0 r]");
    user.expect("Stop");
    user.press("Stop");
    user.expect("You stopped it before line 3 ended. The step after it did not run.");
    user.expect("Run");
    // It released the bus.
    let address = equipment.bus.address().to_owned();
    let taken = equipment.run(async move {
        let connection = zbus::connection::Builder::address(address.as_str());
        let client = Client::with_connection(&connection.build().await?).await;
        let client = client.expect("it connects");
        let taken = client.acquire("mcp2221-0001/i2c").await;
        taken.expect("nobody has it");
        zbus::Result::Ok(())
    });
    taken.expect("it connects");
}

fn history() {
    let (equipment, _i2c) = equipment();
    let user = User::start(&equipment, 360);
    user.press("I2C");
    user.entry("Address, hexadecimal").set_text("76");
    user.entry("Register, hexadecimal, optional").set_text("D0");
    user.expect("interpres-cli i2c read mcp2221-0001/i2c 0x76 -r 0xd0");
    user.press("Read from the device");
    user.expect("Save as a script…");
    user.press("Write");
    user.entry("Register, hexadecimal, optional").set_text("F4");
    user.entry("Bytes to write, hexadecimal").set_text("27");
    user.expect("interpres-cli i2c write mcp2221-0001/i2c 0x76 0xf4 0x27");
    user.press("Write to the device");
    user.press("3.3 V");
    user.until("it was written", |user| {
        user.texts()
            .iter()
            .any(|text| text.starts_with("Written to 76"))
    });
    // Now the voltage is known.
    user.expect("interpres-cli i2c write mcp2221-0001/i2c 0x76 0xf4 0x27 --voltage 3.3");
    user.expect_usable();
    user.picture("script-command-360");
    user.press("Save as a script…");
    name(&user, "Again", "Create");
    user.expect("Saved in Scripts as Again");
    let stored = fs::read_to_string(file("Again")).expect("it is saved");
    assert_eq!(
        stored,
        "bus i2c\n[0x76 0xd0 r:1]\nvoltage 3.3\n[0x76 0xf4 0x27]\n"
    );
    assert!(interpres_common::script::parse(&stored).is_ok());
}

fn spanish() {
    let (equipment, _i2c) = equipment();
    let user = User::start(&equipment, 360);
    user.press("Secuencias");
    user.press("Secuencia nueva…");
    name(&user, "Placa", "Crear");
    write(&user, "bus i2c\n[0x76 0xd0 r]\nexpect 0x58");
    user.expect("3 pasos, no escribe");
    user.press("Ejecutar");
    user.expect("La secuencia llegó al final.");
    user.expect("Es el valor esperado");
    user.expect_usable();
    user.picture("script-es-360");
}
