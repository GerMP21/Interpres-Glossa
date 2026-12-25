// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Modbus through the API, with a terminal of the kernel instead of a cable.

mod common;

use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use common::{client, serve_with_polkit};
use interpres::sim::{I2cBus, SerialLine};
use interpres_client::{
    Client, ErrorCode, ModbusRequest, RS485_MV, StreamRecord, UartParity, UartSettings,
};
use interpres_decoders::modbus::crc;
use interpres_testing::{Answer, Bus, Polkit, Sysfs};
use tokio::sync::mpsc::Sender;

const UART: &str = "mcp2221-usb1-2/uart0";
const SETTINGS: UartSettings = UartSettings {
    baud: 9600,
    data_bits: 8,
    parity: UartParity::None,
    stop_bits: 1,
};

#[tokio::test]
async fn listening_opens_a_port_that_cannot_send() {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_mcp2221("1-2", None, 8);
    let line = SerialLine::new();
    let mut adapters = I2cBus::new().adapters();
    let port = line.clone();
    adapters.uart = Arc::new(move |_| port.adapter());
    let (_service, polkit) = serve_with_polkit(&bus, &sysfs, "modbus_read = true", adapters).await;
    let client = client(&bus).await;
    client.acquire(UART).await.expect("it is free");
    let (_, mut stream) = client
        .modbus_monitor(UART, &SETTINGS)
        .await
        .expect("it opens");
    assert!(line.was_opened_to_listen());
    line.send(&[1, 3, 0, 0]);
    let received = stream.next().await.expect("it works");
    assert!(matches!(received, Some(StreamRecord::Data { data, .. }) if data == [1, 3, 0, 0]));

    // Not even with the interface that can send.
    client
        .declare_voltage(UART, 5000)
        .await
        .expect("it is valid");
    let error = client.uart_send(UART, b"x").await.expect_err("it cannot");
    assert_eq!(error.code, ErrorCode::Unsupported);
    assert!(polkit.confirmations().is_empty());
    client.release(UART).await.expect("it is its own");
    assert!(line.pending().is_empty());
}

#[tokio::test]
async fn modbus_is_disabled_until_the_user_enables_it() {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_mcp2221("1-2", None, 8);
    let (_service, _polkit) = serve_with_polkit(&bus, &sysfs, "", I2cBus::new().adapters()).await;
    let client = client(&bus).await;
    client.acquire(UART).await.expect("it is free");
    let error = client
        .modbus_monitor(UART, &SETTINGS)
        .await
        .expect_err("it is disabled");
    assert_eq!(error.code, ErrorCode::Unsupported);
    assert!(error.action.contains("modbus_read"), "{error:?}");
}

/// Devices at the other end of the cable, and everything that they received.
fn devices(line: &SerialLine) -> Arc<Mutex<Vec<u8>>> {
    let received = Arc::new(Mutex::new(Vec::new()));
    let (all, line) = (Arc::clone(&received), line.clone());
    std::thread::spawn(move || {
        while Arc::strong_count(&all) > 1 {
            let question = line.pending();
            std::thread::sleep(Duration::from_millis(5));
            if question.is_empty() {
                continue;
            }
            all.lock().expect("no panic").extend(&question);
            let mut corrupt = frame(&[3, 3, 2, 0, 7]);
            corrupt[4] ^= 1;
            match question[0] {
                1 => line.send(&frame(&[1, 3, 4, 0x08, 0xfc, 0xff, 0x9c])),
                2 => line.send(&frame(&[2, 0x83, 2])),
                3 => line.send(&corrupt),
                // It has another address.
                4 => line.send(&frame(&[44, 3, 2, 0, 7])),
                5 => {
                    std::thread::sleep(Duration::from_millis(400));
                    line.send(&frame(&[5, 1, 1, 0b101]));
                }
                _ => {}
            }
        }
    });
    received
}

fn frame(content: &[u8]) -> Vec<u8> {
    [content, &crc(content)].concat()
}

fn request(device: u8, function: u8) -> ModbusRequest {
    ModbusRequest {
        device,
        function,
        start: 100,
        count: if function == 1 {
            3
        } else {
            1 + u16::from(device == 1)
        },
        wait_ms: 1000,
    }
}

struct Setup {
    bus: Bus,
    line: SerialLine,
    polkit: Polkit,
    client: Client,
    _sysfs: Sysfs,
    _service: Sender<()>,
}

async fn setup() -> Setup {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_mcp2221("1-2", None, 8);
    let line = SerialLine::new();
    let mut adapters = I2cBus::new().adapters();
    let port = line.clone();
    adapters.uart = Arc::new(move |_| port.adapter());
    let (service, polkit) = serve_with_polkit(&bus, &sysfs, "modbus_read = true", adapters).await;
    let client = client(&bus).await;
    client.acquire(UART).await.expect("it is free");
    Setup {
        bus,
        line,
        polkit,
        client,
        _sysfs: sysfs,
        _service: service,
    }
}

