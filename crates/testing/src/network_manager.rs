// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! A stand-in for `NetworkManager`, with the objects and properties of its
//! documentation. It never touches the network of this computer.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use rustix::time::{ClockId, clock_gettime};
use zbus::{Connection, DBusError, ObjectPath, OwnedObjectPath, OwnedVariant, interface};

use crate::Bus;

const ROOT: &str = "/org/freedesktop/NetworkManager";
const DEVICE: &str = "/org/freedesktop/NetworkManager/Devices/3";
/// An interface that this computer does not have.
const INTERFACE: &str = "wlan9";

#[derive(Debug, DBusError)]
#[zbus(prefix = "org.freedesktop.NetworkManager.Device")]
pub enum Refusal {
    #[zbus(error)]
    ZBus(zbus::Error),
    NotAllowed(String),
}

/// An access point, as its properties say.
#[derive(Clone)]
pub struct AccessPoint {
    pub ssid: Vec<u8>,
    pub bssid: String,
    pub frequency: u32,
    pub strength: u8,
    pub flags: u32,
    pub wpa: u32,
    pub rsn: u32,
    /// Seconds since it was heard, or nothing if it never was.
    pub age: Option<i32>,
}

impl AccessPoint {
    /// A network with WPA2 that was just heard.
    #[must_use]
    pub fn new(name: &str, bssid: &str, frequency: u32, strength: u8) -> Self {
        Self {
            ssid: name.into(),
            bssid: bssid.into(),
            frequency,
            strength,
            flags: 1,
            wpa: 0,
            rsn: 0x188,
            age: Some(0),
        }
    }
}

struct State {
    enabled: bool,
    hardware: bool,
    has_wifi: bool,
    refuses: bool,
    points: Vec<AccessPoint>,
    current: Option<usize>,
    last_scan: i64,
    calls: Vec<String>,
}

type Shared = Arc<Mutex<State>>;

/// The service. It lives as long as the test.
pub struct NetworkManager {
    connection: Connection,
    state: Shared,
}

struct Manager(Shared);
struct Common;
struct Wireless(Shared);
struct Point(Shared, usize);

fn lock(state: &Shared) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

fn milliseconds() -> i64 {
    let now = clock_gettime(ClockId::Boottime);
    now.tv_sec * 1000 + now.tv_nsec / 1_000_000
}

fn path(text: &str) -> OwnedObjectPath {
    ObjectPath::try_from(text).expect("it is valid").into()
}

fn point(index: usize) -> String {
    format!("{ROOT}/AccessPoint/{index}")
}

#[interface(name = "org.freedesktop.NetworkManager")]
impl Manager {
    fn get_devices(&self) -> Vec<OwnedObjectPath> {
        let has = lock(&self.0).has_wifi;
        has.then(|| path(DEVICE)).into_iter().collect()
    }

    fn activate_connection(&self, _a: OwnedObjectPath, _b: OwnedObjectPath, _c: OwnedObjectPath) {
        lock(&self.0).calls.push("ActivateConnection".into());
    }

    fn deactivate_connection(&self, _a: OwnedObjectPath) {
        lock(&self.0).calls.push("DeactivateConnection".into());
    }

    #[zbus(property)]
    fn wireless_enabled(&self) -> bool {
        lock(&self.0).enabled
    }

    #[zbus(property)]
    fn set_wireless_enabled(&self, on: bool) {
        lock(&self.0).calls.push(format!("WirelessEnabled={on}"));
    }

    #[zbus(property)]
    fn wireless_hardware_enabled(&self) -> bool {
        lock(&self.0).hardware
    }
}

#[interface(name = "org.freedesktop.NetworkManager.Device")]
impl Common {
    fn disconnect(&self) {
        panic!("nobody may disconnect");
    }

    #[zbus(property)]
    fn device_type(&self) -> u32 {
        2
    }

    #[zbus(property)]
    fn interface(&self) -> &str {
        INTERFACE
    }

    #[zbus(property)]
    fn state(&self) -> u32 {
        100
    }
}

#[interface(name = "org.freedesktop.NetworkManager.Device.Wireless")]
impl Wireless {
    fn get_all_access_points(&self) -> Vec<OwnedObjectPath> {
        let count = lock(&self.0).points.len();
        (0..count).map(|index| path(&point(index))).collect()
    }

