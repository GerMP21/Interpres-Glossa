// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! RNF-08 and RNF-09: every screen, with everything a person may need.
//!
//! The pictures are compared with those in `tests/screenshots`. They depend on the
//! version of GTK and on the fonts, so they are only compared where these are the
//! same. `just screenshots` compares them, and `just screenshots-update` changes them.

use std::{
    cell::RefCell, env, fs, path::PathBuf, process::Command, rc::Rc, sync::Arc, time::Duration,
};

use adw::prelude::*;
use glossa::text::{gettext, language};
use gtk::gdk;
use interpres::{
    hardware::Adapters,
    logic::Source,
    sessions::{Environment, Recorder},
    sim::{AdcInput, CanBus, GpioChip, I2cBus, OneWireLine, PwmChip, SerialLine, SpiBus, adapters},
};
use interpres_common::{
    chip_words, loop_state,
    session::{Computer, Outcome, Request, Status},
};
use interpres_decoders::{current_loop::State, modbus::crc};
use interpres_testing::SIGROK;

use crate::{
    Case, ENGLISH, SPANISH,
    stage::{Equipment, User},
};

pub const CASES: &[Case] = &[
    ("tour_pictures_en", ENGLISH, || pictures(bridges)),
    ("tour_pictures_es", SPANISH, || pictures(bridges)),
    ("tour_pictures_work_en", ENGLISH, || pictures(work)),
    ("tour_pictures_work_es", SPANISH, || pictures(work)),
    ("tour_pictures_memory_en", ENGLISH, || pictures(memory)),
    ("tour_pictures_memory_es", SPANISH, || pictures(memory)),
    ("tour_pictures_i2c_en", ENGLISH, || pictures(i2c)),
    ("tour_pictures_i2c_es", SPANISH, || pictures(i2c)),
    ("tour_pictures_loop_en", ENGLISH, || pictures(current_loop)),
    ("tour_pictures_loop_es", SPANISH, || pictures(current_loop)),
    ("tour_pictures_network_en", ENGLISH, || pictures(network)),
    ("tour_pictures_network_es", SPANISH, || pictures(network)),
    ("tour_pictures_radio_en", ENGLISH, || pictures(radio)),
    ("tour_pictures_radio_es", SPANISH, || pictures(radio)),
    ("tour_pictures_pico_en", ENGLISH, || {
        pictures_of(&pico_bench(), pico)
    }),
    ("tour_pictures_pico_es", SPANISH, || {
        pictures_of(&pico_bench(), pico)
    }),
    ("tour_large_text_en", ENGLISH, large),
    ("tour_large_text_es", SPANISH, large),
    ("tour_high_contrast", ENGLISH, contrast),
    ("tour_only_keyboard", ENGLISH, keyboard),
    ("tour_announcements", ENGLISH, announcements),
    ("tour_changes_are_noticed", ENGLISH, noticed),
];

const REFERENCES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/screenshots");
const RECORDING: &str = include_str!("../../../../tests/data/machine.log");

struct Bench {
    equipment: Equipment,
    i2c: I2cBus,
    input: AdcInput,
    can: CanBus,
    line: SerialLine,
    chip: GpioChip,
}

