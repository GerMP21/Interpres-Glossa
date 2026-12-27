// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Modbus over the network through the API, only inside this computer.

mod common;

use std::{
    io::{Read as _, Write as _},
    net::{TcpListener, TcpStream},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use common::{client, serve_with_polkit};
use interpres::sim::I2cBus;
use interpres_client::{Client, ErrorCode, ModbusRequest};
use interpres_testing::{Answer, Bus, Polkit, Sysfs};
use serde_json::Value;
use tokio::sync::mpsc::Sender;

/// What it does depends on the first register.
const GOOD: u16 = 100;
const REFUSES: u16 = 200;
const SILENT: u16 = 300;
const SLOW: u16 = 400;
const CUT: u16 = 500;
const CLOSES: u16 = 600;
const OTHER_FIRST: u16 = 700;
const OTHER_UNIT: u16 = 800;
const OTHER_PROTOCOL: u16 = 900;
const OTHER_FUNCTION: u16 = 1000;

/// When a request arrived, and its bytes.
type Asked = (Instant, [u8; 12]);

#[derive(Clone, Default)]
struct Seen {
    connections: Arc<Mutex<u32>>,
    /// Every request, with the moment.
    requests: Arc<Mutex<Vec<Asked>>>,
}

impl Seen {
    fn connections(&self) -> u32 {
        *self.connections.lock().expect("no panic")
    }

    fn requests(&self) -> Vec<(Instant, [u8; 12])> {
        self.requests.lock().expect("no panic").clone()
    }
}

/// A PLC of the network. Returns its address.
fn device() -> (String, Seen) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("it opens");
    let address = listener.local_addr().expect("it has one").to_string();
    let seen = Seen::default();
    let own = seen.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            *own.connections.lock().expect("no panic") += 1;
            let own = own.clone();
            std::thread::spawn(move || attend(stream.expect("it connects"), &own));
        }
    });
    (address, seen)
}

fn attend(mut stream: TcpStream, seen: &Seen) {
    let mut asked = [0; 12];
    while stream.read_exact(&mut asked).is_ok() {
        let now = Instant::now();
        seen.requests.lock().expect("no panic").push((now, asked));
        let start = u16::from_be_bytes([asked[8], asked[9]]);
        let (unit, function) = (asked[6], asked[7]);
        let good = if function <= 2 {
            vec![asked[0], asked[1], 0, 0, 0, 4, unit, function, 1, 0b101]
        } else {
            let start = [asked[0], asked[1], 0, 0, 0, 7, unit, function, 4];
            [&start[..], &[0x08, 0xfc, 0xff, 0x9c]].concat()
        };
        let mut sent = good.clone();
        match start {
            REFUSES => sent = vec![asked[0], asked[1], 0, 0, 0, 3, unit, function | 0x80, 2],
            SILENT => continue,
            SLOW => std::thread::sleep(Duration::from_millis(400)),
            CUT => sent.truncate(9),
            CLOSES => return,
            OTHER_FIRST => {
                sent[1] ^= 0x55;
                sent.extend(&good);
            }
            OTHER_UNIT => sent[6] ^= 1,
            OTHER_PROTOCOL => sent[3] = 1,
            OTHER_FUNCTION => sent[7] = 6,
            _ => {}
        }
        if stream.write_all(&sent).is_err() {
            return;
        }
    }
}

struct Setup {
    bus: Bus,
    polkit: Polkit,
    client: Client,
    _service: Sender<()>,
}

async fn setup(flags: &str) -> Setup {
    let bus = Bus::start_for_current_user();
    let adapters = I2cBus::new().adapters();
    let (service, polkit) = serve_with_polkit(&bus, &Sysfs::new(), flags, adapters).await;
    let client = client(&bus).await;
    Setup {
        bus,
        polkit,
        client,
        _service: service,
    }
}

const ON: &str = "modbus_read = true";

fn request(start: u16) -> ModbusRequest {
    ModbusRequest {
        device: 255,
        function: 3,
        start,
        count: 2,
        wait_ms: 1000,
    }
}

fn records(bus: &Bus) -> Vec<Value> {
    let sessions = std::fs::read_dir(bus.directory().join("sessions")).expect("it exists");
    let read = |path: std::path::PathBuf| std::fs::read_to_string(path.join("transacciones.jsonl"));
    let text: String = sessions
        .map(|session| read(session.expect("one").path()).expect("it exists"))
        .collect();
    let lines = text.lines();
    lines
        .map(|line| serde_json::from_str(line).expect("it is JSON"))
        .collect()
}

