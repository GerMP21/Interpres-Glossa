// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: GPL-3.0-or-later

//! CU-04: the console of a router, over a terminal of the kernel.

use std::{sync::Arc, time::Duration};

use adw::prelude::*;
use interpres::sim::{I2cBus, SerialLine};
use interpres_api::ReceptionErrors;
use interpres_testing::{Answer, misread};

use crate::{
    Case, ENGLISH, SPANISH,
    stage::{Equipment, User},
};

pub const CASES: &[Case] = &[
    ("uart_views_have_the_same_bytes", ENGLISH, views),
    ("uart_sends_only_what_it_shows", ENGLISH, sends),
    ("uart_boot_console", ENGLISH, boot),
    ("uart_finds_one_speed", ENGLISH, one_speed),
    ("uart_does_not_choose_between_two", ENGLISH, two_speeds),
    ("uart_silence_gives_no_speed", ENGLISH, silence),
    ("uart_in_spanish", SPANISH, spanish),
];

fn open(protocol: &str) -> (Equipment, SerialLine, User) {
    let mut equipment = Equipment::new();
    equipment.sysfs.plug_mcp2221("1-2", None, 10);
    let line = SerialLine::new();
    let mut adapters = I2cBus::new().adapters();
    let port = line.clone();
    adapters.uart = Arc::new(move |_| port.adapter());
    equipment.start("", adapters);
    let user = User::start(&equipment, 360);
    user.press(protocol);
    (equipment, line, user)
}

/// The text of the terminal.
fn received(user: &User) -> String {
    let widgets = user.widgets();
    let mut views = widgets
        .iter()
        .filter_map(|w| w.downcast_ref::<gtk::TextView>());
    let Some(view) = views.next() else {
        return String::new();
    };
    let buffer = view.buffer();
    let (start, end) = buffer.bounds();
    buffer.text(&start, &end, true).into()
}

fn expect_received(user: &User, text: &str) {
    user.until(&format!("“{text}” arrives"), |user| {
        received(user).contains(text)
    });
}

fn entry(user: &User) -> gtk::Text {
    let widgets = user.widgets();
    let mut entries = widgets.iter().filter_map(|w| w.downcast_ref::<gtk::Text>());
    entries.next().expect("there is a field").clone()
}

/// The bytes of the hexadecimal view.
fn bytes(user: &User) -> String {
    let rows = user
        .widgets()
        .into_iter()
        .filter(|w| w.has_css_class("log-row"));
    let mut texts: Vec<_> = rows
        .filter_map(|row| {
            let y = row.compute_bounds(&user.window)?.y();
            Some((y, row.downcast::<gtk::Label>().ok()?.text().to_string()))
        })
        .collect();
    texts.sort_by(|a, b| a.0.total_cmp(&b.0));
    let texts: Vec<_> = texts.into_iter().map(|(_, text)| text).collect();
    let bytes: Vec<_> = texts
        .iter()
        .filter(|text| !text.contains('⚠'))
        .filter_map(|text| text.split_once("  "))
        .map(|(_, bytes)| bytes)
        .collect();
    bytes.join(" ")
}

fn views() {
    let (equipment, line, user) = open("Serial port");
    user.expect("a negative voltage means RS-232");
    user.expect_usable();
    user.picture("uart-settings-360");
    user.press("Listen");
    user.expect("115200 8N1");
    expect_received(&user, "does not report reception errors");
    line.send(b"\x1b]0;owned\x07\x1b]52;c;aGk=\x07");
    expect_received(&user, "␛]0;owned␇␛]52;c;aGk=␇");
    assert_eq!(user.window.title().as_deref(), Some("Glossa"));
    let copied = user.window.clipboard();
    assert!(copied.content().is_none() && copied.formats().mime_types().is_empty());

    // The first bytes are still there after changing the view during reception.
    line.send(b"first\r\n");
    user.press("Hexadecimal");
    line.send(b"\x00\xff");
    user.until("the bytes arrive", |user| bytes(user).ends_with("00 FF"));
    let all = "1B 5D 30 3B 6F 77 6E 65 64 07 1B 5D 35 32 3B 63 3B 61 47 6B 3D 07 \
               66 69 72 73 74 0D 0A 00 FF";
    assert_eq!(bytes(&user), all);
    user.expect_usable();
    user.picture("uart-hex-360");
    user.press("Text");
    expect_received(&user, "aGk=␇first\n␀\\xff");
    assert!(line.pending().is_empty(), "nothing was sent");
    assert!(equipment.polkit.confirmations().is_empty());

    user.press("Stop listening");
    user.expect("Find the speed");
}

