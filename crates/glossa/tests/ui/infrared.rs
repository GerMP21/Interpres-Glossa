// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! RF-23: buttons of remote controls.

use std::{fs, path::PathBuf, sync::Arc};

use adw::prelude::*;
use interpres::sim::{I2cBus, InfraredDevice};
use interpres_testing::Answer;

use crate::{
    Case, ENGLISH, SPANISH,
    scripts::name,
    stage::{Equipment, User},
};

pub const CASES: &[Case] = &[
    ("infrared_records_and_sends_after_confirming", ENGLISH, both),
    ("infrared_says_what_a_receiver_cannot_do", ENGLISH, receiver),
    ("infrared_in_spanish", SPANISH, spanish),
];

fn open(device: &InfraredDevice, flags: &str) -> (Equipment, User) {
    let mut equipment = Equipment::new();
    equipment.sysfs.plug_infrared("1-2", Some("0001"), 0);
    let device = device.clone();
    let mut adapters = I2cBus::new().adapters();
    adapters.infrared = Arc::new(move |_| Box::new(device.clone()));
    equipment.start(flags, adapters);
    let user = User::start(&equipment, 360);
    (equipment, user)
}

fn file(name: &str) -> PathBuf {
    let data = std::env::var_os("XDG_DATA_HOME").expect("it is of this test");
    PathBuf::from(data).join(format!("glossa/infrared/{name}.ir"))
}

fn button() -> Vec<u32> {
    let mut times = vec![9000, 4500];
    times.extend([560, 1690].repeat(32));
    times.push(560);
    times
}

fn both() {
    let device = InfraredDevice::default();
    let (equipment, user) = open(&device, "ir = true");
    user.press("Infrared");
    user.expect("This device receives and sends.");
    user.expect("There are no codes yet.");

    // Nobody presses anything, so no file is left.
    user.press("Record a button…");
    name(&user, "TV power", "Record");
    user.expect("No code was seen.");
    assert!(!file("TV power").exists());

    device.press(&button());
    user.press("Record a button…");
    name(&user, "TV power", "Record");
    user.expect("34 pulses, 86.1 ms");
    let saved = fs::read_to_string(file("TV power")).expect("it is saved");
    assert!(saved.starts_with("pulse 9000\nspace 4500\n"), "{saved}");
    // A name that is taken does not replace anything.
    device.press(&[9000, 4500, 560]);
    user.press("Record a button…");
    name(&user, "TV power", "Record");
    user.expect("There is another code with this name.");
    user.press("Record a button…");
    name(&user, "Cut", "Record");
    user.expect("Incomplete, so it cannot be sent");
    user.expect_usable();
    user.expect_no_overflow();
    user.picture("infrared-360");
    assert!(device.sent().is_empty(), "it only listened");

    // Only the complete one can be sent.
    equipment.polkit.answer(Answer::Decline);
    user.press("Send");
    user.expect("Not allowed");
    assert!(device.sent().is_empty());
    equipment.polkit.answer(Answer::Allow);
    user.press("Send");
    user.expect("TV power was sent once.");
    assert_eq!(device.sent(), [(button(), 38_000)]);

    user.press("Delete Cut…");
    user.expect("Delete this code?");
    user.press("Delete");
    user.expect_gone("Incomplete, so it cannot be sent");
    assert!(!file("Cut").exists() && file("TV power").exists());
}

fn receiver() {
    let directory = file("x");
    fs::create_dir_all(directory.parent().expect("it has one")).expect("it is made");
    fs::write(file("Door"), "pulse 9000\nspace 4500\npulse 560\n").expect("it is written");
    fs::write(file("Broken"), "pulse 9000\nexplode\n").expect("it is written");
    let device = InfraredDevice::new(true, false);
    let (_equipment, user) = open(&device, "ir = true");
    user.press("Infrared");
    user.expect("This device only receives, so it cannot send codes.");
    user.expect("It has errors: line 2");
    assert!(!user.button("Send").is_sensitive());
    assert!(user.button("Record a button…").is_sensitive());
}

fn spanish() {
    let (_equipment, user) = open(&InfraredDevice::default(), "");
    user.press("Infrarrojo");
    user.expect("Está desactivado en la configuración");
    user.expect("activar ir en /etc/interpres/flags.toml");
    assert!(!user.button("Grabar un botón…").is_sensitive());
}
