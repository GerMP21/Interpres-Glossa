// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Captures of the traffic of one Bluetooth device through the API, with the real
//! helper and stand-ins for BlueZ and the kernel.

mod common;

use std::{path::PathBuf, process::Command, sync::Arc, time::Duration};

use common::{client, serve};
use interpres::{
    hardware::Adapters,
    sim::{AirTraffic, I2cBus},
};
use interpres_ble_capture::wire::{Order, Reply};
use interpres_client::{BleTraffic, Client, ErrorCode, SessionState};
use interpres_testing::{Bluez, Bus, Sysfs};
use rustix::net::{
    AddressFamily, RecvFlags, SendFlags, SocketFlags, SocketType, recv, send, socketpair,
};
use serde_json::Value;
use tokio::{sync::mpsc::Sender, task::JoinHandle};

const STATION: &str = "C4:11:22:33:44:55";
const OWN: [u8; 6] = [0xc4, 0x11, 0x22, 0x33, 0x44, 0x55];
const KEYBOARD: [u8; 6] = [0xd0, 0, 0, 0, 0, 0x01];

struct Setup {
    bus: Bus,
    bluez: Bluez,
    _sysfs: Sysfs,
    _service: Sender<()>,
}

async fn setup(flags: &str, adapters: Adapters) -> Setup {
    let bus = Bus::start_for_current_user();
    let bluez = Bluez::start(&bus).await;
    let sysfs = Sysfs::new();
    let service = serve(&bus, &sysfs, flags, adapters).await;
    Setup {
        bus,
        bluez,
        _sysfs: sysfs,
        _service: service,
    }
}

impl Setup {
    fn session(&self, id: &str) -> PathBuf {
        self.bus.directory().join("sessions").join(id)
    }

    fn records(&self, id: &str) -> Vec<Value> {
        let text = std::fs::read_to_string(self.session(id).join("transacciones.jsonl"));
        let text = text.expect("it exists");
        let lines = text.lines();
        lines
            .map(|line| serde_json::from_str(line).expect("it is JSON"))
            .collect()
    }
}

type Task = JoinHandle<(Client, Result<BleTraffic, interpres_client::ApiError>)>;