/// Everything connected, and some recorded sessions.
fn bench() -> Bench {
    let mut equipment = Equipment::new();
    let root = equipment.bus.directory().join("sessions");
    let mut recorder = Recorder::new(root).expect("it works");
    recorder.set_environment(Environment {
        computer: Computer {
            model: Some("Bench computer".into()),
            kernel: Some("7.3.9".into()),
            architecture: Some("x86_64".into()),
        },
        flags: [("can_listen", "on"), ("ch347", "off")]
            .map(|(name, state)| (name.into(), state.into()))
            .into(),
    });
    recorder.open("Pump of client A", "test").expect("it opens");
    let request = Request {
        client: "test".into(),
        bus: "cp2112-0001/i2c".into(),
        bridge: "cp2112-0001".into(),
        operation: "i2c.write".into(),
        address: Some(0x76),
        written: "f427".into(),
        voltage_mv: Some(3300),
        ..Request::default()
    };
    let intent = recorder.intent(request).expect("it records");
    let outcome = Outcome {
        result: Status::Ok,
        read: String::new(),
        details: Default::default(),
        error: None,
        duration_us: Some(1),
    };
    recorder.result(intent, outcome).expect("it records");
    recorder
        .loss(None, "disk_too_slow", Some(7))
        .expect("it records");
    recorder.close().expect("it closes");
    drop(recorder);

    equipment.sysfs.plug_mcp2221("1-2", Some("0001"), 10);
    equipment.sysfs.plug_can("1-3", Some("0001"), 0);
    let (i2c, can, line) = (I2cBus::new(), CanBus::new(), SerialLine::new());
    i2c.add(0x50, &[]);
    i2c.add(0x76, &[(0xd0, &[0x58])]);
    let (input, chip) = (AdcInput::default(), GpioChip::new(4));
    input.set(0, 731, Some(2.0));
    equipment.sysfs.plug_spi("1-5", Some("0001"), 0, 1);
    equipment.sysfs.plug_analyzer("1-6", true);
    equipment.sysfs.plug_infrared("1-7", Some("0001"), 0);
    equipment.sysfs.plug_receiver("1-8", "00000001", None);
    let radio = crate::spectrum::receiver(&equipment, "presses");
    let lora = crate::lora::reader(&equipment, "once");
    let spi = SpiBus::memory(crate::spi::memory(64 * 1024));
    let samples = equipment.bus.directory().join("samples");
    let mut signals = crate::logic::traffic();
    signals.wait(1_000_000);
    std::fs::write(&samples, &signals.samples).expect("it is written");
    let driver = format!("x-file:{}", samples.display());
    let (bus, port) = (can.clone(), line.clone());
    let adapters = Adapters {
        can: Arc::new(move |_| Box::new(bus.clone())),
        uart: Arc::new(move |_| port.adapter()),
        radio,
        lora,
        spi: Arc::new(move |_| spi.adapter()),
        logic: Arc::new(move |_| {
            Ok(Source {
                program: SIGROK.into(),
                driver: driver.clone(),
                board: None,
            })
        }),
        ..adapters(&i2c, &chip, &input)
    };
    equipment.start(
        "can_listen = true\nmodbus_read = true\nnet_api = true\nir = true\n\
         radio_spectrum = true\nradio_sensors = true\nlora_sensors = true",
        adapters,
    );
    Bench {
        equipment,
        i2c,
        input,
        can,
        line,
        chip,
    }
}

/// Visits every screen, in the language of the process.
fn tour(bench: &Bench, user: &User, look: Look<'_>) {
    bridges(bench, user, look);
    work(bench, user, look);
    memory(bench, user, look);
    i2c(bench, user, look);
    current_loop(bench, user, look);
    network(bench, user, look);
    radio(bench, user, look);
}

type Look<'a> = &'a dyn Fn(&str);

/// How to connect a loop, and its states.
fn current_loop(bench: &Bench, user: &User, look: Look<'_>) {
    let press = |text: &str| user.press(&gettext(text));
    let set = |title: &str, text: &str| user.entry(&gettext(title)).set_text(text);
    press("Analog inputs");
    user.expect("731");
    press("Measure a loop…");
    look("loop-before");
    press("It is connected like this");
    set("Resistor, in ohms", "100");
    set("Tolerance of the resistor in %, optional", "1");
    set("Its value with 4 mA, optional", "0");
    set("Its value with 20 mA, optional", "10");
    set("Its unit, optional", "bar");
    for (raw, state, name) in [
        (600, State::Normal, "loop-normal"),
        (175, State::Fault, "loop-fault"),
        (1, State::Open, "loop-open"),
        (1023, State::Saturated, "loop-saturated"),
    ] {
        bench.input.set(0, raw, Some(2.0));
        press("Measure the loop");
        user.expect(loop_state(state, None, language()).0);
        user.until("it can measure again", |user| {
            user.button(&gettext("Measure the loop")).is_sensitive()
        });
        look(name);
    }
    user.back();
}

