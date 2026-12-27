// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! CU-07: a device on RS-485, over a terminal of the kernel.

use std::{
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

use adw::prelude::*;
use interpres::sim::{I2cBus, SerialLine};
use interpres_decoders::modbus::crc;
use interpres_testing::Answer;

use crate::{
    Case, ENGLISH, SPANISH,
    settings::combo,
    stage::{Equipment, User},
};

pub const CASES: &[Case] = &[
    ("modbus_listens_without_sending", ENGLISH, listens),
    ("modbus_reads_after_confirming", ENGLISH, reads),
    ("modbus_uses_a_map", ENGLISH, map),
    ("modbus_leaves_the_network_to_a_plc", ENGLISH, other_master),
    ("modbus_in_spanish", SPANISH, spanish),
];

const MAP: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/protocols/modbus-example.toml"
));

fn open(by_protocol: &str) -> (Equipment, SerialLine, User) {
    let mut equipment = Equipment::new();
    equipment.sysfs.plug_mcp2221("1-2", None, 10);
    let line = SerialLine::new();
    let mut adapters = I2cBus::new().adapters();
    let port = line.clone();
    adapters.uart = Arc::new(move |_| port.adapter());
    equipment.start("modbus_read = true", adapters);
    let user = User::start(&equipment, 360);
    user.press(by_protocol);
    user.press("Modbus RTU");
    user.press("mcp2221-usb1-2/uart0");
    (equipment, line, user)
}

fn frame(content: &[u8]) -> Vec<u8> {
    [content, &crc(content)].concat()
}

/// A device with the registers of the example, which keeps what it is asked.
fn device(line: &SerialLine) -> Arc<Mutex<Vec<Vec<u8>>>> {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let (all, line) = (Arc::clone(&asked), line.clone());
    thread::spawn(move || {
        while Arc::strong_count(&all) > 1 {
            thread::sleep(Duration::from_millis(5));
            let question = line.pending();
            if question.is_empty() {
                continue;
            }
            let answer: &[u8] = match question[1..6] {
                [1, 0, 0, 0, 1] => &[1, 1, 1, 1],
                [3, 0, 100, 0, 1] => &[1, 3, 2, 0x08, 0xfc],
                [3, 0, 200, 0, 2] => &[1, 3, 4, 0x00, 0x01, 0x00, 0x02],
                [4, 0, 7, 0, 1] => &[1, 4, 2, 0xff, 0x9c],
                [function, ..] => &[1, function | 0x80, 2],
                _ => unreachable!("it has five bytes"),
            };
            all.lock().expect("no panic").push(question);
            line.send(&frame(answer));
        }
    });
    asked
}

/// From listening to the first request.
fn start_reading(user: &User) {
    user.press("Read");
    user.press("Read: transmits…");
    user.expect("Send requests on the network?");
    user.press("Listen and read");
    user.press("RS-485");
}

/// The speed and the format, wherever the settings are.
fn is_locked(user: &User) -> bool {
    user.open_settings();
    let locked = ["Speed, in baud", "Format"].map(|title| !combo(user, title).is_sensitive());
    assert_eq!(locked[0], locked[1]);
    user.close_settings();
    locked[0]
}

