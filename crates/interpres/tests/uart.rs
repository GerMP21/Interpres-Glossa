// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Serial ports through the API, with terminals of the kernel instead of cables.

mod common;

use std::{sync::Arc, time::Duration};

use common::{client, serve_with_polkit};
use interpres::sim::{I2cBus, SerialLine};
use interpres_client::{
    Client, ErrorCode, LiveStream, RS232_MV, ReceptionErrors, StreamRecord, UartParity,
    UartSettings,
};
use interpres_testing::{Answer, Bus, Polkit, Sysfs, misread};
use tokio::sync::mpsc::Sender;

const UART: &str = "mcp2221-usb1-2/uart0";
/// The only cable that is known to count errors, and one that is known not to.
const FTDI: &str = "ftdi-usb1-3/uart0";
const CP210X: &str = "cp210x-usb1-4/uart0";
const SETTINGS: UartSettings = UartSettings {
    baud: 115_200,
    data_bits: 8,
    parity: UartParity::None,
    stop_bits: 1,
};

struct Setup {
    bus: Bus,
    line: SerialLine,
    polkit: Polkit,
    _sysfs: Sysfs,
    _service: Sender<()>,
}

async fn setup() -> Setup {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_mcp2221("1-2", None, 8);
    sysfs.plug_cable("1-3", "0403", "6001", 3);
    sysfs.plug_cable("1-4", "10c4", "ea60", 4);
    let line = SerialLine::new();
    let mut adapters = I2cBus::new().adapters();
    let port = line.clone();
    adapters.uart = Arc::new(move |_| port.adapter());
    let (service, polkit) = serve_with_polkit(&bus, &sysfs, "", adapters).await;
    Setup {
        bus,
        line,
        polkit,
        _sysfs: sysfs,
        _service: service,
    }
}

impl Setup {
    async fn ready(&self) -> Client {
        let client = client(&self.bus).await;
        client.acquire(UART).await.expect("it is free");
        client
    }

    fn records(&self) -> Vec<String> {
        let sessions = std::fs::read_dir(self.bus.directory().join("sessions")).expect("exists");
        let mut paths: Vec<_> = sessions.map(|s| s.expect("readable").path()).collect();
        paths.sort();
        paths
            .iter()
            .map(|path| {
                std::fs::read_to_string(path.join("transacciones.jsonl")).expect("it exists")
            })
            .collect()
    }
}

