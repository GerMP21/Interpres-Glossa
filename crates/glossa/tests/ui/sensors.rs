// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Reading radio sensors with the simulated receiver.

use std::{cell::RefCell, fs, rc::Rc};

use adw::prelude::*;
use glossa::sensors::{List, MOST_SENSORS};
use interpres::{hardware::Adapters, sim::I2cBus};
use interpres_client::{RadioMessage, SensorKey, SensorReading, SensorValue};

use crate::{
    Case, ENGLISH, SPANISH,
    spectrum::receiver,
    stage::{Equipment, Stand, User},
};

pub const CASES: &[Case] = &[
    ("sensors_are_chosen_and_saved", ENGLISH, whole),
    ("sensors_own_frequency_and_errors", ENGLISH, errors),
    ("sensors_in_memory_are_bounded", ENGLISH, bounded),
    ("sensors_in_spanish", SPANISH, spanish),
];

fn open(behavior: &str, width: i32) -> (Equipment, User) {
    let mut equipment = Equipment::new();
    equipment.sysfs.plug_receiver("1-3", "00000001", None);
    let adapters = Adapters {
        radio: receiver(&equipment, behavior),
        ..I2cBus::new().adapters()
    };
    equipment.start("radio_sensors = true\n", adapters);
    let user = User::start(&equipment, width);
    (equipment, user)
}

fn switch(user: &User, sensor: &str) -> gtk::Switch {
    let widgets = user.widgets().into_iter();
    let mut rows = widgets.filter_map(|widget| widget.downcast::<adw::ActionRow>().ok());
    let row = rows.find(|row| row.title() == sensor).expect("it is there");
    let switch = row.activatable_widget().and_downcast::<gtk::Switch>();
    switch.expect("it can be chosen")
}

/// The one of the sensor that is chosen, which changes with each message.
fn temperature(user: &User) -> Option<String> {
    let texts = user.texts().into_iter();
    texts
        .filter_map(|text| text.split_once(" · humidity").map(|(own, _)| own.into()))
        .next()
}

fn whole() {
    let (_equipment, user) = open("good", 360);
    user.press("Radio sensors");
    user.expect("It only receives.");
    user.press("Prepare the receiver");
    user.expect("Fitipower FC0013");
    user.expect_usable();
    // Nothing has to be written.
    user.press("Start");
    user.expect("Nexus-TH/92:1");
    user.expect("Acme-Tire/5ec7e7");
    user.expect("humidity 40 %");
    user.expect("Unverified: nothing proves");
    user.expect("Its content was checked: CRC");
    user.expect("Battery: not reported");
    user.expect("Heard, but not a sensor");
    for text in ["987654", "987655", "c0dec0de", "Chosen to be saved"] {
        assert!(!user.sees(text), "{text}");
    }
    user.expect_usable();
    switch(&user, "Nexus-TH/92:1").set_active(true);
    user.expect("Chosen to be saved");
    user.expect("Not chosen, so it is not saved");
    assert!(!switch(&user, "Acme-Tire/5ec7e7").is_active());
    // More messages, and still one row for each one. The first one that arrives can be
    // from before the choice.
    for _ in 0..2 {
        let before = temperature(&user);
        user.until("another message arrives", |user| {
            temperature(user) != before
        });
    }
    let rows = user.widgets().into_iter();
    let rows = rows.filter_map(|widget| widget.downcast::<adw::ActionRow>().ok());
    assert_eq!(
        rows.filter(|row| row.title().starts_with("Nexus")).count(),
        1
    );
    user.press("Stop");
    user.expect("INCOMPLETE:");
    user.expect("sensores-radio-1.jsonl of the session");
    user.expect("Messages of sensors that you did not choose:");
    user.until("it can start again", |user| {
        user.button("Prepare the receiver").is_sensitive()
    });
    assert!(!switch(&user, "Nexus-TH/92:1").is_sensitive());
    // The next one starts without any.
    user.press("Start");
    // The list of the last one stays until the daemon answers.
    user.expect("Stop");
    user.expect("Nexus-TH/92:1");
    assert!(!switch(&user, "Nexus-TH/92:1").is_active());
    user.back();
    user.expect("Radio sensors");
}

fn errors() {
    let (equipment, user) = open("silent", 360);
    user.press("Radio sensors");
    user.press("Prepare the receiver");
    user.press("Another frequency");
    user.press("Start");
    user.expect("Write the frequency of the sensor in MHz");
    user.entry("Frequency, in MHz").set_text("2400");
    user.press("Start");
    user.expect("The details say what the limit is.");
    user.entry("Frequency, in MHz").set_text("868,3");
    user.press("Start");
    user.expect("No sensor was heard yet.");
    let programs = equipment.bus.directory().join("programs");
    let asked = fs::read_to_string(programs.join("arguments")).expect("it exists");
    assert!(asked.contains("-f 868300000 -s 1024000 -F json"), "{asked}");
    user.press("Stop");
    user.expect("Nothing was heard at 868.3 MHz.");
    fs::write(programs.join("behavior"), "ends").expect("it is written");
    user.until("it can start again", |user| {
        user.button("Prepare the receiver").is_sensitive()
    });
    user.press("Start");
    user.expect("async read stalled");
    user.expect("INCOMPLETE: 0 messages saved.");
    user.expect_no_overflow();
}

fn message(number: usize) -> RadioMessage {
    RadioMessage {
        level_db: Some(-3.5),
        sensor: Some(SensorReading {
            key: SensorKey {
                model: "Example".into(),
                id: number.to_string(),
                channel: String::new(),
            },
            values: vec![SensorValue {
                name: "temperature".into(),
                value: 21.0,
                unit: "°C".into(),
            }],
            battery: None,
            check: Some("CRC".into()),
            saved: number == 0,
        }),
    }
}

fn bounded() {
    crate::stage::prepare();
    let asked = Rc::new(RefCell::new(Vec::new()));
    let own = Rc::clone(&asked);
    let list = List::new(Some(Rc::new(move |key: SensorKey, saved| {
        own.borrow_mut().push((key.id, saved));
    })));
    let user = Stand::new(&list.root, 360);
    for number in 0..1000 {
        list.add(message(number));
    }
    user.rest();
    assert_eq!(list.len(), MOST_SENSORS);
    // The saved one stays although it is the oldest.
    for text in ["Example/0", "Example/999", "left the list: 900."] {
        user.expect(text);
    }
    assert!(!user.sees("Example/500"));
    // Showing them asked for nothing.
    assert!(asked.borrow().is_empty());
    user.press("Example/999");
    assert_eq!(*asked.borrow(), [("999".to_owned(), true)]);
}

fn spanish() {
    let (_equipment, user) = open("presses", 360);
    user.press("Sensores de radio");
    user.press("Preparar el receptor");
    user.press("Iniciar");
    user.expect("temperatura 20.5 °C · humedad 40 %");
    user.expect("Batería: no informada");
    user.expect("Sin verificar: nada prueba");
    user.expect("No elegido, así que no se guarda");
    user.expect_usable();
    user.expect_whole_actions();
}
