// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! CU-09: messages with a board through UDP and TCP.

use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream, UdpSocket},
    time::Duration,
};

use adw::prelude::*;

use crate::{
    Case, ENGLISH, SPANISH,
    settings::combo,
    stage::{Equipment, User},
};

pub const CASES: &[Case] = &[
    ("network_udp", ENGLISH, udp),
    ("network_tcp_device", ENGLISH, tcp_device),
    ("network_tcp_waits", ENGLISH, tcp_waits),
    ("network_in_spanish", SPANISH, spanish),
];

const LIMIT: Duration = Duration::from_secs(10);

fn start() -> (Equipment, User) {
    let mut equipment = Equipment::new();
    equipment.start_simple();
    let user = User::start(&equipment, 360);
    user.press("UDP, TCP");
    (equipment, user)
}

/// A port that nobody uses now.
fn free_port() -> u16 {
    let socket = UdpSocket::bind("127.0.0.1:0").expect("there is one");
    socket.local_addr().expect("it has one").port()
}

/// Writes in a field that is not a row, by its placeholder.
fn write(user: &User, placeholder: &str, text: &str) {
    let widgets = user.widgets();
    let mut entries = widgets
        .iter()
        .filter_map(|w| w.downcast_ref::<gtk::Entry>());
    let entry = entries.find(|own| own.placeholder_text().is_some_and(|own| own == placeholder));
    entry.expect("it is there").set_text(text);
    user.rest();
}

const TO: &str = "Send to, such as 192.168.1.50:5005";

fn udp() {
    let (equipment, user) = start();
    let port = free_port();
    user.expect("anybody in its networks can send to it");
    user.expect_usable();
    user.entry("Port of this computer, from 1024")
        .set_text("port");
    user.press("Open");
    assert!(
        user.entry("Port of this computer, from 1024")
            .has_css_class("error")
    );
    user.entry("Port of this computer, from 1024")
        .set_text(&port.to_string());
    user.entry("Only on this interface, optional")
        .set_text("127.0.0.1");
    user.press("Open");
    user.expect(&format!("Receiving UDP on 127.0.0.1:{port}"));

    let board = UdpSocket::bind("127.0.0.1:0").expect("it opens");
    board.set_read_timeout(Some(LIMIT)).expect("it is valid");
    let from = board.local_addr().expect("it has one").to_string();
    let to = format!("127.0.0.1:{port}");
    board.send_to(b"temp=21\n\xff", &to).expect("it is sent");
    user.expect(&format!("{from}  temp=21␊\\xff"));
    // What is there changes too, and loses nothing.
    user.press("Hexadecimal");
    user.expect(&format!("{from}  74 65 6D 70 3D 32 31 0A FF"));
    user.press("Text");
    user.expect("temp=21␊\\xff");
    user.expect_usable();
    user.picture("network-udp");

    // Whoever spoke is proposed, and nothing goes until it is asked for.
    write(&user, "Text to send", "led on");
    user.expect("Will send: 6C 65 64 20 6F 6E");
    user.press("Send");
    let mut received = [0; 32];
    let (length, _) = board.recv_from(&mut received).expect("it arrives");
    assert_eq!(&received[..length], b"led on");
    user.expect(&format!("Sent 6 bytes to {from}"));
    write(&user, TO, "nowhere");
    write(&user, "Text to send", "x");
    user.press("Send");
    user.press("Technical details");
    user.expect("`nowhere` could not be found");

    user.press("Close");
    user.expect("Port of this computer, from 1024");
    // Nobody has the port any more, neither after closing nor after leaving.
    let is_free = |_: &User| UdpSocket::bind(&to).is_ok();
    user.until("the port is free", is_free);
    user.press("Open");
    user.expect("Receiving UDP on");
    user.back();
    user.until("the port is free", is_free);
    drop(equipment);
}

fn tcp_device() {
    let (_equipment, user) = start();
    combo(&user, "What to do").set_selected(2);
    user.rest();
    user.press("Open");
    let title = "Device, such as 192.168.1.50:23";
    assert!(user.entry(title).has_css_class("error"));
    let listener = TcpListener::bind("127.0.0.1:0").expect("it opens");
    let address = listener.local_addr().expect("it has one").to_string();
    user.entry(title).set_text(&address);
    user.press("Open");
    user.expect("Connected from 127.0.0.1:");
    let (mut device, _) = listener.accept().expect("it connected");
    device.set_read_timeout(Some(LIMIT)).expect("it is valid");
    device.write_all(b"login: ").expect("it is sent");
    user.expect(&format!("{address}  login: "));
    assert!(!user.sees(TO));
    user.expect_usable();
    write(&user, "Text to send", "admin");
    user.press("Send");
    let mut received = [0; 5];
    device.read_exact(&mut received).expect("it arrives");
    assert_eq!(&received, b"admin");
    drop((device, listener));
    user.expect("closed the connection");
    user.expect("Closed");
    // What arrived is still there, and it cannot send.
    assert!(user.sees("login: ") && !user.sees("Send"));

    user.press("Close");
    user.entry(title).set_text(&address);
    user.press("Open");
    user.press("Technical details");
    user.expect("refused");
}

fn tcp_waits() {
    let (_equipment, user) = start();
    combo(&user, "What to do").set_selected(1);
    let port = free_port();
    user.entry("Port of this computer, from 1024")
        .set_text(&port.to_string());
    user.entry("Only on this interface, optional")
        .set_text("127.0.0.1");
    user.press("Open");
    user.expect("Waiting for connections on");
    assert!(!user.sees("Send"), "it only receives");
    let mut first = TcpStream::connect(("127.0.0.1", port)).expect("it connects");
    let mut second = TcpStream::connect(("127.0.0.1", port)).expect("it connects");
    let name = |board: &TcpStream| board.local_addr().expect("it has one").to_string();
    first.write_all(b"one").expect("it is sent");
    second.write_all(b"two").expect("it is sent");
    user.expect(&format!("{}  one", name(&first)));
    user.expect(&format!("{}  two", name(&second)));
    let gone = name(&first);
    drop(first);
    user.expect(&format!("{gone}  closed the connection"));
    user.expect("Waiting for connections on");
    user.expect_usable();
}

fn spanish() {
    let (_equipment, user) = start();
    user.expect("Recibir mensajes UDP");
    let port = free_port().to_string();
    user.entry("Puerto de esta computadora, desde el 1024")
        .set_text(&port);
    user.press("Abrir");
    user.expect("Se puede llegar en");
    user.expect("Nada que enviar.");
    user.expect_usable();
}