#[tokio::test]
async fn reading_asks_first_and_stops_when_another_master_speaks() {
    let setup = setup().await;
    let (client, line) = (&setup.client, &setup.line);
    let error = client.modbus_read(UART, &request(1, 3)).await;
    assert_eq!(error.expect_err("not ready").code, ErrorCode::Unsupported);
    let start = async |seconds| client.modbus_start_reading(UART, &SETTINGS, seconds).await;
    let error = start(10).await.expect_err("no level");
    assert_eq!(error.code, ErrorCode::VoltageRequired);
    client.declare_voltage(UART, RS485_MV).await.expect("valid");
    for seconds in [0, 9, 601] {
        let error = start(seconds).await.expect_err("it cannot be skipped");
        assert_eq!(error.code, ErrorCode::Unsupported);
    }
    let begun = Instant::now();
    start(10).await.expect("nobody speaks");
    assert!(begun.elapsed() >= Duration::from_secs(10));
    assert_eq!(setup.polkit.confirmations().len(), 1);
    assert!(line.pending().is_empty(), "something was sent too early");

    let received = devices(line);
    let read = async |device, function| client.modbus_read(UART, &request(device, function)).await;
    // Writes and unknown functions do not even reach the port.
    for function in [0, 5, 6, 15, 16, 22, 23, 43, 0x83] {
        let error = read(1, function).await.expect_err("it is not a read");
        assert_eq!(error.code, ErrorCode::Unsupported, "{function}");
    }
    // Neither does what the other interface sends.
    let error = client.uart_send(UART, b"x").await.expect_err("it cannot");
    assert_eq!(error.code, ErrorCode::Unsupported);
    assert!(received.lock().expect("no panic").is_empty());

    assert_eq!(read(1, 3).await.expect("ok").registers, [2300, 0xff9c]);
    assert_eq!(read(5, 1).await.expect("slow").bits, [true, false, true]);
    for (device, code, text) in [
        (2, ErrorCode::BusFailure, "exception 2"),
        (3, ErrorCode::BusFailure, "corrupt"),
        (4, ErrorCode::BusFailure, "Device 44"),
        (6, ErrorCode::NoResponse, "No response observed"),
    ] {
        let error = read(device, 3).await.expect_err("there is no data");
        assert_eq!(error.code, code, "{error}");
        assert!(error.message.contains(text), "{error}");
    }
    assert_eq!(read(1, 3).await.expect("still").registers, [2300, 0xff9c]);
    // One request each, without retries.
    let sent = received.lock().expect("no panic").len();
    assert_eq!(sent, 7 * 8);

    // A PLC is turned on.
    line.send(&frame(&[9, 3, 0, 0, 0, 1]));
    tokio::time::sleep(Duration::from_millis(300)).await;
    let error = read(1, 3).await.expect_err("there is another master");
    assert_eq!(error.code, ErrorCode::Busy);
    assert!(error.message.contains("asks device 9"), "{error}");
    let error = read(1, 3).await.expect_err("it must start again");
    assert_eq!(error.code, ErrorCode::Unsupported);
    assert_eq!(received.lock().expect("no panic").len(), sent);

    let sessions = std::fs::read_dir(setup.bus.directory().join("sessions"));
    let path = sessions
        .expect("exists")
        .next()
        .expect("one")
        .expect("ok")
        .path();
    let log = std::fs::read_to_string(path.join("escrituras.log")).expect("it exists");
    let line = "modbus.read address=0x01 data=010300640002";
    assert!(
        log.contains(line) && log.contains("level=RS-485 result=ok"),
        "{log}"
    );
    assert!(
        log.contains("address=0x06") && log.contains("result=error no_response"),
        "{log}"
    );
}

#[tokio::test]
async fn nothing_is_sent_with_another_master_or_without_confirmation() {
    let setup = setup().await;
    let client = &setup.client;
    client.declare_voltage(UART, RS485_MV).await.expect("valid");
    let line = setup.line.clone();
    let plc = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(2));
        line.send(&frame(&[9, 3, 0, 0, 0, 1]));
    });
    let start = async || client.modbus_start_reading(UART, &SETTINGS, 10).await;
    let error = start().await.expect_err("there is a master");
    plc.join().expect("no panic");
    assert_eq!(error.code, ErrorCode::Busy);
    assert!(error.message.contains("asks device 9"), "{error}");
    assert!(error.action.contains("modbus sniff"), "{error}");
    // Nobody was even asked.
    assert!(setup.polkit.confirmations().is_empty());

    setup.polkit.answer(Answer::Decline);
    let error = start().await.expect_err("it was declined");
    assert_eq!(error.code, ErrorCode::PermissionDenied);
    assert!(setup.line.was_opened_to_listen());
    let error = client.modbus_read(UART, &request(1, 3)).await;
    assert_eq!(error.expect_err("not ready").code, ErrorCode::Unsupported);
    assert!(setup.line.pending().is_empty(), "something was sent");
}
