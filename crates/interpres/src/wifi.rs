// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `WiFi` networks and their signal, through `NetworkManager`. It asks for scans and
//! reads. Nothing here can connect, disconnect, or change a profile or the radio.

use std::{collections::HashMap, sync::Arc, time::Duration};

use interpres_client::{ApiError, ErrorCode, RadioState, WifiNetwork, WifiScan, WifiStatus};
use interpres_common::session::{Equipment, Request, UsedBridge};
use rustix::time::{ClockId, clock_gettime};
use serde_json::{Value as Json, json};
use tokio::time::{Instant, timeout};
use zbus::{Connection, OwnedObjectPath, Variant, fdo::DBusProxy, names::BusName};

use crate::{
    operations::{Operator, Recorded},
    properties::{Properties, bytes, clean, get, is, text},
};

mod kernel;

pub use kernel::signals as kernel_signals;

const SERVICE: &str = "org.freedesktop.NetworkManager";
const ROOT: &str = "/org/freedesktop/NetworkManager";
const DEVICE: &str = "org.freedesktop.NetworkManager.Device";
const WIRELESS: &str = "org.freedesktop.NetworkManager.Device.Wireless";
const ACCESS_POINT: &str = "org.freedesktop.NetworkManager.AccessPoint";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";

/// Values of `NetworkManager`'s own enumerations.
const TYPE_WIFI: u32 = 2;
const STATE_ACTIVATED: u32 = 100;

const ANSWER: Duration = Duration::from_secs(5);
/// A radio listens on each channel for a moment.
const SCAN: Duration = Duration::from_secs(15);
const TICK: Duration = Duration::from_millis(200);
/// While a network that is not the connected one is followed, how old its reading can
/// be before another scan is asked for.
const FRESH_MS: i64 = 10_000;

/// A signal in dBm that the kernel's driver measured.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Signal {
    pub bssid: [u8; 6],
    pub dbm: i16,
    pub age_ms: u32,
}

/// Reads the signals of an interface. Nothing if the driver does not say them.
pub type Meter = Arc<dyn Fn(&str) -> Vec<Signal> + Send + Sync>;

/// The networks, shared by every client.
#[derive(Clone)]
pub struct Wifi {
    connection: Connection,
    operator: Operator,
    meter: Meter,
}

/// A `WiFi` interface.
struct Device {
    path: String,
    properties: Properties,
    wireless: Properties,
}

/// Milliseconds since the computer started, the clock of `NetworkManager`.
fn now_ms() -> i64 {
    let now = clock_gettime(ClockId::Boottime);
    now.tv_sec * 1000 + now.tv_nsec / 1_000_000
}

fn action(state: RadioState) -> &'static str {
    match state {
        RadioState::On => "",
        RadioState::Off => {
            "Turn it on in the settings of the system, or with `nmcli radio wifi on`."
        }
        RadioState::Blocked => {
            "Turn airplane mode off, use the switch of the computer, or run `rfkill unblock wifi`."
        }
        RadioState::Missing => {
            "Check that this computer has WiFi, and that NetworkManager manages it."
        }
        RadioState::NoService => {
            "Only NetworkManager is supported. Start it with `sudo systemctl start NetworkManager`."
        }
    }
}

fn unusable(state: RadioState) -> ApiError {
    let what = match state {
        RadioState::On => "WiFi could not be used",
        RadioState::Off => "The WiFi radio is off",
        RadioState::Blocked => "The WiFi radio is blocked",
        RadioState::Missing => "There is no such WiFi interface",
        RadioState::NoService => "NetworkManager is not running",
    };
    ApiError::new(ErrorCode::Unsupported, what, action(state))
}

fn bus_of(interface: &str) -> String {
    format!("wifi-{interface}/wifi")
}

/// Channel and band of a frequency in MHz, as IEEE 802.11 numbers them.
fn channel(mhz: u32) -> (u16, &'static str) {
    let (number, band) = match mhz {
        2412..=2472 => ((mhz - 2407) / 5, "2.4 GHz"),
        2484 => (14, "2.4 GHz"),
        5150..=5895 => ((mhz - 5000) / 5, "5 GHz"),
        5935 => (2, "6 GHz"),
        5955..=7115 => ((mhz - 5950) / 5, "6 GHz"),
        _ => (0, ""),
    };
    (u16::try_from(number).unwrap_or_default(), band)
}