fn sends() {
    let (mut equipment, line, user) = open("Serial port");
    user.press("Listen");
    user.press("Enable sending…");
    user.expect("RS-232");
    user.press("Cancel");
    user.expect("Enable sending…");
    user.press("Enable sending…");
    user.press("3.3 V");
    user.expect("Will send: 0D");
    user.expect("Line ending");
    entry(&user).set_text("help");
    user.expect("Will send: 68 65 6C 70 0D");
    let widgets = user.widgets();
    let mut endings = widgets
        .iter()
        .filter_map(|w| w.downcast_ref::<gtk::DropDown>());
    endings.next().expect("there is one").set_selected(2);
    user.expect("Will send: 68 65 6C 70 0D 0A");
    user.expect_usable();
    user.picture("uart-send-360");
    assert!(line.pending().is_empty());

    equipment.polkit.answer(Answer::Decline);
    user.press("Send");
    user.expect("Not allowed");
    assert!(line.pending().is_empty());
    assert_eq!(entry(&user).text(), "help", "it is not lost");
    equipment.polkit.answer(Answer::Allow);
    user.press("Send");
    assert_eq!(line.received(6), b"help\r\n");
    user.until("the field is empty", |user| entry(user).text().is_empty());

    for (key, sent) in [
        ("Ctrl-C", &b"\x03"[..]),
        ("Tab", b"\t"),
        ("Esc", b"\x1b"),
        ("↑", b"\x1b[A"),
        ("→", b"\x1b[C"),
    ] {
        user.press(key);
        assert_eq!(line.received(sent.len()), sent, "{key}");
    }
    user.press("Bytes");
    entry(&user).set_text("02 f");
    user.expect("Bytes are pairs of hexadecimal digits");
    assert!(!user.button("Send").is_sensitive());
    entry(&user).set_text("02 ff 00");
    user.expect("Will send: 02 FF 00");
    user.press("Send");
    assert_eq!(line.received(3), b"\x02\xff\x00");
    assert!(line.pending().is_empty());

    // What was declared was about that connection.
    equipment.sysfs.unplug("1-2");
    equipment.changed();
    user.expect_gone("Will send");
    user.expect("Reception ended");
    equipment.stop();
}

fn boot() {
    let (_equipment, line, user) = open("Serial port");
    line.greet(b"U-Boot 2024.01\r\n\x1b[1;32mDRAM:\x1b[0m 128 MiB\r\n");
    line.answer(b"version\r", b"version\r\nU-Boot 2024.01 (Jan 08)\r\n=> ");
    user.press("Listen");
    expect_received(&user, "\nDRAM: 128 MiB\n");
    for n in 0..60 {
        line.send(format!("[    0.{n:03}] module {n} \x1b[33mwarning\x1b[0m: ok\r\n").as_bytes());
    }
    line.send(b"=> ");
    // The prompt has no end of line, and must be seen.
    expect_received(&user, "module 59 warning: ok\n=> ");
    user.press("Enable sending…");
    user.press("3.3 V");
    entry(&user).set_text("version");
    user.press("Send");
    expect_received(&user, "=> version\nU-Boot 2024.01 (Jan 08)\n=> ");
    user.picture("uart-boot-360");
    // With the keyboard, the last line is still visible.
    user.shrink(480);
    let widgets = user.widgets();
    let mut texts = widgets
        .iter()
        .filter_map(|w| w.downcast_ref::<gtk::TextView>());
    let text = texts.next().expect("it is visible").clone();
    user.until("the end is visible", |_| {
        let place = text.iter_location(&text.buffer().end_iter());
        let visible = text.visible_rect();
        place.y() + place.height() <= visible.y() + visible.height()
    });
    user.expect("Send");
    user.picture("uart-keyboard-360");
    // Reading an old line does not jump when something arrives.
    let position = text.vadjustment().expect("it scrolls");
    position.set_value(0.0);
    line.send(b"late\r\n");
    expect_received(&user, "late");
    user.rest();
    assert!(position.value() < 1.0);
}