fn listens() {
    let (equipment, line, user) = open("Choose by protocol");
    user.expect("The port is opened without permission to send.");
    user.expect_usable();
    user.picture("modbus-settings-360");
    user.press("Listen");
    user.expect("Listening: sends nothing");
    user.expect("Nothing arrived yet.");
    user.expect("does not report reception errors");
    assert!(is_locked(&user));
    line.send(&frame(&[1, 3, 0, 100, 0, 1]));
    line.send(&frame(&[1, 3, 2, 0x08, 0xfc]));
    user.expect("1: asked 100 · read holding registers");
    user.expect("1: 100 = 2300");
    line.send(&frame(&[2, 3, 1, 0, 0, 1]));
    line.send(&frame(&[2, 0x83, 2]));
    user.expect("2: exception 2, it does not have this address · read holding registers");
    // A write of another master is shown, not offered.
    line.send(&frame(&[1, 6, 0, 5, 0, 1]));
    line.send(&frame(&[1, 6, 0, 5, 0, 1]));
    user.expect("1: asked 5 · write a register");
    user.expect("1: wrote 5");
    line.send(&frame(&[9, 3, 0, 0, 0, 1]));
    user.expect("9: no response observed · 0 · read holding registers");
    user.expect("No response observed: 1");
    user.expect_usable();
    user.picture("modbus-heard-360");
    assert!(line.was_opened_to_listen());
    assert!(line.pending().is_empty(), "nothing was sent");
    assert!(equipment.polkit.confirmations().is_empty());

    user.press("Close the port");
    user.expect("The port is opened without permission to send.");
    assert!(!is_locked(&user));

    // What starts midway can be a request or a response.
    user.press("Listen");
    user.expect("Listening: sends nothing");
    line.send(&frame(&[1, 5, 0, 5, 0xff, 0]));
    user.expect("ambiguous, it can be a request or a response");
    line.send(&[0xff; 12]);
    line.send(&frame(&[9, 3, 0, 0, 0, 1]));
    user.expect("invalid: ");
}

fn reads() {
    let (mut equipment, line, user) = open("Choose by protocol");
    user.press("Listen");
    user.press("Read");
    user.expect("Reading transmits");
    user.expect("Holding registers: from 0 to 0. In manuals, from 40001 to 40001.");
    user.expect_usable();
    user.picture("modbus-read-360");
    user.entry("First address, from 0").set_text("70000");
    user.expect("The address is a number from 0 to 65535.");
    assert!(!user.button("Read: transmits…").is_sensitive());
    user.entry("First address, from 0").set_text("100");
    user.expect("In manuals, from 40101 to 40101.");
    user.press("Read: transmits…");
    user.expect("Two masters at once can stop the equipment.");
    user.picture("modbus-confirm-360");
    user.press("Cancel");
    user.expect("Listening: sends nothing");

    // The system asks too, and it can be denied.
    equipment.polkit.answer(Answer::Decline);
    start_reading(&user);
    user.expect("Listening for 10 s before reading. Nothing is sent yet.");
    user.expect("Not allowed");
    user.expect("Listening: sends nothing");
    assert!(line.was_opened_to_listen());
    assert!(line.pending().is_empty(), "nothing was sent");

    equipment.polkit.answer(Answer::Allow);
    let asked = device(&line);
    let begun = Instant::now();
    start_reading(&user);
    user.expect("Reading: transmits");
    assert!(begun.elapsed() >= Duration::from_secs(10));
    assert!(is_locked(&user));
    user.press("Values");
    user.expect("100 · 40101");
    user.expect("2300");
    user.expect("raw 2300 (0x08FC)");
    let count = || asked.lock().expect("no panic").len();
    assert_eq!(count(), 1, "it asks once");
    assert_eq!(
        asked.lock().expect("no panic")[0],
        frame(&[1, 3, 0, 100, 0, 1])
    );

    // The detail of a value cannot be edited.
    let widgets = user.widgets();
    let list = widgets
        .iter()
        .find_map(|w| w.downcast_ref::<gtk::ListView>());
    let rows = list.and_then(gtk::ListView::model).expect("there are rows");
    rows.select_item(0, true);
    user.rest();
    let fields = |user: &User| {
        let editable = |w: &gtk::Widget| w.is::<gtk::Text>() || w.is::<gtk::TextView>();
        user.widgets().iter().any(editable)
    };
    assert!(!fields(&user), "there is nothing to edit");
    user.expect_usable();
    user.picture("modbus-values-360");

    // A refusal is not repeated, and it stays ready.
    user.press("Read");
    user.entry("First address, from 0").set_text("300");
    user.press("Read: transmits…");
    user.expect("exception 2");
    assert!(!user.sees("Check the wiring"), "the device did answer");
    user.expect("Reading: transmits");
    assert_eq!(count(), 2);

    // Only by choice, and not faster than once per second.
    user.entry("First address, from 0").set_text("100");
    let begun = Instant::now();
    user.press("Repeat");
    user.until("it asks three more times", |_| count() == 5);
    assert!(begun.elapsed() >= Duration::from_secs(3));
    user.back();
    user.rest();
    let before = count();
    let left = Instant::now();
    while left.elapsed() < Duration::from_millis(2500) {
        user.turn();
    }
    assert_eq!(count(), before, "it stops when nobody looks");
    equipment.stop();
}

