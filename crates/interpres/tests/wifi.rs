// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `WiFi` networks through the API, with a stand-in for `NetworkManager`.

mod common;

use std::sync::Arc;

use common::{client, serve};
use interpres::{hardware::Adapters, sim::I2cBus, wifi::Signal};
use interpres_client::{ErrorCode, RadioState};
use interpres_testing::{AccessPoint, Bus, NetworkManager, Sysfs};
use serde_json::Value;

const FIRST: &str = "02:00:00:00:00:01";
const SECOND: &str = "02:00:00:00:00:02";

/// The driver measures only the first access point.
fn adapters() -> Adapters {
    Adapters {
        wifi: Arc::new(|interface| {
            assert_eq!(interface, "wlan9");
            vec![Signal {
                bssid: [2, 0, 0, 0, 0, 1],
                dbm: -47,
                age_ms: 12,
            }]
        }),
        ..I2cBus::new().adapters()
    }
}

fn points() -> Vec<AccessPoint> {
    let hidden = AccessPoint {
        ssid: Vec::new(),
        flags: 0,
        rsn: 0,
        age: None,
        ..AccessPoint::new("", "02:00:00:00:00:03", 5180, 20)
    };
    vec![
        AccessPoint::new("Workshop", FIRST, 2437, 71),
        AccessPoint {
            age: Some(40),
            ..AccessPoint::new("Workshop", SECOND, 5500, 88)
        },
        hidden,
    ]
}

fn operations(bus: &Bus) -> Vec<Value> {
    let sessions = std::fs::read_dir(bus.directory().join("sessions")).expect("it exists");
    let read = |path: std::path::PathBuf| {
        std::fs::read_to_string(path.join("transacciones.jsonl")).expect("it exists")
    };
    let text: String = sessions.map(|s| read(s.expect("one").path())).collect();
    text.lines()
        .map(|line| serde_json::from_str(line).expect("it is JSON"))
        .collect()
}

#[tokio::test]
async fn networks_with_the_same_name_are_separate_and_units_too() {
    let bus = Bus::start_for_current_user();
    let manager = NetworkManager::start(&bus, points(), Some(0)).await;
    let _service = serve(&bus, &Sysfs::new(), "", adapters()).await;
    let client = client(&bus).await;

    let status = &client.wifi_status().await.expect("it answers")[0];
    assert_eq!((status.state, status.connected), (RadioState::On, true));
    assert_eq!(
        (status.interface.as_str(), status.network.channel),
        ("wlan9", 6)
    );
    assert_eq!(status.network.name, "Workshop");

    let scan = client.wifi_scan("").await.expect("it scans");
    assert!(scan.fresh && scan.note.is_empty());
    let addresses: Vec<_> = scan.networks.iter().map(|n| n.bssid.as_str()).collect();
    assert_eq!(addresses, [SECOND, FIRST, "02:00:00:00:00:03"]);
    let [strong, connected, hidden] = &scan.networks[..] else {
        panic!("there are three");
    };
    // Without a measurement there is only a percentage.
    assert_eq!((strong.strength_percent, strong.signal_known), (88, false));
    assert_eq!((strong.band.as_str(), strong.channel), ("5 GHz", 100));
    assert!(strong.age_known && (40..=42).contains(&strong.age_s));
    assert_eq!((connected.signal_dbm, connected.signal_known), (-47, true));
    assert_eq!(connected.security, "WPA2");
    assert!(connected.connected && !strong.connected);
    assert_eq!(
        (hidden.name.as_str(), hidden.security.as_str()),
        ("", "open")
    );
    assert!(!hidden.age_known);
    // Nothing else was asked for, so the connection is the same.
    assert_eq!(manager.calls(), ["RequestScan"]);
    let records = operations(&bus);
    assert_eq!(records[0]["operation"], "wifi.scan");
    assert_eq!(records[0]["details"]["networks"][1]["signal_dbm"], -47);
}

#[tokio::test]
async fn a_refused_scan_shows_what_was_known_and_says_so() {
    let bus = Bus::start_for_current_user();
    let manager = NetworkManager::start(&bus, points(), None).await;
    let _service = serve(&bus, &Sysfs::new(), "", adapters()).await;
    let client = client(&bus).await;
    let status = &client.wifi_status().await.expect("it answers")[0];
    assert!(!status.connected && status.network.bssid.is_empty());
    manager.refuse_scans(true);
    let scan = client.wifi_scan("wlan9").await.expect("it answers");
    assert!(!scan.fresh);
    assert!(scan.note.contains("immediately following previous scan"));
    assert_eq!(scan.networks.len(), 3);
}