/// Makes the line give at every speed what a real one would.
fn transmit(line: &SerialLine, sent: &[u8], baud: u32) {
    for speed in interpres_proto::speed::SPEEDS {
        let (mut bytes, framing) = misread(sent, baud, speed);
        bytes.truncate(1024);
        let errors = ReceptionErrors {
            framing,
            ..ReceptionErrors::default()
        };
        line.at_speed(speed, bytes, errors);
    }
}

fn one_speed() {
    let (_equipment, line, user) = open("Serial port");
    transmit(&line, &b"login: admin\r\nPassword:\r\n".repeat(4), 57_600);
    user.press("Find the speed");
    user.expect("Listening at the usual speeds");
    user.expect("The most likely speed is 57600.");
    user.expect("login: admin");
    user.expect_usable();
    user.picture("uart-speed-360");
    let chosen = |user: &User| {
        let rows = user.widgets();
        let mut rows = rows
            .iter()
            .filter_map(|w| w.downcast_ref::<adw::ComboRow>());
        let speed = rows.next().expect("there is a speed").clone();
        let chosen = speed.selected_item().and_downcast::<gtk::StringObject>();
        chosen.expect("it has text").string().to_string()
    };
    assert_eq!(chosen(&user), "115200", "it is only a proposal");
    user.press("Use");
    assert_eq!(chosen(&user), "57600");
    user.press("Listen");
    user.expect("57600 8N1");
    expect_received(&user, "login: admin");
    assert!(line.pending().is_empty());
}

/// The daemon keeps looking, in case the evidence improves.
fn wait_search(user: &User) {
    user.expect("Listening at the usual speeds");
    for _ in 0..25 {
        if !user.sees("Listening at the usual speeds") {
            return;
        }
        let end = std::time::Instant::now() + Duration::from_secs(1);
        while std::time::Instant::now() < end {
            user.turn();
        }
    }
}

fn two_speeds() {
    let (_equipment, line, user) = open("Serial port");
    for (speed, text) in [
        (9600, &b"weight 12.5 kg\r\n"[..]),
        (19_200, b"level: 80 percent\r\n"),
    ] {
        line.at_speed(speed, text.repeat(6), ReceptionErrors::default());
    }
    user.press("Find the speed");
    wait_search(&user);
    user.expect("The evidence is not enough to prefer one speed.");
    user.expect("9600 8N1");
    user.expect("19200 8N1");
    user.expect("weight 12.5 kg");
    user.expect("level: 80 percent");
    assert!(user.sees("115200"), "nothing changed the port");
}

fn silence() {
    let (_equipment, line, user) = open("Serial port");
    user.press("Find the speed");
    wait_search(&user);
    user.expect("Nothing arrived at any speed.");
    assert!(!user.sees("Possible speeds") && line.pending().is_empty());
}

fn spanish() {
    let (_equipment, line, user) = open("Puerto serie");
    user.expect("Buscar la velocidad");
    user.expect_usable();
    user.picture("uart-es-settings");
    user.press("Escuchar");
    line.send(b"login: ");
    expect_received(&user, "login: ");
    user.press("Activar el envío…");
    user.press("3.3 V");
    user.expect("Se enviará: 0D");
    user.expect_usable();
    user.picture("uart-es-360");
}