/// What a network asks for, from the flags of `NetworkManager`.
fn security(flags: u32, wpa: u32, rsn: u32) -> String {
    const PRIVACY: u32 = 0x1;
    const PSK: u32 = 0x100;
    const ENTERPRISE: u32 = 0x200;
    const SAE: u32 = 0x400;
    const OWE: u32 = 0x800;
    const OWE_TRANSITION: u32 = 0x1000;
    const SUITE_B: u32 = 0x2000;
    let mut names = Vec::new();
    let mut add = |present: bool, name| {
        if present {
            names.push(name);
        }
    };
    add(wpa & PSK != 0, "WPA");
    add(wpa & ENTERPRISE != 0, "WPA Enterprise");
    add(rsn & PSK != 0, "WPA2");
    add(rsn & ENTERPRISE != 0, "WPA2 Enterprise");
    add(rsn & SAE != 0, "WPA3");
    add(rsn & SUITE_B != 0, "WPA3 Enterprise");
    add(rsn & OWE != 0, "OWE");
    if !names.is_empty() {
        return names.join(", ");
    }
    if (wpa | rsn) & !OWE_TRANSITION != 0 {
        "unknown".into()
    } else if flags & PRIVACY != 0 {
        "WEP".into()
    } else {
        "open".into()
    }
}

fn address(text: &str) -> Option<[u8; 6]> {
    let mut bytes = [0; 6];
    let mut parts = text.split(':');
    for byte in &mut bytes {
        *byte = u8::from_str_radix(parts.next()?, 16).ok()?;
    }
    parts.next().is_none().then_some(bytes)
}

fn network(properties: &Properties, connected: bool, signals: &[Signal]) -> WifiNetwork {
    let ssid = bytes(properties, "Ssid");
    let bssid = text(properties, "HwAddress").unwrap_or_default();
    let frequency = get(properties, "Frequency").unwrap_or_default();
    let (channel, band) = channel(frequency);
    let flags = |name| get(properties, name).unwrap_or_default();
    let seen = get::<i32>(properties, "LastSeen").filter(|seen| *seen >= 0);
    let age = seen.map(|seen| now_ms() / 1000 - i64::from(seen));
    let signal = address(&bssid).and_then(|bssid| {
        let mut signals = signals.iter();
        signals.find(|signal| signal.bssid == bssid)
    });
    WifiNetwork {
        name: clean(&String::from_utf8_lossy(&ssid)),
        ssid: ssid.iter().map(|byte| format!("{byte:02x}")).collect(),
        bssid,
        frequency_mhz: frequency,
        channel,
        band: band.into(),
        security: security(flags("Flags"), flags("WpaFlags"), flags("RsnFlags")),
        strength_percent: get(properties, "Strength").unwrap_or_default(),
        age_s: age.map_or(0, |age| u32::try_from(age.max(0)).unwrap_or(u32::MAX)),
        age_known: age.is_some(),
        signal_dbm: signal.map_or(0, |signal| signal.dbm),
        signal_age_ms: signal.map_or(0, |signal| signal.age_ms),
        signal_known: signal.is_some(),
        connected,
    }
}

impl Recorded for WifiScan {
    fn details(&self) -> Json {
        json!({ "networks": self.networks, "fresh": self.fresh, "note": self.note })
    }
}

impl Recorded for WifiNetwork {
    fn details(&self) -> Json {
        json!({ "network": self })
    }
}

impl Wifi {
    #[must_use]
    pub fn new(connection: Connection, operator: Operator, meter: Meter) -> Self {
        Self {
            connection,
            operator,
            meter,
        }
    }

