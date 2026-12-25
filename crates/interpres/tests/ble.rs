// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Bluetooth Low Energy through the API, with a stand-in for BlueZ.

mod common;

use std::time::Duration;

use common::{client, serve};
use interpres::sim::I2cBus;
use interpres_client::{
    BleScan, Client, ErrorCode, LiveStream, RadioState, StreamKind, StreamRecord,
};
use interpres_testing::{Bluez, Bus, Sysfs};
use serde_json::Value;
use tokio::sync::mpsc::Sender;

const STATION: &str = "C4:11:22:33:44:55";
const OTHER: &str = "D0:00:00:00:00:01";
const BATTERY: u16 = 0x0b;
const TEMPERATURE: u16 = 0x11;
const HUMIDITY: u16 = 0x14;

struct Setup {
    bus: Bus,
    bluez: Bluez,
    _sysfs: Sysfs,
    _service: Sender<()>,
}

async fn setup() -> Setup {
    let bus = Bus::start_for_current_user();
    let bluez = Bluez::start(&bus).await;
    let sysfs = Sysfs::new();
    let service = serve(&bus, &sysfs, "", I2cBus::new().adapters()).await;
    Setup {
        bus,
        bluez,
        _sysfs: sysfs,
        _service: service,
    }
}

impl Setup {
    /// Every record of every session.
    fn records(&self) -> Vec<Value> {
        let sessions = std::fs::read_dir(self.bus.directory().join("sessions")).expect("exists");
        let mut paths: Vec<_> = sessions.map(|s| s.expect("readable").path()).collect();
        paths.sort();
        let read = |path: &std::path::PathBuf| {
            std::fs::read_to_string(path.join("transacciones.jsonl")).expect("it exists")
        };
        let text: String = paths.iter().map(read).collect();
        text.lines()
            .map(|line| serde_json::from_str(line).expect("it is JSON"))
            .collect()
    }

    fn operations(&self) -> Vec<String> {
        let records = self.records();
        let named = records
            .iter()
            .filter(|record| record["type"] == "operation");
        named
            .map(|record| record["operation"].as_str().expect("a name").into())
            .collect()
    }

    /// A client connected to the station.
    async fn connected(&self) -> Client {
        let client = client(&self.bus).await;
        client.ble_start_scan().await.expect("it starts");
        self.bluez.announce(STATION, Some("Station"), -61).await;
        heard(&client, 1).await;
        client.ble_stop_scan().await.expect("it stops");
        client.ble_connect(STATION).await.expect("it connects");
        client
    }
}

