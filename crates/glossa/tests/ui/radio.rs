// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! CU-08: nearby Bluetooth devices, their values and notifications, and `WiFi`.

use std::time::Duration;

use adw::prelude::*;
use interpres::sim::{AirTraffic, I2cBus};

use crate::{
    Case, ENGLISH, SPANISH,
    stage::{Equipment, User},
};

pub const CASES: &[Case] = &[
    ("ble_radio_states", ENGLISH, states),
    ("ble_traffic", ENGLISH, traffic),
    ("ble_traffic_ends_with_the_page", ENGLISH, traffic_ends),
    ("ble_list_does_not_move", ENGLISH, list),
    ("ble_reads_and_notifies", ENGLISH, device),
    ("ble_device_leaves", ENGLISH, leaves),
    ("ble_in_spanish", SPANISH, spanish),
    ("wifi_networks", ENGLISH, networks),
    ("wifi_signal", ENGLISH, signal),
    ("wifi_radio_states", ENGLISH, wifi_states),
];

const STATION: &str = "C4:11:22:33:44:55";
const OTHER: &str = "D0:00:00:00:00:01";

fn open(page: &str) -> (Equipment, User) {
    let mut equipment = Equipment::new();
    equipment.start_simple();
    let user = User::start(&equipment, 360);
    user.press(page);
    (equipment, user)
}

fn is_enabled(user: &User, text: &str) -> bool {
    user.sees(text) && user.button(text).is_sensitive()
}

fn states() {
    let (mut equipment, user) = open("Bluetooth LE");
    user.until("it can be used", |u| is_enabled(u, "Look for devices"));
    user.expect_usable();
    for (power, title, action) in [
        (Some("off"), "Bluetooth is off", "Interpres never does it"),
        (Some("off-blocked"), "Bluetooth is blocked", "airplane mode"),
        (None, "This computer has no Bluetooth", "USB adapter"),
    ] {
        equipment.bluez.power(power);
        user.expect(title);
        user.expect(action);
        assert!(!user.sees("Look for devices"));
        user.expect_usable();
    }
    equipment.bluez.power(Some("on"));
    user.expect("Look for devices");
    let bluez = equipment.bluez.clone();
    equipment.run(async move { bluez.stop().await });
    user.expect("The Bluetooth service is not running");
    equipment.stop();
    user.expect("There is no connection with Interpres.");
    equipment.start("ble = false", I2cBus::new().adapters());
    user.expect("administrator can turn on ble");
    assert!(!user.sees("Look for devices"));
}

/// The addresses in the list, from top to bottom.
fn addresses(user: &User) -> Vec<String> {
    let mut found: Vec<_> = user
        .widgets()
        .into_iter()
        .filter_map(|widget| {
            let y = widget.compute_bounds(&user.window)?.y();
            let text = widget.downcast::<gtk::Label>().ok()?.text();
            let address = text
                .get(..17)
                .filter(|start| start.matches(':').count() == 5)?;
            Some((y, address.to_owned()))
        })
        .collect();
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    found.into_iter().map(|(_, address)| address).collect()
}

fn list() {
    let (equipment, user) = open("Bluetooth LE");
    user.expect("Nothing is sent to them until you open one.");
    user.press("Look for devices");
    user.expect("Looking for devices…");
    equipment.announce(OTHER, None, -88);
    user.expect("Without a name");
    equipment.announce(STATION, Some("Station"), -61);
    user.expect("2 devices heard");
    // New rows have no place until they are drawn.
    user.rest();
    assert_eq!(addresses(&user), [OTHER, STATION]);
    equipment.announce(STATION, Some("Station"), -48);
    user.expect("-48 dBm");
    assert_eq!(addresses(&user), [OTHER, STATION], "it did not move");
    user.expect_usable();
    user.press("Put the strongest first");
    user.until("they are in order", |user| {
        addresses(user) == [STATION, OTHER]
    });

    user.press("Filter the list");
    let widgets = user.widgets();
    let mut searches = widgets.iter().filter_map(|w| w.downcast_ref());
    let search: &gtk::SearchEntry = searches.next().expect("there is a search");
    search.set_text("stat");
    user.expect("1 shown of 2 devices heard");
    assert_eq!(addresses(&user), [STATION]);
    search.set_text("battery");
    user.expect("2 devices heard");
    let mut lists = widgets.iter().filter_map(|w| w.downcast_ref());
    let signal: &gtk::DropDown = lists.next().expect("there is a signal");
    signal.set_selected(2);
    user.expect("1 shown of 2 devices heard");
    user.expect_usable();
    user.picture("ble-filter");

    user.press("Stop looking");
    user.expect("Look for devices");
    let calls = || equipment.bluez.calls();
    assert_eq!(calls().last().map(String::as_str), Some("StopDiscovery"));
    // Leaving the page also ends it.
    user.press("Look for devices");
    user.expect("Stop looking");
    user.back();
    user.until("it stops", |_| {
        calls()
            .iter()
            .filter(|call| *call == "StopDiscovery")
            .count()
            == 2
    });
}

