// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! CU-11: the technician shares, and another person looks and operates nothing.

use std::{
    cell::Cell,
    sync::Arc,
    time::{Duration, Instant},
};

use adw::prelude::*;
use interpres::sim::{CanBus, I2cBus, SerialLine};
use interpres_client::{Client, Invitation, Remote, RemoteLink, UartParity, UartSettings};

use crate::{
    Case, ENGLISH, SPANISH,
    stage::{Equipment, User},
};

pub const CASES: &[Case] = &[
    ("remote_share", ENGLISH, share),
    ("remote_look", ENGLISH, look),
    ("remote_look_ends", ENGLISH, ends),
    ("remote_off", ENGLISH, off),
    ("remote_in_spanish", SPANISH, spanish),
];

const FLAGS: &str = "net_api = true\ncan_listen = true";

struct Technician {
    equipment: Equipment,
    can: CanBus,
    line: SerialLine,
}

fn technician() -> Technician {
    let mut equipment = Equipment::new();
    equipment.sysfs.plug_mcp2221("1-2", Some("0001"), 10);
    equipment.sysfs.plug_can("1-3", Some("0001"), 0);
    let (can, line) = (CanBus::new(), SerialLine::new());
    let mut adapters = I2cBus::new().adapters();
    let (bus, port) = (can.clone(), line.clone());
    adapters.can = Arc::new(move |_| Box::new(bus.clone()));
    adapters.uart = Arc::new(move |_| port.adapter());
    equipment.start(FLAGS, adapters);
    Technician {
        equipment,
        can,
        line,
    }
}

/// The code that the window shows, which only the copy button gives.
fn copy_code(user: &User) -> Invitation {
    user.press("Copy the code");
    let content = user.window.clipboard().content().expect("it has it");
    let value = content.value(gtk::glib::Type::STRING).expect("it is text");
    let text: String = value.get().expect("it is text");
    text.parse().expect("it is a code")
}

fn share() {
    let technician = technician();
    let equipment = &technician.equipment;
    let user = User::start(equipment, 360);
    user.press("Remote access");
    user.expect("They cannot operate anything.");
    user.expect("lo · 127.0.0.1");
    user.expect_usable();
    user.press("Share…");
    user.expect("Code to look at this computer");
    user.expect_usable();
    user.picture("remote-code");
    let code = copy_code(&user);
    assert_eq!(code.address.ip().to_string(), "127.0.0.1");
    // The text of the code is nowhere on the screen.
    assert!(
        !user
            .texts()
            .iter()
            .any(|text| text.contains(&code.to_string()))
    );
    user.press("Close");
    user.expect("This computer is shared. Nobody is looking now.");
    user.expect("Nobody uses it");
    user.expect_usable();
    user.picture("remote-shared");

    let invitation = code.clone();
    let remote = equipment.run(async move { Remote::connect(&invitation).await });
    let remote = remote.expect("it connects");
    user.expect("Looking at this computer: 127.0.0.1");
    user.expect("127.0.0.1 is looking since");
    // It is known in every page, and sharing continues.
    user.back();
    user.press("Sessions");
    user.expect("Looking at this computer: 127.0.0.1");
    user.back();
    user.press("Remote access");
    user.expect("127.0.0.1 is looking since");

    user.press("Another code");
    user.expect("Code to look at this computer");
    assert_ne!(copy_code(&user), code);
    user.press("Close");
    user.expect("Code 2");
    // The first one can be seen again.
    user.press("Show the code 1");
    assert_eq!(copy_code(&user), code);
    user.press("Close");

    user.press("Revoke the code 1");
    user.expect("Revoke this code?");
    user.press("Cancel");
    assert_eq!(remote.status().link, RemoteLink::Connected);
    user.press("Revoke the code 1");
    user.press("Revoke");
    user.until("it is cut", |_| {
        matches!(remote.status().link, RemoteLink::Ended(_))
    });
    user.expect("This computer is shared. Nobody is looking now.");
    user.expect_gone("Code 1");
    user.press_nth("Stop sharing", 0);
    user.expect_gone("This computer is shared.");
    user.expect("Share…");
}

struct Shared {
    client: Client,
    code: String,
}

/// What the technician does with another program.
fn share_by_hand(technician: &Technician) -> Shared {
    let connection = technician.equipment.bus.address().to_owned();
    technician.equipment.run(async move {
        let bus = zbus::connection::Builder::address(connection.as_str());
        let bus = bus.build().await.expect("it connects");
        let client = Client::with_connection(&bus).await.expect("it works");
        client.open_session("Pump").await.expect("it opens");
        let (_, code) = client.sharing_start("lo", 0, 5, "").await.expect("shared");
        Shared { client, code }
    })
}

