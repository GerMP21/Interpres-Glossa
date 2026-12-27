// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! I2C through the API, with a simulated bus.

mod common;

use common::{client, serve};
use interpres::{
    sessions::format::{Line, Record, Status, read_transactions},
    sim::I2cBus,
};
use interpres_client::{ErrorCode, I2cMethod, I2cReadRequest};
use interpres_testing::{Bus, Sysfs};
use rustix::io::Errno;

const MCP2221: &str = "mcp2221-usb1-2/i2c";
const CP2112: &str = "cp2112-usb1-3/i2c";
const CHIP_ID: I2cReadRequest = I2cReadRequest {
    address: 0x76,
    register: 0xd0,
    register_bytes: 1,
    length: 2,
    clock_hz: 0,
};

fn devices() -> (Bus, Sysfs, I2cBus) {
    let sysfs = Sysfs::new();
    sysfs.plug_mcp2221("1-2", None, 8);
    sysfs.plug_cp2112("1-3", None, 9);
    let i2c = I2cBus::new();
    i2c.add(0x76, &[(0xd0, &[0x60, 0x58])]);
    (Bus::start_for_current_user(), sysfs, i2c)
}

fn recorded(bus: &Bus) -> Vec<Line> {
    let mut sessions = std::fs::read_dir(bus.directory().join("sessions")).expect("it exists");
    let session = sessions
        .next()
        .expect("there is one")
        .expect("it is readable");
    read_transactions(&session.path()).expect("it is valid").0
}

#[tokio::test]
async fn a_scan_and_a_read_are_returned_and_recorded() {
    let (bus, sysfs, i2c) = devices();
    let _service = serve(&bus, &sysfs, "", i2c.adapters()).await;
    let client = client(&bus).await;
    client.acquire(MCP2221).await.expect("it is free");

    let scan = client.i2c_scan(MCP2221).await.expect("it works");
    assert_eq!(scan.present, [0x76]);
    let data = client.i2c_read(MCP2221, CHIP_ID).await.expect("it reads");
    assert_eq!((data.data, data.method), (vec![0x60, 0x58], I2cMethod::Raw));

    let lines = recorded(&bus);
    assert_eq!(lines.len(), 2);
    let Record::Operation {
        request, outcome, ..
    } = &lines[1].record
    else {
        panic!("it is an operation");
    };
    assert_eq!(request.operation, "i2c.read");
    assert_eq!(request.address, Some(0x76));
    assert_eq!(request.bridge, "mcp2221-usb1-2");
    assert!(request.client.contains("PID"), "{}", request.client);
    assert_eq!(
        (request.written.as_str(), outcome.read.as_str()),
        ("d0", "6058")
    );
    assert_eq!(outcome.result, Status::Ok);
}

#[tokio::test]
async fn nothing_reaches_a_bus_that_was_not_acquired_or_cannot_do_it() {
    let (bus, sysfs, i2c) = devices();
    let _service = serve(&bus, &sysfs, "", i2c.adapters()).await;
    let client = client(&bus).await;
    let error = client.i2c_read(CP2112, CHIP_ID).await;
    assert_eq!(error.expect_err("not its own").code, ErrorCode::NotAcquired);

    client.acquire(CP2112).await.expect("it is free");
    let long = I2cReadRequest {
        length: 600,
        ..CHIP_ID
    };
    let error = client.i2c_read(CP2112, long).await.expect_err("too long");
    assert_eq!(error.code, ErrorCode::Unsupported);
    assert!(error.message.contains("512"), "{error}");

    // Another protocol of the same bridge.
    let gpio = "mcp2221-usb1-2/gpio";
    client.acquire(gpio).await.expect("it is free");
    let error = client.i2c_scan(gpio).await.expect_err("it is not I2C");
    assert_eq!(error.code, ErrorCode::Unsupported);
    assert_eq!(i2c.log(), Vec::<String>::new());
}