/// The map, a known chip and a write.
fn i2c(bench: &Bench, user: &User, look: Look<'_>) {
    let press = |text: &str| user.press(&gettext(text));
    let expect = |text: &str| user.expect(&gettext(text));
    user.press("I2C");
    press("Scan the bus");
    user.expect("76\n●");
    look("i2c");
    user.press("76\n●");
    press("Read from the device");
    expect("History");
    // It has the time, so its picture would always be different.
    user.expect_usable();
    press("Write");
    look("i2c-write");

    press("Read");
    crate::i2c::add_words(&bench.i2c);
    let address = user.entry(&gettext("Address, hexadecimal"));
    address.set_text("40");
    user.press("INA219");
    let shunt = chip_words("Shunt resistor", language());
    user.entry(&format!("{shunt}, Ω")).set_text("0.1");
    user.press_nth(&gettext("Read values"), 1);
    user.expect("100.00 mA");
    look("i2c-chip");
    user.back();
}

/// What a bridge does.
fn bridges(bench: &Bench, user: &User, look: Look<'_>) {
    let press = |text: &str| user.press(&gettext(text));
    let expect = |text: &str| user.expect(&gettext(text));
    let look = |name: &str| {
        // A failure must say where it was.
        println!("at {name}");
        look(name);
    };
    user.expect("mcp2221-0001");
    look("home");
    press("Choose by protocol");
    look("protocols");
    user.back();

    user.press("GPIO");
    expect("Input, low");
    look("gpio");
    user.back();
    press("Analog inputs");
    user.expect("731");
    look("adc");
    user.back();

    press("Infrared");
    expect("This device receives and sends.");
    look("infrared");
    user.back();

    press("Serial port");
    look("uart-settings");
    user.open_settings();
    look("uart-open-settings");
    user.close_settings();
    // What is sent before the port is open would be lost.
    bench.line.greet(b"U-Boot 2024.01\r\nHit any key\r\n");
    press("Listen");
    user.until("it arrives", |user| {
        user.widgets()
            .iter()
            .filter_map(|w| w.downcast_ref::<gtk::TextView>())
            .any(|view| {
                let buffer = view.buffer();
                let (start, end) = buffer.bounds();
                buffer.text(&start, &end, true).contains("Hit any key")
            })
    });
    look("uart");
    press("Show when each line started to arrive");
    // The times are different every time.
    user.expect_usable();
    press("Show when each line started to arrive");
    user.back();

    press("Choose by protocol");
    user.press("Modbus RTU");
    user.press("mcp2221-0001/uart0");
    look("modbus-settings");
    press("Listen");
    expect("Listening: sends nothing");
    let frame = |content: &[u8]| [content, &crc(content)].concat();
    bench.line.send(&frame(&[1, 3, 0, 100, 0, 1]));
    bench.line.send(&frame(&[1, 3, 2, 0x08, 0xfc]));
    user.expect("1: 100 = 2300");
    look("modbus-heard");
    press("Read");
    look("modbus-read");
    press("Read: transmits…");
    expect("Send requests on the network?");
    look("modbus-question");
    press("Cancel");
    user.back();
}

/// A machine, the scripts, the sessions and the settings. The parts are apart because
/// together they take long.
fn work(bench: &Bench, user: &User, look: Look<'_>) {
    let press = |text: &str| user.press(&gettext(text));
    let expect = |text: &str| user.expect(&gettext(text));
    let look = |name: &str| {
        println!("at {name}");
        look(name);
    };
    press("CAN, J1939, ISOBUS");
    look("can-settings");
    press("Listen");
    let confirmed = gettext("Listen-only, confirmed · {speed} kbit/s");
    user.expect(confirmed.split('{').next().expect("it has a start"));
    for frame in RECORDING.lines() {
        bench
            .can
            .send(frame.rsplit(' ').next().expect("it has one"));
    }
    user.expect("60 kPa");
    user.expect("150");
    // New rows look different for a moment.
    user.wait(Duration::from_secs(4));
    look("can-values");
    for (tab, name) in [
        ("Faults", "can-faults"),
        ("Devices", "can-devices"),
        ("Traffic", "can-traffic"),
    ] {
        press(tab);
        look(name);
    }
    user.back();

    press("Scripts");
    look("scripts");
    press("New script…");
    look("scripts-name");
    press("Cancel");
    user.back();

    press("Sessions");
    user.expect("Pump of client A");
    look("sessions");
    user.press("Pump of client A");
    expect("Report for a client…");
    look("session");
    press("Equipment and settings");
    look("session-equipment");
    press("Equipment and settings");
    press("Report for a client…");
    look("report");
    user.back();

    crate::settings::open(user);
    look("settings");
    press("CAN, J1939 and ISOBUS");
    look("settings-flag");
    user.back();
}