#[tokio::test]
async fn a_signal_is_followed_and_every_reading_recorded() {
    let bus = Bus::start_for_current_user();
    let manager = NetworkManager::start(&bus, points(), Some(0)).await;
    let _service = serve(&bus, &Sysfs::new(), "", adapters()).await;
    let client = client(&bus).await;
    for strength in [70, 45, 20] {
        manager.strength(0, strength);
        let network = client.wifi_signal("", "").await.expect("it is heard");
        assert_eq!(network.strength_percent, strength);
        assert_eq!((network.signal_dbm, network.signal_known), (-47, true));
    }
    // The connected one never needs a scan, which would interrupt it.
    assert!(manager.calls().is_empty());
    let other = client.wifi_signal("", SECOND).await.expect("it is heard");
    assert!(!other.signal_known);
    assert_eq!(manager.calls(), ["RequestScan"]);
    client.wifi_signal("", SECOND).await.expect("it is heard");
    assert_eq!(manager.calls().len(), 1, "the last scan is recent");
    let missing = client.wifi_signal("", "02:00:00:00:00:99").await;
    assert_eq!(missing.expect_err("no").code, ErrorCode::NoResponse);

    let records = operations(&bus);
    assert_eq!(records.len(), 6);
    let strengths: Vec<_> = records[..3]
        .iter()
        .map(|r| r["details"]["network"]["strength_percent"].as_u64())
        .collect();
    assert_eq!(strengths, [Some(70), Some(45), Some(20)]);
    assert_eq!(records[5]["result"], "error");
    assert!(records.iter().all(|record| record["time"].is_string()));
}

#[tokio::test]
async fn each_state_of_the_radio_says_what_to_do() {
    let bus = Bus::start_for_current_user();
    let manager = NetworkManager::start(&bus, points(), None).await;
    let _service = serve(&bus, &Sysfs::new(), "", adapters()).await;
    let client = client(&bus).await;
    let expect = async |state, words: &str| {
        let status = &client.wifi_status().await.expect("it answers")[0];
        assert_eq!(status.state, state);
        assert!(status.action.contains(words), "{}", status.action);
        let error = client.wifi_scan("").await.expect_err("it cannot be used");
        assert_eq!(error.code, ErrorCode::Unsupported);
        assert_eq!(error.action, status.action);
    };
    manager.radio(false, true);
    expect(RadioState::Off, "nmcli radio wifi on").await;
    manager.radio(false, false);
    expect(RadioState::Blocked, "rfkill").await;
    manager.has_wifi(false);
    expect(RadioState::Missing, "has WiFi").await;
    let other = client.wifi_scan("eth0").await.expect_err("no");
    assert_eq!(other.code, ErrorCode::Unsupported);
    assert!(manager.calls().is_empty());
    manager.stop().await;
    expect(RadioState::NoService, "systemctl start NetworkManager").await;
}

/// The names of the networks are not shown.
#[tokio::test]
#[ignore = "uses the WiFi radio of this computer"]
async fn the_real_connection_is_the_same_after_a_scan() {
    if std::env::var_os("INTERPRES_TEST_CONTAINER").is_some() {
        eprintln!("a container has no radio, so nothing was checked");
        return;
    }
    let directory = tempfile::tempdir().expect("a directory");
    let recorder = interpres::sessions::Recorder::new(directory.path()).expect("it works");
    let operator = interpres::operations::Operator::new(recorder);
    let connection = zbus::Connection::system().await.expect("the system bus");
    let meter = Arc::new(interpres::wifi::kernel_signals);
    let wifi = interpres::wifi::Wifi::new(connection, operator, meter);
    let identity = async || {
        let output = std::process::Command::new("nmcli")
            .args([
                "-t",
                "-f",
                "UUID,DEVICE,TIMESTAMP-REAL",
                "connection",
                "show",
            ])
            .args(["--active"])
            .output();
        output.expect("nmcli works").stdout
    };
    let (before, active) = (wifi.status().await.expect("it works"), identity().await);
    let scan = wifi.scan("test", "").await.expect("it scans");
    let after = wifi.status().await.expect("it works");
    assert_eq!(identity().await, active);
    assert_eq!(before[0].connected, after[0].connected);
    assert_eq!(before[0].network.bssid, after[0].network.bssid);
    let measured = scan.networks.iter().filter(|n| n.signal_known).count();
    println!(
        "connected: {}, fresh: {} {}, {} networks, {measured} in dBm",
        after[0].connected,
        scan.fresh,
        scan.note,
        scan.networks.len(),
    );
}