    async fn call<T: serde::de::DeserializeOwned + zbus::Type>(
        &self,
        place: (&str, &str, &str),
        body: &(impl serde::Serialize + zbus::DynamicType + Sync),
    ) -> Result<T, zbus::Error> {
        let (path, interface, method) = place;
        let call = self
            .connection
            .call_method(Some(SERVICE), path, Some(interface), method, body);
        let reply = timeout(ANSWER, call).await;
        let late = |_| zbus::Error::Failure("it did not answer in time".into());
        reply.map_err(late)??.body().deserialize()
    }

    async fn all(&self, path: &str, interface: &str) -> Result<Properties, zbus::Error> {
        let place = (path, PROPERTIES, "GetAll");
        self.call(place, &(interface,)).await
    }

    /// The radio's state and every interface, without starting `NetworkManager`.
    async fn devices(&self) -> Result<(RadioState, Vec<Device>), ApiError> {
        let read = async {
            let dbus = DBusProxy::new(&self.connection).await?;
            if !dbus.name_has_owner(BusName::try_from(SERVICE)?).await? {
                return Ok((RadioState::NoService, Vec::new()));
            }
            let manager = self.all(ROOT, SERVICE).await?;
            let place = (ROOT, SERVICE, "GetDevices");
            let paths: Vec<OwnedObjectPath> = self.call(place, &()).await?;
            let mut devices = Vec::new();
            for path in paths {
                // One can disappear meanwhile.
                let Ok(properties) = self.all(path.as_str(), DEVICE).await else {
                    continue;
                };
                if get::<u32>(&properties, "DeviceType") != Some(TYPE_WIFI) {
                    continue;
                }
                let wireless = self.all(path.as_str(), WIRELESS).await?;
                devices.push(Device {
                    path: path.as_str().into(),
                    properties,
                    wireless,
                });
            }
            let state = if devices.is_empty() {
                RadioState::Missing
            } else if !is(&manager, "WirelessHardwareEnabled") {
                RadioState::Blocked
            } else if is(&manager, "WirelessEnabled") {
                RadioState::On
            } else {
                RadioState::Off
            };
            zbus::Result::Ok((state, devices))
        };
        read.await.map_err(|error| explain(&error))
    }

    async fn signals(&self, interface: &str) -> Vec<Signal> {
        let (meter, interface) = (Arc::clone(&self.meter), interface.to_owned());
        let read = tokio::task::spawn_blocking(move || meter(&interface));
        read.await.unwrap_or_default()
    }

    async fn status_of(&self, state: RadioState, device: &Device) -> WifiStatus {
        let interface = device.name();
        let mut status = WifiStatus {
            bus: bus_of(&interface),
            state,
            action: action(state).into(),
            bitrate_kbps: get(&device.wireless, "Bitrate").unwrap_or_default(),
            ..WifiStatus::default()
        };
        let current = device.current();
        if let Some(current) = current.filter(|_| state == RadioState::On)
            && let Ok(properties) = self.all(&current, ACCESS_POINT).await
        {
            let signals = self.signals(&interface).await;
            status.connected = get(&device.properties, "State") == Some(STATE_ACTIVATED);
            status.network = network(&properties, status.connected, &signals);
        }
        status.interface = interface;
        status
    }

    /// Every `WiFi` interface, or one without a name that says why there is none.
    ///
    /// # Errors
    ///
    /// Fails if `NetworkManager` is running and does not answer.
    pub async fn status(&self) -> Result<Vec<WifiStatus>, ApiError> {
        let (state, devices) = self.devices().await?;
        if devices.is_empty() {
            return Ok(vec![WifiStatus {
                state,
                action: action(state).into(),
                ..WifiStatus::default()
            }]);
        }
        let mut all = Vec::new();
        for device in &devices {
            all.push(self.status_of(state, device).await);
        }
        Ok(all)
    }

    /// An interface that can be used, or the first one without a name.
    async fn ready(&self, interface: &str) -> Result<Device, ApiError> {
        let (state, devices) = self.devices().await?;
        if state != RadioState::On {
            return Err(unusable(state));
        }
        let mut devices = devices.into_iter();
        let found = devices.find(|device| interface.is_empty() || device.name() == interface);
        found.ok_or_else(|| unusable(RadioState::Missing))
    }

