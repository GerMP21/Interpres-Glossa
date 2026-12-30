// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! LoRa nodes through a simulated board in a serial port.

use std::{fs, os::unix::fs::symlink, path::PathBuf, sync::Arc, time::Duration};

use adw::prelude::*;
use interpres::{
    lora::Reader,
    sim::{I2cBus, SerialLine},
};
use interpres_testing::LORA_READER;

use crate::{
    Case, ENGLISH, SPANISH,
    stage::{Equipment, User},
};

pub const CASES: &[Case] = &[
    ("lora_nodes_are_chosen_and_saved", ENGLISH, whole),
    ("lora_boards_and_errors", ENGLISH, errors),
    ("lora_in_spanish", SPANISH, spanish),
];

fn programs(equipment: &Equipment) -> PathBuf {
    equipment.bus.directory().join("lora-programs")
}

/// The simulated reader, which behaves as `crates/testing/programs/lora-reader` says.
pub fn reader(equipment: &Equipment, behavior: &str) -> Reader {
    let programs = programs(equipment);
    fs::create_dir(&programs).expect("it is created");
    symlink(LORA_READER, programs.join("reader")).expect("it is linked");
    fs::write(programs.join("behavior"), behavior).expect("it is written");
    Reader {
        program: programs.join("reader"),
        limit: Duration::from_secs(if behavior == "silent" { 1 } else { 20 }),
    }
}

fn open(behavior: &str) -> (Equipment, User) {
    let mut equipment = Equipment::new();
    equipment.sysfs.plug_cable("1-4", "10c4", "ea60", 4);
    let line = SerialLine::new();
    let mut adapters = I2cBus::new().adapters();
    adapters.uart = Arc::new(move |_| line.adapter());
    adapters.lora = reader(&equipment, behavior);
    equipment.start("lora_sensors = true\n", adapters);
    let user = User::start(&equipment, 360);
    (equipment, user)
}

/// Any serial port could have a board, so it is looked for by its protocol.
fn choose(user: &User, by: &str, protocol: &str) {
    user.press(by);
    user.press(protocol);
    user.press("cp210x-usb1-4/uart0");
}

fn switch(user: &User, node: &str) -> gtk::Switch {
    let widgets = user.widgets().into_iter();
    let mut rows = widgets.filter_map(|widget| widget.downcast::<adw::ActionRow>().ok());
    let row = rows.find(|row| row.title() == node).expect("it is there");
    let switch = row.activatable_widget().and_downcast::<gtk::Switch>();
    switch.expect("it can be chosen")
}

fn whole() {
    let (_equipment, user) = open("good");
    choose(&user, "Choose by protocol", "LoRa sensors");
    user.expect("check that the port is the one of the board");
    assert!(!user.sees("TRANSMITS BY ITSELF"));
    user.press("Look at the board");
    user.expect("THIS BOARD TRANSMITS BY ITSELF");
    for text in ["2.7.15", "ANZ", "LONG_FAST, slot 20", "CLIENT_MUTE"] {
        user.expect(text);
    }
    user.expect_usable();
    user.press("Start");
    user.expect("Roof (!a1b2c3d4)");
    user.expect("humidity 40 %");
    user.expect("Heard directly · -97 dBm");
    user.expect("Repeated by 2 nodes · signal of the last one: -110 dBm");
    user.expect("Other traffic of the mesh");
    assert!(!user.sees("Chosen to be saved"));
    // It is still said while it receives.
    user.expect("THIS BOARD TRANSMITS BY ITSELF");
    user.expect_usable();
    switch(&user, "Roof (!a1b2c3d4)").set_active(true);
    user.expect("Chosen to be saved");
    user.expect("Not chosen, so it is not saved");
    assert!(!switch(&user, "Neighbor (!5ec7e700)").is_active());
    std::thread::sleep(Duration::from_millis(200));
    user.press("Stop");
    user.expect("INCOMPLETE:");
    user.expect("sensores-lora-1.jsonl of the session");
    user.expect("Messages of nodes that you did not choose:");
    user.until("it can start again", |user| {
        user.button("Look at the board").is_sensitive()
    });
    assert!(!switch(&user, "Roof (!a1b2c3d4)").is_sensitive());
    user.back();
    user.expect("Choose by protocol");
}

fn errors() {
    // Something else is connected.
    let (equipment, user) = open("silent");
    choose(&user, "Choose by protocol", "LoRa sensors");
    user.press("Look at the board");
    user.expect("Waiting for the board");
    user.expect("No response observed");
    assert!(!user.sees("Region"));
    let behave = |how: &str| {
        fs::write(programs(&equipment).join("behavior"), how).expect("it is written");
    };
    behave("quiet");
    user.until("it can be asked again", |user| {
        user.button("Look at the board").is_sensitive()
    });
    user.press("Look at the board");
    user.expect("The board does not transmit, by its settings.");
    // Silence is not an error.
    behave("alone");
    user.press("Start");
    user.expect("Listening for less than a minute.");
    user.expect("every 30 minutes, unless they are configured otherwise");
    user.press("Stop");
    user.expect("A node that was not heard can be working");
    behave("restarts");
    user.until("it can start again", |user| {
        user.button("Look at the board").is_sensitive()
    });
    user.press("Start");
    user.expect("The board restarted.");
    user.expect("INCOMPLETE: 0 messages saved.");
    user.expect_no_overflow();
}

fn spanish() {
    let (_equipment, user) = open("once");
    choose(&user, "Elegir por protocolo", "Sensores LoRa");
    user.press("Mirar la placa");
    user.expect("ESTA PLACA TRANSMITE POR SU CUENTA");
    user.press("Iniciar");
    user.expect("temperatura 21.5 °C · humedad 40 %");
    user.expect("Escuchado directamente · -97 dBm");
    user.expect("No elegido, así que no se guarda");
    user.expect_usable();
    user.expect_whole_actions();
}