/// The same daemon in the other computer, without equipment.
fn assistant(code: &str) -> (Equipment, User) {
    let mut own = Equipment::new();
    own.start_simple();
    let user = User::start(&own, 360);
    user.press("Remote access");
    let widgets = user.widgets();
    let mut rows = widgets.iter().filter_map(|w| w.downcast_ref());
    let row: &adw::PasswordEntryRow = rows.next().expect("it is there");
    row.set_text(code);
    user.press("Look");
    user.expect("You are looking at");
    (own, user)
}

fn look() {
    let technician = technician();
    let shared = share_by_hand(&technician);
    let (_own, user) = assistant(&shared.code);
    user.expect("Read only.");
    user.expect("Nothing is being listened to now.");
    user.expect("mcp2221-0001");
    user.expect_usable();
    user.picture("remote-look");

    // It appears when the technician starts.
    let client = shared.client.clone();
    let buses = technician.equipment.run({
        let client = client.clone();
        async move { client.bridges().await.expect("they are there") }
    });
    let find = |protocol: &str| {
        let mut all = buses.iter().flat_map(|bridge| &bridge.buses);
        let found = all.find(|bus| bus.protocol == protocol);
        found.unwrap_or_else(|| panic!("no {protocol}")).id.clone()
    };
    let (can, uart) = (find("can"), find("uart"));
    let listening = technician.equipment.run({
        let (client, can) = (client.clone(), can.clone());
        async move {
            client.acquire(&can).await.expect("it is free");
            client.can_monitor(&can, 250_000).await.expect("it listens")
        }
    });
    user.press(&can);
    user.expect("What ");
    for number in 0..20 {
        technician
            .can
            .send(&format!("0CF00400#FFFFFF{number:02X}25FFFFFF"));
    }
    user.expect("Frames: 20");
    // Neither stopping nor any other thing of the technician.
    assert!(!user.sees("Listen") && !user.sees("Stop"));
    let stops = user.widgets().into_iter();
    let mut stops = stops.filter_map(|w| w.tooltip_text());
    assert!(!stops.any(|text| text.contains("Stop listening")));
    user.expect_usable();
    user.picture("remote-can");
    user.back();

    let port = technician.equipment.run({
        let (client, uart) = (client.clone(), uart.clone());
        async move {
            client.acquire(&uart).await.expect("it is free");
            let settings = UartSettings {
                baud: 115_200,
                data_bits: 8,
                parity: UartParity::None,
                stop_bits: 1,
            };
            client
                .uart_monitor(&uart, &settings)
                .await
                .expect("it opens")
        }
    });
    user.press(&uart);
    // What comes before the page listens is not in it, so it is repeated like a console.
    let sent = Cell::new(None::<Instant>);
    user.until("it arrives", |user| {
        if sent
            .get()
            .is_none_or(|own| own.elapsed() > Duration::from_secs(1))
        {
            technician.line.send(b"U-Boot 2024.01\r\n");
            sent.set(Some(Instant::now()));
        }
        let views = user.widgets().into_iter();
        let mut views = views.filter_map(|w| w.downcast::<gtk::TextView>().ok());
        views.any(|view| {
            let buffer = view.buffer();
            let (start, end) = buffer.bounds();
            buffer.text(&start, &end, true).contains("U-Boot 2024.01")
        })
    });
    assert!(!user.sees("Send"));
    user.expect_usable();
    user.back();

    // The session, without anything to change it.
    user.press("Pump");
    user.expect("can.monitor");
    assert!(!user.sees("Report for a client…"));
    user.expect_usable();
    user.picture("remote-session");
    drop((listening, port, shared));
}

fn ends() {
    let technician = technician();
    let shared = share_by_hand(&technician);
    let (_own, user) = assistant(&shared.code);
    let client = shared.client.clone();
    technician
        .equipment
        .run(async move { client.sharing_stop().await.expect("it stops") });
    user.expect("The access to");
    user.expect("What you see is old.");
    assert!(!user.sees("You are looking at"));
    user.expect_usable();
    user.back();
    // The code does not work any more, and was not kept.
    let widgets = user.widgets();
    let mut rows = widgets.iter().filter_map(|w| w.downcast_ref());
    let row: &adw::PasswordEntryRow = rows.next().expect("it is there");
    assert_eq!(row.text(), "");
    row.set_text("something");
    user.press("Look");
    user.expect("code");
    assert!(!user.sees("You are looking at"));
}

fn off() {
    let mut equipment = Equipment::new();
    equipment.start_simple();
    let user = User::start(&equipment, 360);
    user.press("Remote access");
    user.expect("administrator can turn on net_api");
    assert!(!user.sees("Share…"));
    // Looking at another one opens nothing here.
    assert!(user.button("Look").is_sensitive());
    user.expect_usable();
}

fn spanish() {
    let technician = technician();
    let user = User::start(&technician.equipment, 360);
    user.press("Acceso remoto");
    user.expect("No puede operar nada.");
    user.press("Compartir…");
    user.expect("Código para ver esta computadora");
    user.press("Cerrar");
    user.expect("Esta computadora está compartida.");
    user.expect_usable();
}