/// The memory of a board and the logic analyzer.
fn memory(_: &Bench, user: &User, look: Look<'_>) {
    let press = |text: &str| user.press(&gettext(text));
    let look = |name: &str| {
        println!("at {name}");
        look(name);
    };
    user.press("SPI");
    look("spi");
    press("Identify the memory");
    user.press("3.3 V");
    user.expect("EF 40 13");
    look("spi-identified");
    press("Console");
    look("spi-console");
    user.back();

    press("Logic analyzer");
    press("Prepare the analyzer");
    user.expect("D7");
    look("logic");
    press("Capture");
    user.press("3.3 V");
    user.expect("captura-1.sr");
    press("Decode");
    user.expect("10 ");
    press("Nobody answered");
    look("logic-decoded");
    user.back();
}

/// The receiver, which is apart because the others already take long.
fn radio(_: &Bench, user: &User, look: Look<'_>) {
    let press = |text: &str| user.press(&gettext(text));
    let look = |name: &str| {
        println!("at {name}");
        look(name);
    };
    press("Radio spectrum");
    press("Prepare the receiver");
    user.expect("Fitipower FC0013");
    look("spectrum");
    press("Start");
    // It ends by itself, so that every picture has the same sweeps.
    user.expect("espectro-1.csv");
    user.press("433.917969 MHz · 10.2 dB");
    look("spectrum-measured");
    user.back();
    press("Radio sensors");
    press("Prepare the receiver");
    user.expect("433.92 MHz");
    look("sensors");
    press("Start");
    // Its last value, so that every picture has the same ones.
    user.expect("20.5 °C");
    user.press("Nexus-TH/92:1");
    user.expect(&gettext("Chosen to be saved"));
    look("sensors-heard");
    press("Stop");
    // How many arrived until now depends on the moment.
    let others = gettext("Messages of sensors that you did not choose: {n}.");
    user.expect(others.split("{n}").next().expect("it has a start"));
    user.back();
    press("Choose by protocol");
    press("LoRa sensors");
    user.press("mcp2221-0001/uart0");
    press("Look at the board");
    user.expect("LONG_FAST, slot 20");
    look("lora");
    press("Start");
    user.expect("21.5 °C");
    user.press("Roof (!a1b2c3d4)");
    user.expect(&gettext("Chosen to be saved"));
    look("lora-heard");
    press("Stop");
    let others = gettext("Messages of nodes that you did not choose: {n}.");
    user.expect(others.split("{n}").next().expect("it has a start"));
    user.back();
}

/// What the computer does without a bridge.
fn network(bench: &Bench, user: &User, look: Look<'_>) {
    let press = |text: &str| user.press(&gettext(text));
    let look = |name: &str| {
        println!("at {name}");
        look(name);
    };
    press("Bluetooth LE");
    press("Look for devices");
    user.expect(&gettext("Looking for devices…"));
    bench
        .equipment
        .announce("C4:11:22:33:44:55", Some("Station"), -48);
    user.expect("-48 dBm");
    look("ble");
    user.press("Station");
    user.expect("Battery Level");
    look("ble-device");
    user.back();
    user.back();

    user.press("WiFi");
    press("Look for networks");
    user.expect("88 %");
    look("wifi");
    user.back();

    user.press("UDP, TCP");
    look("network");
    user.back();

    user.press("Modbus TCP");
    user.entry(&gettext("Address, such as 192.168.1.50"))
        .set_text("192.168.1.50");
    user.expect("interpres-cli modbus tcp read 192.168.1.50");
    look("modbus-tcp");
    user.back();

    press("Remote access");
    look("remote");
    user.back();
}

/// They fade some time after the window changes its size, so whether they are in a
/// picture would depend on the speed of the computer.
fn hide_scrollbars() {
    let style = gtk::CssProvider::new();
    style.load_from_string("scrollbar { opacity: 0; }");
    gtk::style_context_add_provider_for_display(
        &gdk::Display::default().expect("there is a display"),
        &style,
        gtk::STYLE_PROVIDER_PRIORITY_USER,
    );
}