    /// Asks for a scan and waits for its end. Returns what the user must know if there
    /// is no new one.
    async fn refresh(&self, device: &Device) -> Option<String> {
        let last = get::<i64>(&device.wireless, "LastScan").unwrap_or(-1);
        let place = (device.path.as_str(), WIRELESS, "RequestScan");
        let options = HashMap::<&str, Variant<'_>>::new();
        if let Err(error) = self.call::<()>(place, &(options,)).await {
            return Some(refusal(&error));
        }
        let end = Instant::now() + SCAN;
        while Instant::now() < end {
            tokio::time::sleep(TICK).await;
            let wireless = self.all(&device.path, WIRELESS).await;
            let scanned = wireless.ok().and_then(|now| get::<i64>(&now, "LastScan"));
            if scanned.is_some_and(|scanned| scanned != last) {
                return None;
            }
        }
        Some("the scan did not end in time".into())
    }

    async fn networks(&self, device: &Device) -> Result<Vec<WifiNetwork>, ApiError> {
        let place = (device.path.as_str(), WIRELESS, "GetAllAccessPoints");
        let paths: Vec<OwnedObjectPath> = self
            .call(place, &())
            .await
            .map_err(|error| explain(&error))?;
        let signals = self.signals(&device.name()).await;
        // The scan can take longer than a change of network.
        let now = self.all(&device.path, WIRELESS).await;
        let current = now.ok().as_ref().and_then(current);
        let mut networks = Vec::new();
        for path in paths {
            // One that is not heard any more can disappear meanwhile.
            if let Ok(properties) = self.all(path.as_str(), ACCESS_POINT).await {
                let connected = current.as_deref() == Some(path.as_str());
                networks.push(network(&properties, connected, &signals));
            }
        }
        networks.sort_by(|a, b| {
            let strongest = b.strength_percent.cmp(&a.strength_percent);
            strongest.then_with(|| a.bssid.cmp(&b.bssid))
        });
        Ok(networks)
    }

    async fn know(&self, interface: &str) -> Result<(), ApiError> {
        let id = format!("wifi-{interface}");
        let mut equipment = Equipment::default();
        let used = UsedBridge {
            id: id.clone(),
            model: Some("WiFi interface of the computer".into()),
            ..UsedBridge::default()
        };
        equipment.bridges.insert(id, used);
        self.operator
            .recorder(|recorder| {
                recorder.add_equipment(equipment);
                Ok(())
            })
            .await
            .map_err(|error| ApiError::new(ErrorCode::NotRecorded, error.to_string(), ""))
    }

    /// Looks for networks with an interface, or with the first one.
    ///
    /// # Errors
    ///
    /// Fails if the radio cannot be used or this cannot be recorded. If only the scan is
    /// refused, the result has what was known and says so.
    pub async fn scan(&self, label: &str, interface: &str) -> Result<WifiScan, ApiError> {
        let device = self.ready(interface).await?;
        let interface = device.name();
        self.know(&interface).await?;
        let scan = async {
            let note = self.refresh(&device).await;
            Ok(WifiScan {
                interface: interface.clone(),
                networks: self.networks(&device).await?,
                fresh: note.is_none(),
                note: note.unwrap_or_default(),
            })
        };
        let request = request(&interface, label, "wifi.scan", Json::Null);
        self.operator.ask(request, scan).await
    }