#[tokio::test]
async fn a_confirmed_device_is_read_and_recorded() {
    let setup = setup(ON).await;
    let client = &setup.client;
    let (address, seen) = device();
    let device = client.modbus_tcp_connect(&address, 255).await.expect("ok");
    assert_eq!(device.address, address);
    assert_eq!(device.bus, format!("network/modbus/{address}"));
    let confirmations = setup.polkit.confirmations();
    assert_eq!(confirmations.len(), 1);
    assert_eq!(confirmations[0]["bus"], device.bus);
    assert_eq!(confirmations[0]["unit"], "255");
    assert!(seen.requests().is_empty(), "connecting asks nothing");

    let answer = client.modbus_tcp_read(&device.bus, &request(GOOD)).await;
    assert_eq!(answer.expect("ok").registers, [2300, 0xff9c]);
    let coils = ModbusRequest {
        function: 1,
        count: 3,
        ..request(GOOD)
    };
    let answer = client.modbus_tcp_read(&device.bus, &coils).await;
    assert_eq!(answer.expect("ok").bits, [true, false, true]);
    let answer = client.modbus_tcp_read(&device.bus, &request(SLOW)).await;
    assert_eq!(answer.expect("slow").registers.len(), 2);
    // The one for another question is discarded and counted.
    let other = request(OTHER_FIRST);
    let answer = client.modbus_tcp_read(&device.bus, &other).await;
    assert_eq!(answer.expect("ok").registers, [2300, 0xff9c]);
    let requests = seen.requests();
    assert_eq!(requests.len(), 4);
    for pair in requests.windows(2) {
        assert!(pair[1].0 - pair[0].0 >= Duration::from_millis(95));
    }
    client.modbus_tcp_close(&device.bus).await.expect("open");
    let error = client.modbus_tcp_read(&device.bus, &request(1)).await;
    assert_eq!(error.expect_err("closed").code, ErrorCode::NotAcquired);

    let records = records(&setup.bus);
    let of = |operation: &str| {
        let own = records.iter().filter(|r| r["operation"] == operation);
        own.collect::<Vec<_>>()
    };
    assert_eq!(of("modbus.connect").len(), 1);
    let reads = of("modbus.read");
    let first = reads.first().expect("it is there");
    assert_eq!(first["parameters"]["transport"], "tcp");
    assert_eq!(first["parameters"]["start"], 100);
    assert_eq!(first["bus"], device.bus);
    assert_eq!(first["address"], 255);
    assert_eq!(first["written"], hex(&requests[0].1));
    let last = reads.last().expect("it is there");
    assert_eq!(last["details"]["discarded"], 1);
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut text, byte| {
        let _ = write!(text, "{byte:02x}");
        text
    })
}

/// Each one is asked once, and nothing is asked after it.
#[tokio::test]
async fn a_failure_is_not_repeated_and_closes_the_connection() {
    let setup = setup(ON).await;
    let client = &setup.client;
    let (address, seen) = device();
    for (number, (start, code, text)) in (1..).zip([
        (SILENT, ErrorCode::NoResponse, "No response observed"),
        (CUT, ErrorCode::Disconnected, "incomplete"),
        (CLOSES, ErrorCode::Disconnected, "closed the connection"),
        (OTHER_UNIT, ErrorCode::Disconnected, "unit 254"),
        (OTHER_PROTOCOL, ErrorCode::Disconnected, "protocol is 1"),
        (OTHER_FUNCTION, ErrorCode::Disconnected, "not valid"),
    ]) {
        let device = client.modbus_tcp_connect(&address, 255).await.expect("ok");
        let wrong = ModbusRequest {
            wait_ms: 300,
            ..request(start)
        };
        let error = client.modbus_tcp_read(&device.bus, &wrong).await;
        let error = error.expect_err("there is no value");
        assert_eq!(error.code, code, "{error}");
        assert!(error.message.contains(text), "{error}");
        let error = client.modbus_tcp_read(&device.bus, &request(GOOD)).await;
        assert_eq!(error.expect_err("closed").code, ErrorCode::NotAcquired);
        assert_eq!(seen.requests().len(), number);
    }
    assert_eq!(setup.polkit.confirmations().len(), 6);
    // An exception is an answer, so the connection is still good.
    let device = client.modbus_tcp_connect(&address, 255).await.expect("ok");
    let error = client.modbus_tcp_read(&device.bus, &request(REFUSES)).await;
    let error = error.expect_err("it refuses");
    assert_eq!(error.code, ErrorCode::BusFailure);
    assert!(error.message.contains("exception 2"), "{error}");
    let answer = client.modbus_tcp_read(&device.bus, &request(GOOD)).await;
    assert_eq!(answer.expect("ok").registers.len(), 2);
}