/// Waits until a scan has so many devices.
async fn heard(client: &Client, count: usize) -> BleScan {
    for _ in 0..500 {
        let scan = client.ble_devices().await.expect("it scans");
        if scan.devices.len() >= count {
            return scan;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the devices were not heard");
}

async fn until(condition: impl Fn() -> bool) {
    for _ in 0..500 {
        if condition() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("it did not happen in time");
}

async fn next(stream: &mut LiveStream) -> StreamRecord {
    let record = tokio::time::timeout(Duration::from_secs(10), stream.next()).await;
    record
        .expect("it arrives in time")
        .expect("it works")
        .expect("it did not end")
}

#[tokio::test]
async fn a_scan_shows_what_is_heard_and_marks_what_is_not_known() {
    let setup = setup().await;
    setup.bluez.remember(OTHER, false).await;
    let client = client(&setup.bus).await;
    client.ble_start_scan().await.expect("it starts");
    setup.bluez.announce(STATION, None, -61).await;
    let scan = heard(&client, 1).await;
    assert!(scan.radio.scanning);
    // The remembered one is not near.
    assert_eq!(scan.devices.len(), 1);
    let device = &scan.devices[0];
    assert_eq!(
        (device.address.as_str(), device.name.as_str()),
        (STATION, "")
    );
    assert_eq!((device.rssi_dbm, device.rssi_known), (-61, true));
    assert_eq!(device.address_type, "random");
    let first = device.last_seen.clone();
    assert!(!first.is_empty());

    setup.bluez.announce(STATION, Some("Station"), -48).await;
    let mut now = scan;
    for _ in 0..500 {
        now = client.ble_devices().await.expect("it scans");
        if now.devices[0].last_seen > first {
            break;
        }
    }
    assert!(now.devices[0].last_seen > first);
    assert_eq!(now.devices[0].rssi_dbm, -48);
    assert_eq!(now.devices[0].name, "Station");

    let last = client.ble_stop_scan().await.expect("it stops");
    // BlueZ forgets the signal when it stops, and the result must not.
    assert!(last.devices[0].rssi_known && !last.radio.scanning);
    assert_eq!(setup.operations(), ["ble.scan"]);
    let records = setup.records();
    assert_eq!(records[0]["details"]["devices"][0]["address"], STATION);
    let error = client.ble_devices().await.expect_err("it ended");
    assert_eq!(error.code, ErrorCode::NotAcquired);
}

#[tokio::test]
async fn scans_are_shared_and_end_with_the_last_client() {
    let setup = setup().await;
    let (first, second) = (client(&setup.bus).await, client(&setup.bus).await);
    first.ble_start_scan().await.expect("it starts");
    first.ble_start_scan().await.expect("it changes nothing");
    second.ble_start_scan().await.expect("it starts");
    first.ble_stop_scan().await.expect("it stops");
    let expected = ["SetDiscoveryFilter", "StartDiscovery"];
    assert_eq!(setup.bluez.calls(), expected);
    setup.bluez.announce(STATION, None, -70).await;
    heard(&second, 1).await;
    // A client that dies stops scanning too.
    drop(second);
    let stopped = || {
        setup
            .bluez
            .calls()
            .last()
            .is_some_and(|c| c == "StopDiscovery")
    };
    until(stopped).await;
    until(|| setup.operations().len() == 2).await;
}

#[tokio::test]
async fn each_state_of_the_radio_is_explained_and_nobody_turns_it_on() {
    let setup = setup().await;
    let client = client(&setup.bus).await;
    for (power, state, words) in [
        (Some("off"), RadioState::Off, "bluetoothctl power on"),
        (Some("off-blocked"), RadioState::Blocked, "rfkill"),
        (None, RadioState::Missing, "firmware"),
    ] {
        setup.bluez.power(power);
        let radio = client.ble_radio().await.expect("it answers");
        assert_eq!(radio.state, state);
        let error = client.ble_start_scan().await.expect_err("it is not on");
        assert_eq!(error.code, ErrorCode::Unsupported);
        assert!(error.action.contains(words), "{error}");
        assert_eq!(error.action, radio.action);
    }
    setup.bluez.power(Some("on"));
    let radio = client.ble_radio().await.expect("it answers");
    assert_eq!((radio.state, radio.action.as_str()), (RadioState::On, ""));
    assert_eq!(radio.bus, "bluetooth-hci0/ble");
    assert!(setup.bluez.calls().is_empty());
}

#[tokio::test]
async fn without_the_service_or_the_flag_it_says_so() {
    let bus = Bus::start_for_current_user();
    let _service = serve(&bus, &Sysfs::new(), "", I2cBus::new().adapters()).await;
    let first = client(&bus).await;
    let radio = first.ble_radio().await.expect("it answers");
    assert_eq!(radio.state, RadioState::NoService);
    let error = first.ble_start_scan().await.expect_err("nothing runs");
    assert!(error.action.contains("systemctl start bluetooth"));

    let bus = Bus::start_for_current_user();
    let _service = serve(&bus, &Sysfs::new(), "ble = false", I2cBus::new().adapters()).await;
    let error = client(&bus).await.ble_radio().await.expect_err("disabled");
    assert_eq!(error.code, ErrorCode::Unsupported);
    assert!(error.action.contains("ble = true"));
}

#[tokio::test]
async fn services_are_listed_and_only_what_is_readable_is_read() {
    let setup = setup().await;
    let client = client(&setup.bus).await;
    setup.bluez.remember(OTHER, false).await;
    let error = client.ble_connect(OTHER).await.expect_err("not heard");
    assert_eq!(error.code, ErrorCode::NoResponse);

    client.ble_start_scan().await.expect("it starts");
    setup.bluez.announce(STATION, None, -61).await;
    heard(&client, 1).await;
    let services = client.ble_connect(STATION).await.expect("it connects");
    let names: Vec<_> = services.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["Battery", "Environmental Sensing"]);
    assert!(services[0].uuid.starts_with("0000180f"));
    let battery = &services[0].characteristics[0];
    assert_eq!(
        (battery.handle, battery.name.as_str()),
        (BATTERY, "Battery Level")
    );
    assert!(battery.can_read() && battery.can_subscribe());
    let humidity = &services[1].characteristics[1];
    assert_eq!(humidity.operations, ["read", "write"]);

    let value = client.ble_read(STATION, BATTERY).await.expect("it reads");
    assert_eq!(value, [87]);
    let error = client.ble_read(STATION, TEMPERATURE).await.expect_err("no");
    assert_eq!(error.code, ErrorCode::Unsupported);
    assert!(error.message.contains("It permits: notify"), "{error}");
    let error = client.ble_read(STATION, 0x99).await.expect_err("no");
    assert_eq!(error.code, ErrorCode::Unsupported);
    setup.bluez.needs_pairing(true);
    let error = client.ble_read(STATION, BATTERY).await.expect_err("no");
    assert_eq!(error.code, ErrorCode::BusFailure);
    assert!(error.message.contains("Read not authorized"), "{error}");
    assert!(error.action.contains("does not pair"));

    client.ble_disconnect(STATION).await.expect("it is its own");
    client.ble_stop_scan().await.expect("it stops");
    let expected = [
        "ble.connect",
        "ble.read",
        "ble.read",
        "ble.disconnect",
        "ble.scan",
    ];
    assert_eq!(setup.operations(), expected);
    let records = setup.records();
    assert_eq!(records[1]["read"], "57");
    assert_eq!(records[1]["parameters"]["device"], STATION);
    assert_eq!(records[2]["result"], "error");
    assert!(
        !setup
            .bluez
            .calls()
            .iter()
            .any(|call| call.contains("Write"))
    );
}

#[tokio::test]
async fn notifications_keep_their_order_and_reach_the_session() {
    let setup = setup().await;
    let client = setup.connected().await;
    let mut stream = client
        .ble_subscribe(STATION, TEMPERATURE)
        .await
        .expect("it notifies");
    assert_eq!(stream.kind(), StreamKind::Messages);
    let error = client.ble_subscribe(STATION, TEMPERATURE).await;
    assert_eq!(error.expect_err("twice").code, ErrorCode::Busy);
    let error = client.ble_subscribe(STATION, HUMIDITY).await;
    assert_eq!(error.expect_err("no").code, ErrorCode::Unsupported);

    let values: [&[u8]; 4] = [&[1, 2], &[1, 2], &[], &[3]];
    for value in values {
        setup.bluez.notify("char0011", value);
    }
    for value in values {
        let StreamRecord::Data { data, .. } = next(&mut stream).await else {
            panic!("it is not data");
        };
        assert_eq!(data, value);
    }
    client
        .ble_unsubscribe(STATION, TEMPERATURE)
        .await
        .expect("it ends");
    assert!(!setup.bluez.is_subscribed("char0011"));

    let records = setup.records();
    let at = |name: &str| records.iter().position(|record| record["type"] == name);
    let (intent, data) = (at("intent").expect("before"), at("data").expect("data"));
    assert!(intent < data);
    assert_eq!(records[intent]["operation"], "ble.subscribe");
    assert!(records[intent].get("voltage_mv").is_none());
    let received: Vec<_> = records.iter().filter(|r| r["type"] == "data").collect();
    let bytes: Vec<_> = received.iter().map(|r| r["read"].as_str()).collect();
    assert_eq!(bytes, [Some("0102"), Some("0102"), Some(""), Some("03")]);
    assert_eq!(received[0]["from"], format!("{STATION}/0011"));
    let last = records.last().expect("records");
    assert_eq!(last["operation"], "ble.stop");
    assert_eq!(last["details"]["notifications"], 4);
    assert!(
        !setup
            .bluez
            .calls()
            .iter()
            .any(|call| call.contains("Write"))
    );

    // It is a request, not a write.
    client.close_session().await.expect("it closes");
    let session = &client.sessions().await.expect("a list")[0];
    let metadata = client.session_metadata(&session.id).await.expect("it is");
    assert!(metadata.contains("writes = 0"), "{metadata}");
    assert!(metadata.contains("requests = 1"), "{metadata}");
    assert!(metadata.contains("id = \"bluetooth-hci0\""), "{metadata}");
}

#[tokio::test]
async fn a_device_that_leaves_ends_the_subscription() {
    let setup = setup().await;
    let client = setup.connected().await;
    let mut stream = client
        .ble_subscribe(STATION, TEMPERATURE)
        .await
        .expect("it notifies");
    setup.bluez.notify("char0011", &[7]);
    setup.bluez.leave(STATION);
    assert!(matches!(next(&mut stream).await, StreamRecord::Data { data, .. } if data == [7]));
    let StreamRecord::End { reason } = next(&mut stream).await else {
        panic!("it did not end");
    };
    assert!(reason.contains("disconnected"), "{reason}");
    let error = client.ble_read(STATION, BATTERY).await.expect_err("gone");
    assert_eq!(error.code, ErrorCode::Disconnected);
    // The same client can connect again.
    client.ble_connect(STATION).await.expect("it came back");
    client.ble_read(STATION, BATTERY).await.expect("it reads");
}

#[tokio::test]
async fn a_device_has_one_client_and_is_left_when_it_dies() {
    let setup = setup().await;
    let first = setup.connected().await;
    let second = client(&setup.bus).await;
    let error = second.ble_connect(STATION).await.expect_err("in use");
    assert_eq!(error.code, ErrorCode::Busy);
    let error = second.ble_read(STATION, BATTERY).await.expect_err("no");
    assert_eq!(error.code, ErrorCode::NotAcquired);
    let stream = first
        .ble_subscribe(STATION, BATTERY)
        .await
        .expect("it notifies");
    drop((first, stream));
    let left = || {
        setup
            .bluez
            .calls()
            .last()
            .is_some_and(|c| c == "Disconnect")
    };
    until(left).await;
    until(|| {
        setup
            .operations()
            .last()
            .is_some_and(|o| o == "ble.disconnect")
    })
    .await;
    second.ble_connect(STATION).await.expect("it is free");
}

#[tokio::test]
async fn a_connection_of_another_program_stays() {
    let setup = setup().await;
    setup.bluez.remember(OTHER, true).await;
    let client = client(&setup.bus).await;
    client.ble_connect(OTHER).await.expect("it was connected");
    client.ble_read(OTHER, BATTERY).await.expect("it reads");
    client.ble_disconnect(OTHER).await.expect("it is left");
    assert_eq!(setup.bluez.calls(), ["ReadValue char000b"]);
    let records = setup.records();
    assert_eq!(records.last().expect("one")["details"]["closed"], false);
}

#[tokio::test]
async fn a_failed_connection_is_free_again() {
    let setup = setup().await;
    let client = setup.connected().await;
    client.ble_disconnect(STATION).await.expect("it is its own");
    setup.bluez.unreachable(true);
    let error = client.ble_connect(STATION).await.expect_err("far");
    assert_eq!(error.code, ErrorCode::BusFailure);
    assert!(error.message.contains("le-connection-abort-by-local"));
    let error = client.ble_disconnect(STATION).await.expect_err("nothing");
    assert_eq!(error.code, ErrorCode::NotAcquired);
}

#[tokio::test]
async fn only_bluez_can_say_that_a_device_was_heard() {
    let setup = setup().await;
    setup.bluez.remember(OTHER, false).await;
    let client = client(&setup.bus).await;
    client.ble_start_scan().await.expect("it starts");
    let liar = setup.bus.connect().await;
    let changed = std::collections::HashMap::from([("RSSI", zbus::Variant::from(-20_i16))]);
    let body = ("org.bluez.Device1", changed, Vec::<String>::new());
    let place = "/org/bluez/hci0/dev_D0_00_00_00_00_01";
    let properties = "org.freedesktop.DBus.Properties";
    liar.emit_signal(None::<&str>, place, properties, "PropertiesChanged", &body)
        .await
        .expect("it is sent");
    // What BlueZ says later arrives, so the other one had time to arrive.
    setup.bluez.announce(STATION, None, -61).await;
    let scan = heard(&client, 1).await;
    assert_eq!(scan.devices.len(), 1);
    assert_eq!(scan.devices[0].address, STATION);
}

/// Only listens, for a few seconds, and does not show the addresses of anybody.
#[tokio::test]
#[ignore = "uses the Bluetooth radio of this computer"]
async fn the_real_radio_hears_devices() {
    if std::env::var_os("INTERPRES_TEST_CONTAINER").is_some() {
        eprintln!("a container has no radio, so nothing was checked");
        return;
    }
    let directory = tempfile::tempdir().expect("a directory");
    let recorder = interpres::sessions::Recorder::new(directory.path()).expect("it works");
    let operator = interpres::operations::Operator::new(recorder);
    let connection = zbus::Connection::system().await.expect("the system bus");
    let radio = interpres::ble::Radio::new(connection, operator);
    let state = radio.radio().await.expect("it answers");
    println!("radio: {:?} on {}", state.state, state.bus);
    radio.start_scan("test", "test").await.expect("it is on");
    tokio::time::sleep(Duration::from_secs(8)).await;
    let scan = radio.stop_scan("test").await.expect("it stops");
    let with = |f: fn(&interpres_client::BleDevice) -> bool| {
        scan.devices.iter().filter(|device| f(device)).count()
    };
    println!(
        "{} devices, {} with a signal, {} with a name, {} with services, {} random",
        scan.devices.len(),
        with(|d| d.rssi_known),
        with(|d| !d.name.is_empty()),
        with(|d| !d.services.is_empty()),
        with(|d| d.address_type == "random"),
    );
}
