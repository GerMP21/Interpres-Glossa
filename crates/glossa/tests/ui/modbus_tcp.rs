// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! A Modbus device of the network, inside this computer.

use std::{
    io::{Read as _, Write as _},
    net::TcpListener,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::Duration,
};

use adw::prelude::*;
use interpres::sim::I2cBus;
use interpres_testing::Answer;

use crate::{
    Case, ENGLISH, SPANISH,
    stage::{Equipment, User},
};

pub const CASES: &[Case] = &[
    ("tcp_modbus_reads_after_confirming", ENGLISH, reads),
    ("tcp_modbus_repeats_until_it_is_left", ENGLISH, repeats),
    ("tcp_modbus_in_spanish", SPANISH, spanish),
];

/// What the device received.
#[derive(Clone, Default)]
struct Seen {
    asked: Arc<AtomicUsize>,
    connected: Arc<AtomicUsize>,
}

impl Seen {
    fn asked(&self) -> usize {
        self.asked.load(Ordering::SeqCst)
    }

    fn connected(&self) -> usize {
        self.connected.load(Ordering::SeqCst)
    }
}

/// Register 100 has 2300, 300 does not exist and 400 is never answered.
fn device() -> (String, Seen) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("it opens");
    let address = listener.local_addr().expect("it has one").to_string();
    let seen = Seen::default();
    let own = seen.clone();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.expect("it connects");
            own.connected.fetch_add(1, Ordering::SeqCst);
            let mut asked = [0; 12];
            while stream.read_exact(&mut asked).is_ok() {
                own.asked.fetch_add(1, Ordering::SeqCst);
                let [high, low, _, _, _, _, unit, function, ..] = asked;
                let answer = match u16::from_be_bytes([asked[8], asked[9]]) {
                    100 => vec![high, low, 0, 0, 0, 5, unit, function, 2, 0x08, 0xfc],
                    400 => continue,
                    _ => vec![high, low, 0, 0, 0, 3, unit, function | 0x80, 2],
                };
                stream.write_all(&answer).expect("it is sent");
            }
            own.connected.fetch_sub(1, Ordering::SeqCst);
        }
    });
    (address, seen)
}

fn open() -> (Equipment, User, String, Seen) {
    let mut equipment = Equipment::new();
    equipment.start("modbus_read = true", I2cBus::new().adapters());
    let user = User::start(&equipment, 360);
    user.press("Modbus TCP");
    let (address, seen) = device();
    (equipment, user, address, seen)
}

const ADDRESS: &str = "Address, such as 192.168.1.50";
const FIRST: &str = "First address, from 0";

fn unit(user: &User) -> adw::SpinRow {
    let widgets = user.widgets();
    let mut rows = widgets
        .iter()
        .filter_map(|w| w.downcast_ref::<adw::SpinRow>());
    let row = rows.find(|row| row.title() == "Unit");
    row.expect("it is there").clone()
}

fn reads() {
    let (mut equipment, user, address, seen) = open();
    user.expect("Not connected: sends nothing");
    user.expect("Glossa cannot know who else uses it");
    assert!(!user.button("Read: transmits…").is_sensitive());
    user.expect_usable();
    user.entry(ADDRESS).set_text(&address);
    user.entry(FIRST).set_text("100");
    user.expect("In manuals, from 40101 to 40101.");
    user.expect(&format!(
        "interpres-cli modbus tcp read {address} holding 100"
    ));
    // Some numbers are reserved.
    unit(&user).set_value(250.0);
    user.expect("The unit must be from 0 to 247");
    assert!(!user.button("Read: transmits…").is_sensitive());
    unit(&user).set_value(7.0);
    user.press("Read: transmits…");
    user.expect("Send requests to this device?");
    user.expect(&format!("{address}, unit 7"));
    user.expect("a gateway can pass the requests to a serial network");
    user.press("Cancel");

    unit(&user).set_value(255.0);
    equipment.polkit.answer(Answer::Decline);
    user.press("Read: transmits…");
    user.expect("Send requests to this device?");
    assert!(!user.sees("a gateway can pass the requests"));
    user.picture("modbus-tcp-confirm-360");
    user.press("Connect and read");
    user.expect("Not allowed");
    user.expect("Not connected: sends nothing");
    assert_eq!((seen.connected(), seen.asked()), (0, 0));

    equipment.polkit.answer(Answer::Allow);
    user.press("Read: transmits…");
    user.press("Connect and read");
    let connected = format!("Connected to {address}, unit 255: transmits when you read");
    user.expect(&connected);
    // Another device is another confirmation.
    assert!(!user.entry(ADDRESS).is_sensitive() && !unit(&user).is_sensitive());
    user.press("Values");
    user.expect("100 · 40101");
    user.expect("raw 2300 (0x08FC)");
    assert_eq!(seen.asked(), 1, "it asks once");
    user.expect_usable();
    user.picture("modbus-tcp-values-360");

    // The device answered, so the connection is still good.
    user.press("Read");
    user.entry(FIRST).set_text("300");
    user.press("Read: transmits…");
    user.expect("exception 2");
    user.expect(&connected);
    // Without an answer it closes, and nothing is repeated.
    user.entry(FIRST).set_text("400");
    user.press("Read: transmits…");
    user.expect("No response observed");
    user.expect("Not connected: sends nothing");
    user.until("the device is free", |_| seen.connected() == 0);
    assert_eq!(seen.asked(), 3);
    equipment.stop();
}

fn repeats() {
    let (equipment, user, address, seen) = open();
    user.entry(ADDRESS).set_text(&address);
    user.entry(FIRST).set_text("100");
    user.press("Read: transmits…");
    user.press("Connect and read");
    user.expect("Connected to");
    user.until("it asked", |_| seen.asked() == 1);
    user.press("Repeat");
    user.expect(&format!(
        "Reading {address}, unit 255, every 1 s: transmits"
    ));
    user.until("it asks three more times", |_| seen.asked() == 4);
    user.back();
    user.until("the device is free", |_| seen.connected() == 0);
    let before = seen.asked();
    user.wait(Duration::from_millis(2500));
    assert_eq!(seen.asked(), before, "it stops when nobody looks");
    assert_eq!(equipment.polkit.confirmations().len(), 1);
}

fn spanish() {
    let (_equipment, user, address, _) = open();
    user.expect("Sin conexión: no envía nada");
    user.entry("Dirección, por ejemplo 192.168.1.50")
        .set_text(&address);
    user.press("Leer: transmite…");
    user.expect("¿Enviar peticiones a este dispositivo?");
    user.expect_usable();
    user.press("Conectar y leer");
    user.expect("Conectado a");
    user.press("Desconectar");
    user.expect("Sin conexión: no envía nada");
}