/// Reads until so many bytes arrived, and returns the errors seen meanwhile.
async fn receive(stream: &mut LiveStream, count: usize) -> (Vec<u8>, Option<ReceptionErrors>) {
    let (mut all, mut errors) = (Vec::new(), None);
    let read = async {
        while all.len() < count {
            match stream.next().await.expect("it works") {
                Some(StreamRecord::Data { data, .. }) => all.extend(data),
                Some(StreamRecord::Errors(now)) => errors = Some(now),
                other => panic!("{other:?}"),
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(10), read)
        .await
        .expect("it arrives in time");
    (all, errors)
}

#[tokio::test]
async fn listening_records_every_byte_and_asks_for_nothing() {
    let setup = setup().await;
    let client = setup.ready().await;
    let (port, mut stream) = client
        .uart_monitor(UART, &SETTINGS)
        .await
        .expect("it opens");
    assert_eq!(port.baud, 115_200);
    let every: Vec<u8> = (0..=u8::MAX).collect();
    setup.line.send(&every);
    assert_eq!(receive(&mut stream, 256).await.0, every);

    let error = client
        .uart_monitor(UART, &SETTINGS)
        .await
        .expect_err("open");
    assert_eq!(error.code, ErrorCode::Busy);

    // The capture continues in the session that comes next, and explains itself.
    client.close_session().await.expect("it closes");
    setup.line.send(b"after");
    assert_eq!(receive(&mut stream, 5).await.0, b"after");
    client.release(UART).await.expect("it is its own");

    assert!(setup.polkit.confirmations().is_empty());
    assert!(setup.line.pending().is_empty());
    let records = setup.records();
    assert_eq!(records.len(), 2);
    assert!(records[0].contains(r#""reception_errors":"unavailable""#));
    let first: String = records[0]
        .lines()
        .filter(|line| line.contains(r#""type":"data""#))
        .filter_map(|line| line.split(r#""read":""#).nth(1)?.split('"').next())
        .collect();
    let expected: String = every.iter().map(|byte| format!("{byte:02x}")).collect();
    assert_eq!(first, expected);
    assert!(records[1].contains(r#""operation":"uart.monitor""#));
    assert!(records[1].contains(r#""read":"6166746572""#));
    assert!(records[1].contains(r#""received_bytes":261"#));
}

#[tokio::test]
async fn sending_needs_a_level_and_a_confirmation() {
    let setup = setup().await;
    let client = setup.ready().await;
    let error = client.uart_send(UART, b"x").await.expect_err("closed");
    assert_eq!(error.code, ErrorCode::Unsupported);
    let (_, mut stream) = client
        .uart_monitor(UART, &SETTINGS)
        .await
        .expect("it opens");
    let error = client.uart_send(UART, b"x").await.expect_err("no level");
    assert_eq!(error.code, ErrorCode::VoltageRequired);

    // RS-232 levels only make sense on a serial port.
    client.acquire("mcp2221-usb1-2/i2c").await.expect("free");
    let i2c = client.declare_voltage("mcp2221-usb1-2/i2c", RS232_MV).await;
    assert_eq!(i2c.expect_err("not serial").code, ErrorCode::Unsupported);
    client.declare_voltage(UART, RS232_MV).await.expect("valid");

    setup.polkit.answer(Answer::Decline);
    let error = client.uart_send(UART, b"x").await.expect_err("declined");
    assert_eq!(error.code, ErrorCode::PermissionDenied);
    assert!(setup.line.pending().is_empty());

    setup.polkit.answer(Answer::Allow);
    client
        .uart_send(UART, b"\x02\xff\r")
        .await
        .expect("allowed");
    assert_eq!(setup.line.received(3), b"\x02\xff\r");
    setup.line.send(b"ok");
    assert_eq!(receive(&mut stream, 2).await.0, b"ok");
    let error = client.uart_send(UART, &[0; 4097]).await.expect_err("long");
    assert_eq!(error.code, ErrorCode::Unsupported);

    let sessions = setup.bus.directory().join("sessions");
    let session = std::fs::read_dir(sessions).expect("exists").next();
    let session = session.expect("one").expect("readable").path();
    let log = std::fs::read_to_string(session.join("escrituras.log")).expect("exists");
    assert!(
        log.contains("uart.send data=02ff0d level=RS-232 result=ok"),
        "{log}"
    );
}

#[tokio::test]
async fn reception_errors_and_refused_speeds_are_shown() {
    let setup = setup().await;
    setup.line.limit_speed(57_600);
    let client = setup.ready().await;
    let error = client
        .uart_monitor(UART, &SETTINGS)
        .await
        .expect_err("fast");
    assert_eq!(error.code, ErrorCode::Unsupported);
    assert!(error.message.contains("would use 57600"), "{error}");

    let slow = UartSettings {
        baud: 9600,
        ..SETTINGS
    };
    setup.line.set_errors(ReceptionErrors::default());
    // The driver answers with zeros for the three, but only one of them counts.
    for (bus, counts) in [(FTDI, true), (CP210X, false)] {
        client.acquire(bus).await.expect("it is free");
        let (port, _stream) = client.uart_monitor(bus, &slow).await.expect("it opens");
        assert_eq!(port.errors_available, counts, "{bus}");
        client.release(bus).await.expect("it is its own");
    }
    let records = setup.records().concat();
    assert!(records.contains(r#""reception_errors":"available""#));
    assert!(records.contains(r#""reception_errors":"unavailable""#));
    let (port, mut stream) = client.uart_monitor(UART, &slow).await.expect("it opens");
    assert!(!port.errors_available, "nothing confirms it");
    // An error that was counted is true, whoever counted it.
    let errors = ReceptionErrors {
        framing: 3,
        overrun: 1,
        ..ReceptionErrors::default()
    };
    setup.line.set_errors(errors);
    let seen = async {
        loop {
            if let Some(StreamRecord::Errors(seen)) = stream.next().await.expect("it works") {
                return seen;
            }
        }
    };
    let seen = tokio::time::timeout(Duration::from_secs(10), seen).await;
    assert_eq!(seen.expect("in time"), errors);
    client.release(UART).await.expect("it is its own");
    let records = setup.records().concat();
    assert!(records.contains(r#""framing":3,"parity":0,"breaks":0,"overrun":1"#));
    assert!(records.contains(r#""reason":"overrun","amount":null"#));
}

/// Makes the line give at every speed what a real one would.
fn transmit(line: &SerialLine, sent: &[u8], baud: u32) {
    for speed in interpres_decoders::speed::SPEEDS {
        let (mut bytes, framing) = misread(sent, baud, speed);
        bytes.truncate(1024);
        let errors = ReceptionErrors {
            framing,
            ..ReceptionErrors::default()
        };
        line.at_speed(speed, bytes, errors);
    }
}

#[tokio::test]
async fn the_speed_is_found_without_sending_anything() {
    let setup = setup().await;
    transmit(
        &setup.line,
        &b"login: admin\r\nPassword:\r\n".repeat(4),
        57_600,
    );
    setup.line.limit_speed(230_400);
    let client = setup.ready().await;
    let found = client.uart_detect(UART, &[], 30).await.expect("it works");
    assert_eq!(found.baud, 57_600, "{found:#?}");
    assert_eq!(found.candidates[0].baud, 57_600);
    assert!(found.candidates[0].sample.starts_with(b"login: "));
    assert_eq!(found.refused, [460_800, 921_600]);
    assert!(setup.line.pending().is_empty() && setup.polkit.confirmations().is_empty());

    // The port is free for the next step.
    client
        .uart_monitor(UART, &SETTINGS)
        .await
        .expect("it opens");
    let error = client.uart_detect(UART, &[], 1).await.expect_err("in use");
    assert_eq!(error.code, ErrorCode::Busy);
    let records = setup.records().concat();
    assert!(records.contains(r#""operation":"uart.detect""#));
}

#[tokio::test]
async fn a_zero_is_evidence_only_if_somebody_counts() {
    let setup = setup().await;
    let binary: Vec<u8> = (0..200_u8).map(|n| n.wrapping_mul(37) | 0x80).collect();
    transmit(&setup.line, &binary, 9600);
    let client = client(&setup.bus).await;
    for (bus, baud) in [(FTDI, 9600), (CP210X, 0), (UART, 0)] {
        client.acquire(bus).await.expect("it is free");
        let found = client.uart_detect(bus, &[4800, 9600, 19_200], 2).await;
        assert_eq!(found.expect("it works").baud, baud, "{bus}");
    }
    // Text is evidence with any of them.
    transmit(&setup.line, &b"level: 80 percent\r\n".repeat(6), 9600);
    let found = client.uart_detect(CP210X, &[9600, 19_200], 10).await;
    assert_eq!(found.expect("it works").baud, 9600);
}

#[tokio::test]
async fn the_levels_of_a_cable_depend_on_its_board() {
    let setup = setup().await;
    let client = client(&setup.bus).await;
    client.acquire(FTDI).await.expect("it is free");
    let check = client.declare_voltage(FTDI, 5000).await.expect("accepted");
    assert!(check.warning.contains("not known"), "{}", check.warning);
    let check = client.declare_voltage(FTDI, RS232_MV).await;
    assert_eq!(check.expect("accepted").warning, "");
}

#[tokio::test]
async fn silence_gives_no_speed() {
    let setup = setup().await;
    let client = setup.ready().await;
    let found = client
        .uart_detect(UART, &[9600], 1)
        .await
        .expect("it works");
    assert_eq!((found.baud, found.candidates.len()), (0, 0));
    assert!(setup.line.pending().is_empty());
    assert!(client.uart_detect(UART, &[], 0).await.is_err());
}