#[tokio::test]
async fn silence_and_a_failing_bus_are_different_errors() {
    let (bus, sysfs, i2c) = devices();
    let _service = serve(&bus, &sysfs, "", i2c.adapters()).await;
    let client = client(&bus).await;
    client.acquire(MCP2221).await.expect("it is free");
    let nobody = I2cReadRequest {
        address: 0x20,
        ..CHIP_ID
    };
    let error = client.i2c_read(MCP2221, nobody).await.expect_err("silence");
    assert_eq!(error.code, ErrorCode::NoResponse);
    assert_eq!(error.errno, Some(Errno::NXIO.raw_os_error()));

    i2c.fail_with(Some(Errno::IO));
    let error = client.i2c_scan(MCP2221).await.expect_err("it fails");
    assert_eq!(error.code, ErrorCode::BusFailure);
    let failed = |line: &Line| {
        matches!(&line.record, Record::Operation { outcome, .. }
            if outcome.result == Status::Error && outcome.read.is_empty())
    };
    assert!(recorded(&bus).iter().all(failed));
}

#[tokio::test]
async fn a_chosen_chip_is_recorded_and_nothing_is_sent() {
    let (bus, sysfs, i2c) = devices();
    let _service = serve(&bus, &sysfs, "", i2c.adapters()).await;
    let client = client(&bus).await;
    client.acquire(MCP2221).await.expect("it is free");
    let shunt = [("shunt", "0.1")];
    let done = client.declare_chip(MCP2221, 0x40, "ina219", &shunt);
    done.await.expect("it is recorded");
    let long = "a".repeat(33);
    let many: Vec<_> = (0..9).map(|n| n.to_string()).collect();
    let many: Vec<_> = many.iter().map(|own| (own.as_str(), "1")).collect();
    for (address, chip, settings) in [
        (0x80, "ina219", &shunt[..]),
        (0x40, "", &shunt),
        (0x40, "INA 219", &shunt),
        (0x40, &long, &shunt),
        (0x40, "ina219", &[("shunt", "")]),
        (0x40, "ina219", &[("shunt", "a\nb")]),
        (0x40, "ina219", &[("shunt", &long)]),
        (0x40, "ina219", &many),
    ] {
        let done = client.declare_chip(MCP2221, address, chip, settings);
        let error = done.await.expect_err("it is not valid");
        assert_eq!(error.code, ErrorCode::Unsupported);
    }
    assert!(i2c.log().is_empty(), "nothing reaches the bus");
    let lines = recorded(&bus);
    let [
        Line {
            record: Record::Operation { request, .. },
            ..
        },
    ] = &lines[..]
    else {
        panic!("there is one");
    };
    assert_eq!(request.operation, "i2c.chip");
    assert_eq!(request.address, Some(0x40));
    assert_eq!(
        request.parameters,
        serde_json::json!({ "chip": "ina219", "settings": { "shunt": "0.1" } })
    );
}

#[tokio::test]
async fn a_loop_of_a_chip_is_recorded_and_nothing_is_sent() {
    let (bus, sysfs, i2c) = devices();
    let _service = serve(&bus, &sysfs, "", i2c.adapters()).await;
    let client = client(&bus).await;
    let settings = [("resistor_ohm", "100")];
    let done = client.i2c_declare_loop(MCP2221, 0x48, "1", &settings, false);
    assert!(done.await.is_err(), "nobody acquired it");
    client.acquire(MCP2221).await.expect("it is free");
    let done = client.i2c_declare_loop(MCP2221, 0x48, "1", &settings, true);
    done.await.expect("it is recorded");
    for (address, input) in [(0x80, "1"), (0x48, ""), (0x48, "A 1")] {
        let done = client.i2c_declare_loop(MCP2221, address, input, &settings, false);
        assert!(done.await.is_err(), "{input}");
    }
    assert!(i2c.log().is_empty(), "nothing reaches the bus");
    let lines = recorded(&bus);
    let [
        Line {
            record: Record::Operation { request, .. },
            ..
        },
    ] = &lines[..]
    else {
        panic!("there is one");
    };
    assert_eq!(request.operation, "loop.declare");
    assert_eq!(
        request.parameters,
        serde_json::json!({
            "input": "1", "settings": { "resistor_ohm": "100" }, "corrects": true,
        })
    );
}
