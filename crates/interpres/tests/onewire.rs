// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! 1-Wire through the API, with simulated thermometers.

mod common;

use std::sync::Arc;

use common::{client, serve_with_polkit};
use interpres::sim::{I2cBus, OneWireLine};
use interpres_client::{Client, ErrorCode};
use interpres_testing::{Answer, Bus, Polkit, Sysfs};
use tokio::sync::mpsc::Sender;

const LINE: &str = "pico-e660/onewire";
const WARM: [u8; 8] = [0x28, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x9e];
const COLD: [u8; 8] = [0x28, 0xff, 0x64, 0x01, 0x02, 0x03, 0x04, 0xb2];
const WARM_TEXT: &str = "28-060504030201";
const COLD_TEXT: &str = "28-0403020164ff";

struct Setup {
    bus: Bus,
    client: Client,
    polkit: Polkit,
    _sysfs: Sysfs,
    _service: Sender<()>,
}

/// A line with two thermometers, at 21.5 °C and -10.125 °C.
fn line() -> OneWireLine {
    let line = OneWireLine::default();
    line.thermometer(WARM, 344);
    line.thermometer(COLD, -162);
    line
}

async fn setup(line: &OneWireLine) -> Setup {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_pico("1-2", "0015", 0);
    let drivers = ["pico-i2c", "dln2-spi", "pico-gpio", "pico-adc"];
    sysfs.load_pico("1-2", drivers, 9);
    sysfs.pico_onewire("1-2", Some(1));
    let mut adapters = I2cBus::new().adapters();
    let line = line.clone();
    adapters.onewire = Arc::new(move |_| Box::new(line.clone()));
    let (service, polkit) = serve_with_polkit(&bus, &sysfs, "pico = true", adapters).await;
    let client = client(&bus).await;
    client.acquire(LINE).await.expect("it is free");
    Setup {
        bus,
        client,
        polkit,
        _sysfs: sysfs,
        _service: service,
    }
}

async fn ready(line: &OneWireLine) -> Setup {
    let setup = setup(line).await;
    let voltage = setup.client.declare_voltage(LINE, 3300).await;
    voltage.expect("it is the one of the board");
    setup
}

impl Setup {
    fn file(&self, name: &str) -> String {
        let sessions = std::fs::read_dir(self.bus.directory().join("sessions")).expect("exists");
        sessions
            .map(|session| {
                let path = session.expect("it is readable").path().join(name);
                std::fs::read_to_string(path).unwrap_or_default()
            })
            .collect()
    }
}

#[tokio::test]
async fn two_thermometers_are_found_and_measured_once() {
    let line = line();
    let setup = ready(&line).await;
    let status = setup.client.onewire_describe(LINE).await.expect("it is on");
    assert!(status.on && status.problem.is_empty(), "{status:?}");
    assert!(line.log().is_empty() && setup.polkit.confirmations().is_empty());

    let found = setup.client.onewire_search(LINE).await.expect("allowed");
    let found: Vec<_> = found
        .devices
        .iter()
        .map(|own| {
            (
                own.number.as_str(),
                own.family,
                own.valid,
                own.model.as_str(),
            )
        })
        .collect();
    let thermometer = |number| (number, 0x28, true, "DS18B20");
    assert_eq!(found, [thermometer(WARM_TEXT), thermometer(COLD_TEXT)]);

    let cold = setup.client.onewire_measure(LINE, COLD_TEXT).await;
    let cold = cold.expect("it answers");
    assert_eq!((cold.celsius, cold.resolution_bits), (-10.125, 12));
    assert!(!cold.may_be_initial);
    assert_eq!(cold.memory[..2], [0x5e, 0xff]);
    // Always with its number, so two devices never answer at once.
    let commands = [
        "reset 5528ff6401020304b244 r:0",
        "reset 5528ff6401020304b2be r:9",
    ];
    assert_eq!(line.log(), [&["search"], &commands[..]].concat());
    assert_eq!(setup.polkit.confirmations().len(), 1, "one for the session");

    let writes = setup.file("escrituras.log");
    for operation in ["onewire.search", "onewire.measure"] {
        assert_eq!(writes.matches(operation).count(), 1, "{writes}");
    }
    let records = setup.file("transacciones.jsonl");
    assert!(records.contains("5528ff6401020304b2445528"), "{records}");
    assert!(records.contains("\"celsius\":-10.125"), "{records}");
}