#[tokio::test]
async fn nothing_is_sent_without_permission() {
    let setup = setup(ON).await;
    let client = &setup.client;
    let (address, seen) = device();
    // It fails before the user is asked.
    for (address, unit) in [
        ("0.0.0.0", 255),
        ("224.0.0.1", 255),
        ("255.255.255.255", 255),
        ("127.0.0.1:0", 255),
        ("not a name", 255),
        (&*address, 248),
    ] {
        let error = client.modbus_tcp_connect(address, unit).await;
        let error = error.expect_err("it is not one device");
        assert_eq!(error.code, ErrorCode::Unsupported, "{address} {error}");
    }
    assert!(setup.polkit.confirmations().is_empty());
    setup.polkit.answer(Answer::Decline);
    let error = client.modbus_tcp_connect(&address, 255).await;
    assert_eq!(error.expect_err("no").code, ErrorCode::PermissionDenied);
    assert_eq!(seen.connections(), 0);

    // Refusing does not keep the device.
    setup.polkit.answer(Answer::Allow);
    let device = client.modbus_tcp_connect(&address, 255).await.expect("ok");
    for function in [0, 5, 6, 15, 16, 22, 23, 43, 0x83] {
        let write = ModbusRequest {
            function,
            ..request(GOOD)
        };
        let error = client.modbus_tcp_read(&device.bus, &write).await;
        let error = error.expect_err("it is not a read");
        assert_eq!(error.code, ErrorCode::Unsupported, "{function}");
    }
    let other = ModbusRequest {
        device: 7,
        ..request(GOOD)
    };
    let error = client.modbus_tcp_read(&device.bus, &other).await;
    let error = error.expect_err("another unit");
    assert_eq!(error.code, ErrorCode::PermissionDenied);
    // Neither can the general messages use it.
    let error = client.net_send(&device.bus, "", &[0; 12]).await;
    assert_eq!(error.expect_err("no").code, ErrorCode::NotAcquired);
    assert!(seen.requests().is_empty());
}

#[tokio::test]
async fn what_cannot_be_recorded_is_not_sent() {
    let setup = setup(ON).await;
    let client = &setup.client;
    let (address, seen) = device();
    let device = client.modbus_tcp_connect(&address, 255).await.expect("ok");
    let sessions = setup.bus.directory().join("sessions");
    std::fs::remove_dir_all(sessions).expect("it is removed");
    let error = client.modbus_tcp_read(&device.bus, &request(GOOD)).await;
    let error = error.expect_err("it cannot be recorded");
    assert_eq!(error.code, ErrorCode::NotRecorded, "{error}");
    assert!(seen.requests().is_empty());
}

#[tokio::test]
async fn a_device_is_not_loaded() {
    let setup = setup(ON).await;
    let (address, seen) = device();
    let first = &setup.client;
    let second = client(&setup.bus).await;
    let device = first.modbus_tcp_connect(&address, 255).await.expect("ok");
    let error = second.modbus_tcp_connect(&address, 7).await;
    assert_eq!(error.expect_err("in use").code, ErrorCode::Busy);
    let error = second.modbus_tcp_read(&device.bus, &request(GOOD)).await;
    assert_eq!(error.expect_err("no").code, ErrorCode::NotAcquired);
    let error = second.modbus_tcp_close(&device.bus).await;
    assert_eq!(error.expect_err("no").code, ErrorCode::NotAcquired);

    let read = async || first.modbus_tcp_read(&device.bus, &request(GOOD)).await;
    read().await.expect("ok");
    tokio::time::sleep(Duration::from_millis(200)).await;
    let error = read().await.expect_err("too soon");
    assert_eq!(error.code, ErrorCode::Unsupported);
    assert!(error.action.contains("1 second"), "{error}");
    assert_eq!(seen.requests().len(), 1);
    tokio::time::sleep(Duration::from_millis(850)).await;
    read().await.expect("ok");
    assert_eq!(setup.polkit.confirmations().len(), 1);

    // It is free when its client leaves.
    drop(setup.client);
    let start = Instant::now();
    while second.modbus_tcp_connect(&address, 7).await.is_err() {
        assert!(start.elapsed() < Duration::from_secs(5), "it is not free");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(seen.connections(), 2);
}

#[tokio::test]
async fn it_is_off_until_the_user_enables_it() {
    let setup = setup("").await;
    let (address, seen) = device();
    let error = setup.client.modbus_tcp_connect(&address, 255).await;
    let error = error.expect_err("it is disabled");
    assert_eq!(error.code, ErrorCode::Unsupported);
    assert!(error.action.contains("modbus_read"), "{error:?}");
    assert_eq!(seen.connections(), 0);
}