/// Opens the station.
fn connect(equipment: &Equipment, user: &User) {
    user.press("Look for devices");
    user.expect("Looking for devices…");
    equipment.announce(STATION, Some("Station"), -61);
    user.press("Station");
    user.expect("Connected");
    user.expect("Environmental Sensing");
}

fn device() {
    let (equipment, user) = open("Bluetooth LE");
    connect(&equipment, &user);
    // A device can be written, but not from here.
    user.expect("can be written, but not from here");
    user.press_nth("Read", 0);
    user.expect("57");
    user.expect_usable();
    user.picture("ble-device");
    user.press_nth("Receive notifications", 0);
    user.press_nth("Receive notifications", 1);
    user.until("both are active", |_| {
        ["char000b", "char0011"]
            .iter()
            .all(|one| equipment.bluez.is_subscribed(one))
    });
    user.press("Notifications");
    for value in 0..5 {
        equipment.bluez.notify("char0011", &[value, 9]);
        // Two sockets have no order between them.
        user.expect(&format!("Temperature: 0{value} 09"));
        equipment.bluez.notify("char000b", &[90 - value]);
        user.expect(&format!("Battery Level: {:02X}", 90 - value));
    }
    let rows: Vec<_> = user
        .texts()
        .into_iter()
        .filter(|text| text.contains("Temperature: "))
        .collect();
    let values = rows.iter().map(|row| row.rsplit(": ").next().expect("one"));
    let values: Vec<_> = values.collect();
    assert_eq!(values, ["00 09", "01 09", "02 09", "03 09", "04 09"]);
    user.expect_usable();
    user.picture("ble-notifications");

    // Only one ends.
    user.press("Services");
    user.press_nth("Receive notifications", 1);
    user.until("it ends", |_| !equipment.bluez.is_subscribed("char0011"));
    assert!(equipment.bluez.is_subscribed("char000b"));
    user.back();
    user.until("it leaves the device", |_| {
        equipment
            .bluez
            .calls()
            .iter()
            .any(|call| call == "Disconnect")
    });
    let calls = equipment.bluez.calls();
    assert!(!calls.iter().any(|call| call.starts_with("WriteValue")));
}

fn leaves() {
    let (equipment, user) = open("Bluetooth LE");
    connect(&equipment, &user);
    user.press_nth("Receive notifications", 1);
    user.until("it is active", |_| {
        equipment.bluez.is_subscribed("char0011")
    });
    equipment.bluez.leave(STATION);
    user.expect("The device disconnected");
    assert!(!is_enabled(&user, "Read"));
    user.press("Connect");
    user.expect("Connected");
    user.until("it can be read", |user| is_enabled(user, "Read"));
    // Nothing subscribed again by itself.
    assert!(!equipment.bluez.is_subscribed("char0011"));

    equipment.bluez.leave(STATION);
    equipment.bluez.unreachable(true);
    user.press_nth("Read", 0);
    user.expect("The device disconnected");
    user.press("Connect");
    user.expect("It did not work");
    user.press("Technical details");
    user.expect("le-connection-abort-by-local");
    user.expect_usable();
    user.expect("Not connected");
}

/// Opens the station, with its traffic allowed.
fn with_traffic() -> (Equipment, User, AirTraffic) {
    let air = AirTraffic::default();
    let mut equipment = Equipment::new();
    equipment.start("ble_capture = true", air.adapters());
    let user = User::start(&equipment, 360);
    user.press("Bluetooth LE");
    connect(&equipment, &user);
    (equipment, user, air)
}

fn record(user: &User) {
    user.press("Record the traffic…");
    user.expect("Record the traffic of this device?");
    user.expect_usable();
    user.press("Record");
    user.expect("Recording the traffic: 0 packets");
    user.expect("Connected");
}