#[tokio::test]
async fn nothing_is_sent_without_a_voltage_or_a_permission() {
    let line = line();
    let setup = setup(&line).await;
    let error = setup.client.onewire_measure(LINE, WARM_TEXT).await;
    let error = error.expect_err("no voltage was declared");
    assert_eq!(error.code, ErrorCode::VoltageRequired);
    let error = setup.client.declare_voltage(LINE, 5000).await;
    assert!(error.is_err(), "the board drives 3.3 V");

    let voltage = setup.client.declare_voltage(LINE, 3300).await;
    voltage.expect("it is the one of the board");
    setup.polkit.answer(Answer::Decline);
    for error in [
        setup.client.onewire_search(LINE).await.map(|_| ()),
        setup
            .client
            .onewire_measure(LINE, WARM_TEXT)
            .await
            .map(|_| ()),
    ] {
        let error = error.expect_err("the user declined");
        assert_eq!(error.code, ErrorCode::PermissionDenied);
    }
    // These are refused before asking.
    let asked = setup.polkit.confirmations().len();
    for number in ["10-000000000001", "28-1", "all"] {
        let error = setup.client.onewire_measure(LINE, number).await;
        let error = error.expect_err("it cannot be read");
        assert_eq!(error.code, ErrorCode::Unsupported, "{error}");
    }
    assert_eq!(setup.polkit.confirmations().len(), asked);
    assert!(line.log().is_empty(), "{:?}", line.log());
}

#[tokio::test]
async fn doubtful_answers_have_no_temperature() {
    let line = line();
    let shorted = [0x28, 0, 0, 0, 0, 0, 1, 0];
    line.add(shorted, [0; 9]);
    line.thermometer([0x28, 0, 0, 0, 0, 0, 2, 0], 85 * 16);
    let mut corrupt = [0x58, 0x01, 0x4b, 0x46, 0x7f, 0xff, 0x0c, 0x10, 0xc2];
    corrupt[0] = 0x59;
    line.add([0x28, 0, 0, 0, 0, 0, 3, 0], corrupt);
    let numbers = ["28-010000000000", "28-020000000000", "28-030000000000"];
    // The CRC of each number is calculated from its text.
    for number in numbers {
        let own: interpres_decoders::onewire::Number = number.parse().expect("valid");
        let wire = own.to_wire();
        match wire[6] {
            1 => line.add(wire, [0; 9]),
            2 => line.thermometer(wire, 85 * 16),
            _ => line.add(wire, corrupt),
        }
    }
    let setup = ready(&line).await;
    let measure = |number| setup.client.onewire_measure(LINE, number);
    let error = measure(numbers[0]).await.expect_err("only zeros");
    assert_eq!(error.code, ErrorCode::BusFailure);
    assert!(error.message.contains("shorted"), "{error}");
    let initial = measure(numbers[1]).await.expect("it can be real");
    assert!(initial.may_be_initial);
    assert_eq!(initial.celsius, 85.0);
    let error = measure(numbers[2]).await.expect_err("it is corrupt");
    assert_eq!(error.code, ErrorCode::BusFailure);
    assert!(error.message.contains("read: 59 01"), "{error}");
    let error = measure("28-040000000000")
        .await
        .expect_err("it is not there");
    assert_eq!(error.code, ErrorCode::NoResponse);
    assert!(error.message.contains("only ones"), "{error}");
}

#[tokio::test]
async fn a_device_that_leaves_is_not_asked_again() {
    let line = line();
    line.leave_after(1);
    let setup = ready(&line).await;
    let error = setup.client.onewire_measure(LINE, WARM_TEXT).await;
    let error = error.expect_err("it left while it measured");
    assert_eq!(error.code, ErrorCode::NoResponse);
    assert!(error.action.contains("pull-up"), "{error}");
    assert_eq!(line.log().len(), 2, "one attempt: {:?}", line.log());

    let nobody = setup.client.onewire_search(LINE).await.expect("it ends");
    assert!(nobody.devices.is_empty());
    let error = setup.client.onewire_measure(LINE, WARM_TEXT).await;
    error.expect_err("nobody is there");
    assert_eq!(
        line.log().len(),
        4,
        "the reading is not sent without a measurement"
    );
}

#[tokio::test]
async fn a_bus_that_cannot_be_used_says_why() {
    let line = line();
    let setup = setup(&line).await;
    line.turn(false);
    let status = setup.client.onewire_describe(LINE).await.expect("answers");
    assert!(
        !status.on && status.switch.ends_with("onewire"),
        "{status:?}"
    );
    line.turn(true);
    line.refuse("This kernel does not let programs use 1-Wire");
    let status = setup.client.onewire_describe(LINE).await.expect("answers");
    assert!(status.on && status.problem.contains("kernel"), "{status:?}");
}