fn map() {
    let directory = gtk::glib::user_data_dir().join("glossa/modbus");
    std::fs::create_dir_all(&directory).expect("it is of this test");
    std::fs::write(directory.join("inverter.toml"), MAP).expect("it is written");
    std::fs::write(directory.join("wrong.toml"), "source = ''").expect("it is written");
    let (_equipment, line, user) = open("Choose by protocol");
    let asked = device(&line);
    user.press("Listen");
    user.press("Read");
    let widgets = user.widgets();
    let choose = |index| {
        let mut rows = widgets
            .iter()
            .filter_map(|w| w.downcast_ref::<adw::ComboRow>());
        let row = rows.find(|row| row.title() == "Registers");
        row.expect("there are maps").set_selected(index);
        user.rest();
    };
    choose(2);
    assert!(!user.button("Read: transmits…").is_sensitive());
    choose(1);
    user.expect("Coils: from 0 to 0. In manuals, from 00001 to 00001.");
    user.expect("Holding registers: from 200 to 201. In manuals, from 40201 to 40202.");
    user.press("Read: transmits…");
    user.press("Listen and read");
    user.press("RS-485");
    user.expect("Reading: transmits");
    user.press("Values");
    for text in [
        "Running",
        "on (1)",
        "Battery voltage",
        "230.0 V",
        "131.073 kWh",
        "-10.0 °C",
        "Input registers 7 · 30008 · raw 65436 (0xFF9C)",
    ] {
        user.expect(text);
    }
    user.expect_usable();
    user.picture("modbus-map-360");
    assert_eq!(asked.lock().expect("no panic").len(), 4, "one per group");
}

fn other_master() {
    let (equipment, line, user) = open("Choose by protocol");
    user.press("Listen");
    let plc = line.clone();
    start_reading(&user);
    user.expect("Nothing is sent yet.");
    plc.send(&frame(&[9, 3, 0, 0, 0, 1]));
    user.expect("Something else asks on this network");
    user.expect("Listening: sends nothing");
    user.expect_usable();
    user.picture("modbus-plc-360");
    assert!(line.was_opened_to_listen());
    assert!(line.pending().is_empty(), "nothing was sent");
    assert!(equipment.polkit.confirmations().is_empty());

    // Or it is turned on later.
    let asked = device(&line);
    user.press("Read: transmits…");
    user.press("Listen and read");
    user.press("RS-485");
    user.expect("Reading: transmits");
    user.until("it was read", |_| {
        asked.lock().expect("no panic").len() == 1
    });
    user.rest();
    plc.send(&frame(&[9, 3, 0, 0, 0, 1]));
    thread::sleep(Duration::from_millis(300));
    user.press("Read: transmits…");
    user.expect("Something else asks on this network");
    user.expect("Listening: sends nothing");
    assert!(is_locked(&user));
    assert_eq!(asked.lock().expect("no panic").len(), 1);
}

fn spanish() {
    let (_equipment, line, user) = open("Elegir por protocolo");
    user.expect("El puerto se abre sin permiso para enviar.");
    user.expect_usable();
    user.press("Escuchar");
    user.expect("Escuchando: no envía nada");
    line.send(&frame(&[2, 3, 1, 0, 0, 1]));
    line.send(&frame(&[2, 0x83, 2]));
    user.expect("2: excepción 2, no tiene esa dirección · leer registros de retención");
    user.expect_usable();
    user.picture("modbus-es-360");
    user.press("Leer");
    user.expect("Leer transmite");
    user.expect("En los manuales, de 40001 a 40001.");
    user.expect_usable();
    user.picture("modbus-es-read-360");
}