fn traffic() {
    let (equipment, user, air) = with_traffic();
    let station = [0xc4, 0x11, 0x22, 0x33, 0x44, 0x55];
    record(&user);
    air.announce(station);
    air.announce([0xd0, 0, 0, 0, 0, 1]);
    user.expect("Recording the traffic: 1 packet");
    user.expect_usable();
    user.picture("ble-traffic");
    // It continues while the window changes, and the rest of the page works.
    user.resize(1200);
    user.wait(Duration::from_secs(1));
    user.resize(360);
    air.announce(station);
    user.expect("Recording the traffic: 2 packets");
    user.press_nth("Read", 0);
    user.press("Stop recording");
    user.expect("Recorded 2 packets, in trafico-1.btsnoop of the session.");
    user.expect("Left out: 1 of other devices or unknown, 0 that can have keys.");
    assert!(!user.sees("INCOMPLETE") && !user.sees("Recording the traffic"));
    user.expect_usable();
    user.picture("ble-traffic-result");
    drop(equipment);
}

fn traffic_ends() {
    let (_equipment, user, _air) = with_traffic();
    record(&user);
    user.back();
    user.press("Station");
    user.expect("Battery Level");
    // The other one ended, so this one can start.
    user.wait(Duration::from_secs(1));
    record(&user);
}

fn spanish() {
    let (equipment, user) = open("Bluetooth LE");
    user.press("Buscar dispositivos");
    user.expect("Buscando dispositivos…");
    equipment.announce(STATION, None, -61);
    user.expect("Sin nombre");
    user.expect("1 dispositivo oído");
    user.press("Detener la búsqueda");
    user.press("Sin nombre");
    user.expect("Conectado");
    user.expect("se puede escribir, pero no desde aquí");
    user.expect_usable();
}

fn networks() {
    let (equipment, user) = open("WiFi");
    user.expect("connected to Workshop, 71 %");
    user.expect("Looking for networks does not change the connection.");
    user.press("Look for networks");
    user.expect("3 access points");
    // Those with the same name are separate, and nothing is converted.
    user.expect("02:00:00:00:00:01");
    user.expect("02:00:00:00:00:02");
    user.expect("88 %");
    assert!(!user.sees("dBm"), "nobody knows it here");
    user.expect("heard 40 s ago");
    user.expect("Hidden network");
    user.expect("without a password");
    user.expect("it is unknown when it was heard");
    user.expect_usable();
    user.picture("wifi");
    equipment.networks.refuse_scans(true);
    user.press("Look for networks");
    user.expect("The system did not look again");
    let calls = equipment.networks.calls();
    assert!(calls.iter().all(|call| call.contains("Scan")), "{calls:?}");
}

fn signal() {
    let (equipment, user) = open("WiFi");
    user.press("Look for networks");
    user.expect("3 access points");
    user.press_nth("Workshop", 0);
    // The strongest is first, but its age says that it may not be true any more.
    user.expect("88 %");
    user.expect("heard 40 s ago");
    user.expect("so its signal only changes");
    user.back();
    user.press_nth("Workshop", 1);
    user.expect("71 %");
    equipment.networks.strength(0, 35);
    user.expect("35 %");
    user.expect("Quality that NetworkManager calculates");
    user.expect("Power that the radio measured");
    assert!(!user.sees("so its signal only changes"));
    user.wait(Duration::from_secs(3));
    user.expect_usable();
    user.picture("wifi-signal");
    user.back();
    user.press("Hidden network");
    user.expect("so its signal only changes");
    user.expect("it is unknown when it was heard");
    user.expect_usable();
}

fn wifi_states() {
    let (mut equipment, user) = open("WiFi");
    user.expect("Look for networks");
    for (enabled, hardware, title) in [
        (false, true, "WiFi is off"),
        (true, false, "WiFi is blocked"),
    ] {
        equipment.networks.radio(enabled, hardware);
        user.expect(title);
        assert!(!user.sees("Look for networks"));
        user.expect_usable();
    }
    equipment.networks.radio(true, true);
    user.expect("Look for networks");
    equipment.networks.has_wifi(false);
    user.expect("This computer has no WiFi");
    equipment.stop();
    user.expect("There is no connection with Interpres. Trying again…");
    assert!(!user.sees("This computer has no WiFi"));
    user.expect_usable();
}