    fn request_scan(&self, options: HashMap<String, OwnedVariant>) -> Result<(), Refusal> {
        assert!(options.is_empty());
        let mut state = lock(&self.0);
        state.calls.push("RequestScan".into());
        if state.refuses {
            let message = "Scanning not allowed immediately following previous scan";
            return Err(Refusal::NotAllowed(message.into()));
        }
        let state = Arc::clone(&self.0);
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(50)).await;
            lock(&state).last_scan = milliseconds();
        });
        Ok(())
    }

    #[zbus(property)]
    fn active_access_point(&self) -> OwnedObjectPath {
        let current = lock(&self.0).current;
        path(&current.map_or_else(|| "/".into(), point))
    }

    #[zbus(property)]
    fn bitrate(&self) -> u32 {
        866_700
    }

    #[zbus(property)]
    fn last_scan(&self) -> i64 {
        lock(&self.0).last_scan
    }
}

#[interface(name = "org.freedesktop.NetworkManager.AccessPoint")]
impl Point {
    #[zbus(property)]
    fn ssid(&self) -> Vec<u8> {
        lock(&self.0).points[self.1].ssid.clone()
    }

    #[zbus(property)]
    fn hw_address(&self) -> String {
        lock(&self.0).points[self.1].bssid.clone()
    }

    #[zbus(property)]
    fn frequency(&self) -> u32 {
        lock(&self.0).points[self.1].frequency
    }

    #[zbus(property)]
    fn strength(&self) -> u8 {
        lock(&self.0).points[self.1].strength
    }

    #[zbus(property)]
    fn flags(&self) -> u32 {
        lock(&self.0).points[self.1].flags
    }

    #[zbus(property)]
    fn wpa_flags(&self) -> u32 {
        lock(&self.0).points[self.1].wpa
    }

    #[zbus(property)]
    fn rsn_flags(&self) -> u32 {
        lock(&self.0).points[self.1].rsn
    }

    #[zbus(property)]
    fn last_seen(&self) -> i32 {
        let age = lock(&self.0).points[self.1].age;
        let now = i32::try_from(milliseconds() / 1000).expect("a recent start");
        age.map_or(-1, |age| now - age)
    }
}

#[allow(clippy::missing_panics_doc, reason = "tests fail by panicking")]
impl NetworkManager {
    /// Starts it with a radio that is on and has these access points.
    pub async fn start(bus: &Bus, points: Vec<AccessPoint>, current: Option<usize>) -> Self {
        let count = points.len();
        let state = Arc::new(Mutex::new(State {
            enabled: true,
            hardware: true,
            has_wifi: true,
            refuses: false,
            points,
            current,
            last_scan: -1,
            calls: Vec::new(),
        }));
        let mut builder = zbus::connection::Builder::address(bus.address())
            .serve_at(ROOT, Manager(Arc::clone(&state)))
            .serve_at(DEVICE, Common)
            .serve_at(DEVICE, Wireless(Arc::clone(&state)));
        for index in 0..count {
            builder = builder.serve_at(point(index), Point(Arc::clone(&state), index));
        }
        let connection = builder
            .name("org.freedesktop.NetworkManager")
            .build()
            .await
            .expect("the bus lets it have its name");
        Self { connection, state }
    }

    /// Changes the radio: whether it is enabled and whether its switch is on.
    pub fn radio(&self, enabled: bool, hardware: bool) {
        let mut state = lock(&self.state);
        (state.enabled, state.hardware) = (enabled, hardware);
    }

    /// Whether the computer has `WiFi`.
    pub fn has_wifi(&self, has: bool) {
        lock(&self.state).has_wifi = has;
    }

    /// Makes it refuse every scan, as after another one.
    pub fn refuse_scans(&self, refuses: bool) {
        lock(&self.state).refuses = refuses;
    }

    /// Changes the signal of an access point.
    pub fn strength(&self, index: usize, strength: u8) {
        lock(&self.state).points[index].strength = strength;
    }

    /// Everything that was asked for that could change something.
    #[must_use]
    pub fn calls(&self) -> Vec<String> {
        lock(&self.state).calls.clone()
    }

    /// Leaves the bus.
    pub async fn stop(self) {
        self.connection.close().await.expect("it closes");
    }
}