/// Starts a capture, and waits until everything is accounted for.
async fn begin(setup: &Setup, seconds: u16) -> Task {
    let own = client(&setup.bus).await;
    let task = tokio::spawn(async move {
        let result = own.ble_capture_traffic(STATION, seconds).await;
        (own, result)
    });
    let watcher = client(&setup.bus).await;
    for _ in 0..500 {
        let state = watcher.ble_traffic().await.expect("it answers");
        if state.progress.active {
            assert_eq!(state.device, STATION);
            return task;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("it did not start: {:?}", task.await);
}

async fn packets(client: &Client, count: u64) {
    for _ in 0..500 {
        let progress = client.ble_traffic().await.expect("it answers").progress;
        if progress.packets >= count {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the packets did not arrive");
}

#[tokio::test]
async fn it_is_off_until_the_user_turns_it_on() {
    let forbidden = Adapters {
        traffic: Arc::new(|| panic!("the helper must not start")),
        ..I2cBus::new().adapters()
    };
    let setup = setup("", forbidden).await;
    let client = client(&setup.bus).await;
    let error = client.ble_capture_traffic(STATION, 5).await;
    let error = error.expect_err("it is off");
    assert_eq!(error.code, ErrorCode::Unsupported);
    assert!(error.action.contains("ble_capture = true"), "{error}");
}

#[tokio::test]
async fn only_the_chosen_device_is_in_the_file() {
    let air = AirTraffic::default();
    let setup = setup("ble_capture = true", air.adapters()).await;
    let task = begin(&setup, 60).await;
    for address in [OWN, KEYBOARD, OWN] {
        air.announce(address);
    }
    let other = client(&setup.bus).await;
    packets(&other, 2).await;

    // One at a time, and only who started it ends it.
    let error = other.ble_capture_traffic(STATION, 5).await;
    assert_eq!(error.expect_err("it is taken").code, ErrorCode::Busy);
    let error = other
        .ble_stop_traffic()
        .await
        .expect_err("it is not its own");
    assert_eq!(error.code, ErrorCode::NotAcquired);
    // Everything else works meanwhile.
    other.ble_start_scan().await.expect("it starts");
    other.ble_stop_scan().await.expect("it stops");

    let owner = task;
    other.ble_traffic().await.expect("it answers");
    drop(other);
    // The time ends it in another test. Here the client leaves.
    owner.abort();
    let watcher = client(&setup.bus).await;
    for _ in 0..500 {
        let state = watcher.ble_traffic().await.expect("it answers");
        if state.device.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let sessions = watcher.sessions().await.expect("it answers");
    let id = &sessions[0].id;
    let records = setup.records(id);
    let done = records
        .iter()
        .find(|record| record["operation"] == "ble.capture")
        .expect("it is recorded");
    assert_eq!(done["parameters"]["device"], STATION);
    assert_eq!(done["parameters"]["file"], "trafico-1.btsnoop");
    assert_eq!(done["details"]["packets"], 2);
    assert_eq!(done["details"]["others"], 1);
    assert_eq!(done["details"]["keys"], 0);
    assert_eq!(done["details"]["end"], "stopped");
    let file = std::fs::read(setup.session(id).join("trafico-1.btsnoop")).expect("it exists");
    let has = |address: [u8; 6]| {
        let backwards: Vec<_> = address.into_iter().rev().collect();
        file.windows(6).any(|w| w == address || w == backwards)
    };
    assert!(has(OWN) && !has(KEYBOARD));
}

#[tokio::test]
async fn the_time_ends_it_and_other_programs_read_the_file() {
    let air = AirTraffic::default();
    let setup = setup("ble_capture = true", air.adapters()).await;
    setup.bluez.remember(STATION, true).await;
    let task = begin(&setup, 2).await;
    // The radio appears, and then the device.
    air.send(
        0,
        &[0, 0, 1, 2, 3, 4, 5, 6, b'h', b'c', b'i', b'0', 0, 0, 0, 0],
    );
    air.announce(OWN);
    air.announce(OWN);
    let (client, result) = task.await.expect("it ends");
    let result = result.expect("it works");
    assert_eq!((result.end.as_str(), result.problem.as_str()), ("time", ""));
    assert_eq!(result.progress.packets, 3);
    assert!(result.progress.seconds >= 1 && !result.progress.active);
    assert!(result.was_connected);
    let state = client.ble_traffic().await.expect("it answers");
    assert_eq!(state.device, "");

    let path = setup.session(&result.session).join(&result.file);
    let sum = Command::new("sha256sum").arg(&path).output();
    let sum = String::from_utf8(sum.expect("it runs").stdout).expect("text");
    assert!(sum.starts_with(&result.sha256), "{sum}");
    // It only reads the file, and needs no radio.
    let Ok(shown) = Command::new("btmon").arg("-r").arg(&path).output() else {
        eprintln!("btmon is not installed: not checked");
        return;
    };
    let shown = String::from_utf8_lossy(&shown.stdout).into_owned();
    let count = shown.matches("LE Advertising Report").count();
    assert_eq!(count, 2, "{shown}");
    assert!(shown.contains(STATION), "{shown}");
}

#[tokio::test]
async fn a_capture_cut_by_a_crash_keeps_its_whole_packets() {
    let air = AirTraffic::default();
    let setup = setup("ble_capture = true", air.adapters()).await;
    let task = begin(&setup, 1).await;
    air.announce(OWN);
    let session = task.await.expect("it ends").1.expect("it works").session;
    let good = std::fs::read(setup.session(&session).join("trafico-1.btsnoop"));
    let good = good.expect("it exists");
    // What a crash leaves: an open session, and part of a packet.
    let copy = setup.bus.directory().join("copy").join(&session);
    std::fs::create_dir_all(&copy).expect("it is created");
    let files = std::fs::read_dir(setup.session(&session)).expect("it exists");
    for entry in files.flatten() {
        std::fs::copy(entry.path(), copy.join(entry.file_name())).expect("copied");
    }
    let cut = [&*good, &good[16..30]].concat();
    std::fs::write(copy.join("trafico-2.btsnoop"), cut).expect("it is written");
    let root = copy.parent().expect("it has one");
    drop(interpres::sessions::Recorder::new(root).expect("it is repaired"));
    let repaired = std::fs::read(copy.join("trafico-2.btsnoop")).expect("it exists");
    assert_eq!(repaired, good);
    let text = std::fs::read_to_string(copy.join("transacciones.jsonl")).expect("it exists");
    assert!(text.contains("capture_cut") && text.contains(r#""source":"trafico-2.btsnoop""#));
    assert!(!text.contains(r#""source":"trafico-1.btsnoop""#));
}

/// A helper that starts and leaves in the middle.
fn broken(replies: &'static [Reply]) -> Adapters {
    let connect = move || {
        let kind = SocketType::SEQPACKET;
        let (daemon, helper) = socketpair(AddressFamily::UNIX, kind, SocketFlags::CLOEXEC, None)?;
        std::thread::spawn(move || {
            let mut order = [0; 64];
            let (length, _) = recv(&helper, &mut order[..], RecvFlags::empty()).expect("an order");
            assert!(matches!(
                Order::decode(&order[..length]),
                Some(Order::Start { seconds: 60, .. })
            ));
            for reply in replies {
                send(&helper, &reply.encode(), SendFlags::NOSIGNAL).expect("it is there");
            }
        });
        Ok(daemon)
    };
    Adapters {
        traffic: Arc::new(connect),
        ..I2cBus::new().adapters()
    }
}

#[tokio::test]
async fn a_helper_that_dies_leaves_what_arrived() {
    static PACKET: std::sync::LazyLock<[Reply; 2]> = std::sync::LazyLock::new(|| {
        let data = vec![1, 2, 3];
        [
            Reply::Started,
            Reply::Packet {
                time_ns: 1,
                kind: 3,
                radio: 0,
                data,
            },
        ]
    });
    let setup = setup("ble_capture = true", broken(&*PACKET)).await;
    let client = client(&setup.bus).await;
    let result = client.ble_capture_traffic(STATION, 60).await;
    let result = result.expect("there is something");
    assert_eq!(result.end, "failed");
    assert!(result.problem.contains("ended suddenly"), "{result:?}");
    assert_eq!(result.progress.packets, 1);
    let records = setup.records(&result.session);
    assert_eq!(records[0]["result"], "unknown", "{records:?}");
    // The daemon goes on.
    client.ble_start_scan().await.expect("it starts");
    client.ble_stop_scan().await.expect("it stops");
}

#[tokio::test]
async fn without_the_helper_there_is_no_file() {
    // Not even started: as if another one had it.
    for (adapters, code, said) in [
        (broken(&[]), ErrorCode::Internal, "did not start"),
        (
            broken(&[Reply::Failed { errno: 1 }]),
            ErrorCode::Internal,
            "Operation not permitted",
        ),
        (
            I2cBus::new().adapters(),
            ErrorCode::Unsupported,
            "not available",
        ),
    ] {
        let setup = setup("ble_capture = true", adapters).await;
        let client = client(&setup.bus).await;
        let error = client.ble_capture_traffic(STATION, 60).await;
        let error = error.expect_err("nothing was captured");
        assert_eq!(error.code, code, "{error}");
        assert!(error.message.contains(said), "{error}");
        let sessions = client.sessions().await.expect("it answers");
        assert_eq!(sessions[0].state, SessionState::Open);
        let directory = setup.session(&sessions[0].id);
        assert!(!directory.join("trafico-1.btsnoop").exists());
        // Something wrong does not even create a record.
        for (address, seconds) in [("sensor", 5), (STATION, 0), (STATION, 3601)] {
            let error = client.ble_capture_traffic(address, seconds).await;
            assert_eq!(error.expect_err("wrong").code, ErrorCode::Unsupported);
        }
    }
}