fn pictures(visit: fn(&Bench, &User, Look<'_>)) {
    pictures_of(&bench(), visit);
}

/// Only a Raspberry Pi Pico, since its names would hide the ones of the others.
fn pico_bench() -> Bench {
    let mut equipment = Equipment::new();
    equipment.sysfs.plug_pico("1-2", "0015", 0);
    let drivers = ["pico-i2c", "dln2-spi", "pico-gpio", "pico-adc"];
    equipment.sysfs.load_pico("1-2", drivers, 9);
    equipment.sysfs.pico_i2c("1-2", "pico-i2c2-1-2", 10);
    equipment.sysfs.pico_edges("1-2", 0);
    equipment.sysfs.pico_onewire("1-2", Some(1));
    equipment.sysfs.pico_pwm("1-2", true);
    let pwm = PwmChip::default();
    let line = OneWireLine::default();
    line.thermometer([0x28, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x9e], 344);
    let input = AdcInput::default();
    for channel in 0..4 {
        input.set(channel, 1000 * i64::from(channel), Some(0.805_664_062));
    }
    let (i2c, chip) = (I2cBus::new(), GpioChip::new(29));
    let adapters = Adapters {
        logic: crate::logic::board(&equipment, "board"),
        onewire: Arc::new(move |_| Box::new(line.clone())),
        pwm: Arc::new(move |_| Box::new(pwm.adapter())),
        ..adapters(&i2c, &chip, &input)
    };
    equipment.start("pico = true", adapters);
    Bench {
        equipment,
        i2c,
        input,
        can: CanBus::new(),
        line: SerialLine::new(),
        chip,
    }
}

/// Its notice, its pins and what it keeps for itself.
fn pico(bench: &Bench, user: &User, look: Look<'_>) {
    let press = |text: &str| user.press(&gettext(text));
    let in_use = |by: &str| gettext("In use by {program}").replace("{program}", &gettext(by));
    user.expect("Pico USB I/O Board");
    look("pico");
    press("Details and limits");
    user.expect("i2c second bus");
    look("pico-limits");
    press("Details and limits");
    user.press("GPIO");
    for by in ["the I2C bus", "the SPI bus", "the serial ports"] {
        user.expect(&in_use(by));
    }
    look("pico-gpio");
    user.press_nth(&gettext("Input, low"), 0);
    press("Watch its edges");
    press("Watch the edges");
    user.until("it watches", |_| bench.chip.is_watched());
    bench.chip.drive(2, true);
    bench.chip.drop_edges(2, 20);
    bench.chip.drive(2, false);
    let lost = gettext("lost by Linux: {n}").replace("{n}", "20");
    user.expect(&lost);
    bench.equipment.sysfs.pico_edges("1-2", 3);
    let lost = gettext("times that the bridge lost some: {n}").replace("{n}", "3");
    user.expect(&lost);
    look("pico-edges");
    press("Stop watching");
    user.until("it stops", |_| !bench.chip.is_watched());
    user.back();
    press("Analog inputs");
    let pin = gettext("Channel {channel} is {pin}.");
    user.expect(&pin.replace("{channel}", "2").replace("{pin}", "GP28"));
    look("pico-adc");
    user.back();
    press("Logic analyzer");
    press("Prepare the analyzer");
    user.expect(&gettext("Wait for some levels"));
    crate::logic::wait_for_levels(user);
    look("pico-trigger");
    user.back();
    user.press("1-Wire");
    let search = gettext("Look for devices");
    user.until("the bus is known", |user| {
        user.button(&search).is_sensitive()
    });
    user.press(&search);
    user.press("3.3 V");
    user.expect("28-060504030201");
    press("Measure");
    user.expect("21.5000 °C");
    look("pico-onewire");
    user.back();
    user.press("PWM");
    let shared = gettext("same period as channel {channel}").replace("{channel}", "1");
    let channel = gettext("Channel {channel} · {pin}");
    let channel = channel.replace("{channel}", "0").replace("{pin}", "GP2");
    user.press(&format!("{channel} · {shared}"));
    press("Apply");
    user.press("3.3 V");
    press("Turn on");
    user.expect(&gettext("On: {signal}").replace("{signal}", "1.5 ms"));
    look("pico-pwm");
    press("Turn off");
    user.expect(&gettext("Off"));
    user.back();
}

fn pictures_of(bench: &Bench, visit: fn(&Bench, &User, Look<'_>)) {
    let user = User::start(&bench.equipment, 360);
    hide_scrollbars();
    let language = gettext("Sessions").to_lowercase();
    let differences = RefCell::new(Vec::new());
    let compares = same_environment();
    visit(bench, &user, &|name| {
        for width in [360, 1200] {
            user.resize(width);
            user.expect_usable();
            let name = format!("{language}-{name}-{width}");
            if compares && let Err(difference) = check(&name, &user.steady_picture()) {
                differences.borrow_mut().push(difference);
            }
        }
        user.resize(360);
    });
    let differences = differences.into_inner();
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

/// Text at 200 percent in the narrowest window.
fn large() {
    let bench = bench();
    crate::stage::prepare();
    let settings = gtk::Settings::default().expect("there is a display");
    settings.set_gtk_xft_dpi(2 * 96 * 1024);
    let user = User::start(&bench.equipment, 360);
    let language = gettext("Sessions").to_lowercase();
    tour(&bench, &user, &|name| {
        user.picture(&format!("large-{language}-{name}"));
        user.expect_usable();
        user.expect_whole_actions();
    });
}

fn contrast() {
    let bench = bench();
    let user = User::start(&bench.equipment, 360);
    assert!(adw::StyleManager::default().is_high_contrast());
    tour(&bench, &user, &|name| {
        user.expect_usable();
        user.picture(&format!("contrast-{name}"));
    });
}

/// CU-02 without a pointer.
fn keyboard() {
    let bench = bench();
    let user = User::start(&bench.equipment, 360);
    user.expect("mcp2221-0001");
    let press = |text: &str| {
        let found = user.tab_to(text);
        match found.downcast_ref::<adw::ActionRow>() {
            Some(row) => ActionRowExt::activate(row),
            None => assert!(found.activate(), "it can be activated"),
        }
        user.rest();
    };
    let write = |title: &str, text: &str| {
        let field = user.tab_to(title);
        let row = field.ancestor(adw::EntryRow::static_type());
        let row = row.and_downcast::<adw::EntryRow>();
        row.expect("it is a field").set_text(text);
        user.rest();
    };
    press("I2C");
    press("Scan the bus");
    user.expect("76\n●");
    write("Address, hexadecimal", "76");
    write("Register, hexadecimal, optional", "d0");
    press("Read from the device");
    user.expect("Read from 76, register D0: 58");
    // The theme draws the focus, and nothing here may hide it. It cannot be seen in
    // these tests, because their window is never active.
    let style = include_str!("../../data/style.css");
    assert!(!style.contains("outline"), "the focus is visible");
}

fn announcements() {
    let said = Rc::new(RefCell::new(Vec::<String>::new()));
    let all = Rc::clone(&said);
    glossa::widgets::on_announcement(move |text| all.borrow_mut().push(text.to_owned()));
    let heard = |text: &str| said.borrow().iter().any(|own| own.contains(text));
    let mut bench = bench();
    let user = User::start(&bench.equipment, 360);

    // Heavy traffic: the state and the losses, not the frames.
    user.press("CAN, J1939, ISOBUS");
    user.press("Listen");
    user.until("it says the state", |_| heard("Listen-only, confirmed"));
    said.borrow_mut().clear();
    for number in 0..2000 {
        bench.can.send(&format!("0CF00400#{number:016X}"));
    }
    user.expect("Frames: 2000");
    user.rest();
    assert_eq!(*said.borrow(), [""; 0], "the data is not announced");
    for lost in 1..=20 {
        bench.can.lose(lost);
        bench.can.send("0CF00400#FFFFFFFFFFFFFFFF");
        user.turn();
    }
    user.until("it says the loss", |_| heard("Lost records"));
    user.rest();
    assert_eq!(said.borrow().len(), 1, "{:?}", said.borrow());
    user.back();

    // An error says where it was.
    user.press("I2C");
    user.entry("Address, hexadecimal").set_text("20");
    user.press("Read from the device");
    user.until("it says the error", |_| heard("Bus: mcp2221-0001/i2c"));
    bench.equipment.stop();
}

fn noticed() {
    let bench = bench();
    let user = User::start(&bench.equipment, 360);
    user.expect("mcp2221-0001");
    let before = user.steady_picture();
    assert_eq!(compare(&before, &user.steady_picture()).0, 0);
    let widgets = user.widgets();
    let mut labels = widgets
        .iter()
        .filter_map(|w| w.downcast_ref::<gtk::Label>());
    let label = labels.find(|label| label.text() == "Sessions");
    label.expect("it is there").set_label("Session");
    let after = user.steady_picture();
    let (different, _) = compare(&before, &after);
    assert!(different > TOLERANCE, "{different}");
}

/// Pixels that may differ, such as those of the edge of a letter.
const TOLERANCE: usize = 20;

/// How many pixels differ, and a picture with them in red.
fn compare(one: &gdk::Texture, other: &gdk::Texture) -> (usize, gdk::Texture) {
    let size = |texture: &gdk::Texture| (texture.width(), texture.height());
    if size(one) != size(other) {
        return (usize::MAX, other.clone());
    }
    let row = one.width() as usize * 4;
    let pixels = |texture: &gdk::Texture| {
        let mut data = vec![0; row * texture.height() as usize];
        texture.download(&mut data, row);
        data
    };
    let (one_data, mut marked) = (pixels(one), pixels(other));
    let mut different = 0;
    let (one_pixels, _) = one_data.as_chunks::<4>();
    let (marked_pixels, _) = marked.as_chunks_mut::<4>();
    for (a, b) in one_pixels.iter().zip(marked_pixels) {
        if a.iter().zip(&*b).any(|(a, b)| a.abs_diff(*b) > 16) {
            different += 1;
            *b = [0, 0, 255, 255];
        }
    }
    let marked = gdk::MemoryTexture::new(
        one.width(),
        one.height(),
        gdk::MemoryFormat::B8g8r8a8Premultiplied,
        &gtk::glib::Bytes::from_owned(marked),
        row,
    );
    (different, marked.upcast())
}

fn updating() -> bool {
    env::var_os("UPDATE_SCREENSHOTS").is_some()
}

/// Compares a picture with its reference, or replaces it if someone asked.
fn check(name: &str, now: &gdk::Texture) -> Result<(), String> {
    let path = PathBuf::from(REFERENCES).join(format!("{name}.png"));
    let different = match gdk::Texture::from_filename(&path) {
        Ok(reference) => compare(&reference, now),
        Err(_) => (usize::MAX, now.clone()),
    };
    if different.0 <= TOLERANCE {
        return Ok(());
    }
    if updating() {
        now.save_to_png(&path).expect("it is written");
        return Ok(());
    }
    let directory = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("screenshots");
    fs::create_dir_all(&directory).expect("it is written");
    let (new, marked) = (
        directory.join(format!("{name}.png")),
        directory.join(format!("{name}-changes.png")),
    );
    now.save_to_png(&new).expect("it is written");
    different.1.save_to_png(&marked).expect("it is written");
    Err(format!("{name} changed: see {}", marked.display()))
}

/// What the look of the letters depends on.
fn environment() -> String {
    let font = |name: &str| {
        let output = Command::new("fc-match")
            .args([name, "--format=%{fullname} %{fontversion}"])
            .output();
        let output = output.expect("fontconfig is installed");
        String::from_utf8_lossy(&output.stdout).into_owned()
    };
    format!(
        "GTK {}.{}.{}\nlibadwaita {}.{}.{}\n{}\n{}\n",
        gtk::major_version(),
        gtk::minor_version(),
        gtk::micro_version(),
        adw::major_version(),
        adw::minor_version(),
        adw::micro_version(),
        font("Adwaita Sans"),
        font("Adwaita Mono"),
    )
}

fn same_environment() -> bool {
    let path = PathBuf::from(REFERENCES).join("environment.txt");
    let now = environment();
    if updating() {
        fs::create_dir_all(REFERENCES).expect("it is written");
        fs::write(path, now).expect("it is written");
        return true;
    }
    let same = fs::read_to_string(path).is_ok_and(|saved| saved == now);
    if !same {
        println!("the pictures are NOT compared, because they were made with other versions");
    }
    same
}