    /// Reads the signal of an access point once, or of the connected one.
    ///
    /// # Errors
    ///
    /// Fails if it is not heard or this cannot be recorded.
    pub async fn signal(
        &self,
        label: &str,
        interface: &str,
        bssid: &str,
    ) -> Result<WifiNetwork, ApiError> {
        let device = self.ready(interface).await?;
        let interface = device.name();
        self.know(&interface).await?;
        let read = async {
            let found = self.find(&device, bssid).await?;
            // The connected one is measured all the time. A scan would interrupt it.
            let old = found.as_ref().is_none_or(|network| !network.connected)
                && !bssid.is_empty()
                && now_ms() - get::<i64>(&device.wireless, "LastScan").unwrap_or(-FRESH_MS)
                    > FRESH_MS;
            let found = if old && self.refresh(&device).await.is_none() {
                self.find(&device, bssid).await?
            } else {
                found
            };
            found.ok_or_else(|| {
                let (what, action) = if bssid.is_empty() {
                    (
                        "This interface is not connected".into(),
                        "Say which access point to follow.",
                    )
                } else {
                    (
                        format!("The access point {bssid} is not heard"),
                        "It may be out of reach here, or off.",
                    )
                };
                ApiError::new(ErrorCode::NoResponse, what, action).on_bus(bus_of(&interface))
            })
        };
        let parameters = json!({ "bssid": bssid });
        let request = request(&interface, label, "wifi.signal", parameters);
        self.operator.ask(request, read).await
    }

    async fn find(&self, device: &Device, bssid: &str) -> Result<Option<WifiNetwork>, ApiError> {
        let networks = self.networks(device).await?;
        Ok(networks.into_iter().find(|network| {
            if bssid.is_empty() {
                network.connected
            } else {
                network.bssid.eq_ignore_ascii_case(bssid)
            }
        }))
    }
}

fn request(interface: &str, label: &str, operation: &str, parameters: Json) -> Request {
    Request {
        client: label.into(),
        bus: bus_of(interface),
        bridge: format!("wifi-{interface}"),
        operation: operation.into(),
        parameters,
        ..Request::default()
    }
}

/// The path of the access point in use.
fn current(wireless: &Properties) -> Option<String> {
    let value = wireless.get("ActiveAccessPoint")?;
    let path = value.downcast_ref::<zbus::ObjectPath<'_>>().ok()?;
    (path.as_str() != "/").then(|| path.as_str().into())
}

impl Device {
    fn name(&self) -> String {
        text(&self.properties, "Interface").unwrap_or_default()
    }

    fn current(&self) -> Option<String> {
        current(&self.wireless)
    }
}

fn said(error: &zbus::Error) -> (String, String) {
    match error {
        zbus::Error::MethodError(name, detail, _) => {
            let detail = detail.clone().unwrap_or_else(|| name.to_string());
            (name.to_string(), detail)
        }
        other => (String::new(), other.to_string()),
    }
}

/// Why there is no new scan. It is not a failure: the last results are still useful.
fn refusal(error: &zbus::Error) -> String {
    let (name, detail) = said(error);
    let why = match name.rsplit('.').next().unwrap_or_default() {
        "NotAllowed" => "NetworkManager does not scan twice in a row",
        "PermissionDenied" | "AccessDenied" => {
            "the system does not let Interpres scan. Its package installs a polkit rule for it"
        }
        _ => "the scan did not start",
    };
    format!("{why} ({detail})")
}

fn explain(error: &zbus::Error) -> ApiError {
    let (_, detail) = said(error);
    ApiError::new(
        ErrorCode::BusFailure,
        format!("NetworkManager could not be asked: {detail}"),
        "Check it with `systemctl status NetworkManager`.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frequencies_have_their_channel() {
        for (mhz, expected) in [
            (2412, (1, "2.4 GHz")),
            (2472, (13, "2.4 GHz")),
            (2484, (14, "2.4 GHz")),
            (5180, (36, "5 GHz")),
            (5825, (165, "5 GHz")),
            (5955, (1, "6 GHz")),
            (7115, (233, "6 GHz")),
            (0, (0, "")),
            (60480, (0, "")),
        ] {
            assert_eq!(channel(mhz), expected, "{mhz}");
        }
    }

    #[test]
    fn security_is_what_the_network_announces() {
        assert_eq!(security(0, 0, 0), "open");
        assert_eq!(security(1, 0, 0), "WEP");
        assert_eq!(security(1, 0x144, 0x188), "WPA, WPA2");
        assert_eq!(security(1, 0, 0x588), "WPA2, WPA3");
        assert_eq!(security(1, 0, 0x288), "WPA2 Enterprise");
        assert_eq!(security(0, 0, 0x1000), "open");
        assert_eq!(security(1, 0, 0x88), "unknown");
    }
}
