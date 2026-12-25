// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! A stand-in for BlueZ with the objects and signals of the real one, as its
//! documentation describes them.

use std::{
    collections::{BTreeMap, HashMap},
    os::fd::OwnedFd,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use rustix::net::{AddressFamily, SendFlags, SocketFlags, SocketType, send, socketpair};
use zbus::{Connection, DBusError, ObjectPath, OwnedObjectPath, OwnedVariant, Variant, interface};

use crate::Bus;

const ADAPTER: &str = "/org/bluez/hci0";
type Properties = HashMap<String, OwnedVariant>;
type Interfaces = HashMap<String, Properties>;

/// A UUID with a standard number.
fn standard(number: &str) -> String {
    format!("0000{number}-0000-1000-8000-00805f9b34fb")
}

/// Service, characteristic, UUID and what it permits, as BlueZ writes them.
const CHARACTERISTICS: [(&str, &str, &str, &[&str]); 4] = [
    ("service000a", "char000b", "2a19", &["read", "notify"]),
    ("service0010", "char0011", "2a6e", &["notify"]),
    ("service0010", "char0014", "2a6f", &["read", "write"]),
    ("service0010", "char0016", "2a00", &["read", "indicate"]),
];

#[derive(Debug, DBusError)]
#[zbus(prefix = "org.bluez.Error")]
pub enum Refusal {
    #[zbus(error)]
    ZBus(zbus::Error),
    Failed(String),
    NotAuthorized(String),
    NotConnected(String),
    NotPermitted(String),
}

#[derive(Clone, Default)]
struct Device {
    name: Option<String>,
    rssi: Option<i16>,
    connected: bool,
}

#[derive(Default)]
struct State {
    /// Text of `PowerState`, or nothing without a radio.
    power: Option<String>,
    discovering: bool,
    devices: BTreeMap<String, Device>,
    calls: Vec<String>,
    /// The other side of each subscription, by its characteristic.
    subscribed: HashMap<String, OwnedFd>,
    value: Vec<u8>,
    /// Announced when a scan starts: address, name and signal.
    nearby: Vec<(String, Option<String>, i16)>,
    /// Sent when somebody subscribes.
    greeting: Option<Vec<u8>>,
    unreachable: bool,
    needs_pairing: bool,
}

/// The service. It lives as long as the test.
#[derive(Clone)]
pub struct Bluez {
    connection: Connection,
    state: Arc<Mutex<State>>,
}

struct Manager(Arc<Mutex<State>>);
struct Adapter(Bluez);
struct Remote(Bluez, String);
struct Characteristic(Bluez, &'static str);

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

fn owned<'a>(value: impl Into<Variant<'a>>) -> OwnedVariant {
    OwnedVariant::try_from(value.into()).expect("it has no descriptors")
}

fn device_path(address: &str) -> String {
    format!("{ADAPTER}/dev_{}", address.replace(':', "_"))
}

fn path(text: &str) -> OwnedObjectPath {
    ObjectPath::try_from(text).expect("it is valid").into()
}

fn device_properties(address: &str, device: &Device) -> Properties {
    let mut properties = Properties::from([
        ("Address".into(), owned(address)),
        ("AddressType".into(), owned("random")),
        ("Alias".into(), owned(address.replace(':', "-"))),
        ("Connected".into(), owned(device.connected)),
        ("ServicesResolved".into(), owned(device.connected)),
        ("UUIDs".into(), owned(vec![standard("180f")])),
    ]);
    if let Some(name) = &device.name {
        properties.insert("Name".into(), owned(name.as_str()));
    }
    if let Some(rssi) = device.rssi {
        properties.insert("RSSI".into(), owned(rssi));
    }
    properties
}

#[interface(name = "org.freedesktop.DBus.ObjectManager")]
impl Manager {
    fn get_managed_objects(&self) -> HashMap<OwnedObjectPath, Interfaces> {
        let state = lock(&self.0);
        let mut objects = HashMap::new();
        let Some(power) = &state.power else {
            return objects;
        };
        let adapter = Properties::from([
            ("Powered".into(), owned(power == "on")),
            ("PowerState".into(), owned(power.as_str())),
            ("Discovering".into(), owned(state.discovering)),
        ]);
        let one = |name: &str, properties| Interfaces::from([(name.into(), properties)]);
        objects.insert(path(ADAPTER), one("org.bluez.Adapter1", adapter));
        for (address, device) in &state.devices {
            let properties = device_properties(address, device);
            let root = device_path(address);
            objects.insert(path(&root), one("org.bluez.Device1", properties));
            if !device.connected {
                continue;
            }
            for (service, characteristic, uuid, flags) in CHARACTERISTICS {
                let parent = format!("{root}/{service}");
                let number = if service == "service000a" {
                    "180f"
                } else {
                    "181a"
                };
                let properties = Properties::from([
                    ("UUID".into(), owned(standard(number))),
                    ("Primary".into(), owned(true)),
                ]);
                objects.insert(path(&parent), one("org.bluez.GattService1", properties));
                let properties = Properties::from([
                    ("UUID".into(), owned(standard(uuid))),
                    ("Flags".into(), owned(flags.to_vec())),
                ]);
                objects.insert(
                    path(&format!("{parent}/{characteristic}")),
                    one("org.bluez.GattCharacteristic1", properties),
                );
            }
        }
        objects
    }
}

#[interface(name = "org.bluez.Adapter1")]
impl Adapter {
    fn set_discovery_filter(&self, filter: HashMap<String, OwnedVariant>) {
        let transport = filter.get("Transport").map(|value| format!("{value:?}"));
        assert!(transport.is_some_and(|value| value.contains("le")));
        lock(&self.0.state).calls.push("SetDiscoveryFilter".into());
    }

    fn start_discovery(&self) {
        let mut state = lock(&self.0.state);
        state.discovering = true;
        state.calls.push("StartDiscovery".into());
        let (bluez, nearby) = (self.0.clone(), state.nearby.clone());
        tokio::spawn(async move {
            for (address, name, rssi) in nearby {
                bluez.announce(&address, name.as_deref(), rssi).await;
            }
        });
    }

    fn stop_discovery(&self) -> Result<(), Refusal> {
        let mut state = lock(&self.0.state);
        state.calls.push("StopDiscovery".into());
        if !state.discovering {
            return Err(Refusal::Failed("No discovery started".into()));
        }
        state.discovering = false;
        for device in state.devices.values_mut() {
            device.rssi = None;
        }
        Ok(())
    }

    #[zbus(property)]
    fn powered(&self) -> bool {
        lock(&self.0.state).power.as_deref() == Some("on")
    }

    #[zbus(property)]
    fn set_powered(&self, on: bool) {
        lock(&self.0.state).calls.push(format!("Powered={on}"));
    }
}

#[interface(name = "org.bluez.Device1")]
impl Remote {
    async fn connect(&self) -> Result<(), Refusal> {
        let unreachable = {
            let mut state = lock(&self.0.state);
            state.calls.push("Connect".into());
            state.unreachable
        };
        if unreachable {
            let message = "le-connection-abort-by-local";
            return Err(Refusal::Failed(message.into()));
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
        if let Some(device) = lock(&self.0.state).devices.get_mut(&self.1) {
            device.connected = true;
        }
        Ok(())
    }

    fn disconnect(&self) {
        lock(&self.0.state).calls.push("Disconnect".into());
        self.0.leave(&self.1);
    }
}

#[interface(name = "org.bluez.GattCharacteristic1")]
impl Characteristic {
    fn read_value(&self, _options: HashMap<String, OwnedVariant>) -> Result<Vec<u8>, Refusal> {
        let mut state = lock(&self.0.state);
        state.calls.push(format!("ReadValue {}", self.1));
        if state.needs_pairing {
            return Err(Refusal::NotAuthorized("Read not authorized".into()));
        }
        Ok(state.value.clone())
    }

    fn write_value(&self, _value: Vec<u8>, _options: HashMap<String, OwnedVariant>) {
        let call = format!("WriteValue {}", self.1);
        lock(&self.0.state).calls.push(call);
    }

    fn acquire_notify(
        &self,
        _options: HashMap<String, OwnedVariant>,
    ) -> Result<(zbus::OwnedFd, u16), Refusal> {
        let mut state = lock(&self.0.state);
        state.calls.push(format!("AcquireNotify {}", self.1));
        if state.subscribed.contains_key(self.1) {
            return Err(Refusal::NotPermitted("Notify acquired".into()));
        }
        let (ours, theirs) = socketpair(
            AddressFamily::UNIX,
            SocketType::SEQPACKET,
            SocketFlags::CLOEXEC | SocketFlags::NONBLOCK,
            None,
        )
        .map_err(|error| Refusal::Failed(error.to_string()))?;
        if let Some(greeting) = &state.greeting {
            send(&ours, greeting, SendFlags::empty())
                .map_err(|error| Refusal::Failed(error.to_string()))?;
        }
        state.subscribed.insert(self.1.into(), ours);
        Ok((theirs.into(), 517))
    }
}

#[allow(clippy::missing_panics_doc, reason = "tests fail by panicking")]
impl Bluez {
    /// Starts it with a radio that is on.
    pub async fn start(bus: &Bus) -> Self {
        let state = Arc::new(Mutex::new(State {
            power: Some("on".into()),
            value: vec![87],
            ..State::default()
        }));
        let connection = zbus::connection::Builder::address(bus.address())
            .serve_at("/", Manager(Arc::clone(&state)))
            .build()
            .await
            .expect("it connects");
        let bluez = Self { connection, state };
        let server = bluez.connection.object_server();
        let adapter = Adapter(bluez.clone());
        server.at(ADAPTER, adapter).await.expect("it is new");
        let named = bluez.connection.request_name("org.bluez").await;
        named.expect("the bus lets BlueZ have its name");
        bluez
    }

    /// Leaves the bus, as if the service had stopped.
    pub async fn stop(&self) {
        let released = self.connection.release_name("org.bluez").await;
        released.expect("it had the name");
    }

    /// Changes the radio: `on`, `off`, `off-blocked`, or nothing without one.
    pub fn power(&self, power: Option<&str>) {
        lock(&self.state).power = power.map(Into::into);
    }

    /// A device announces itself, whether somebody scans or not.
    pub async fn announce(&self, address: &str, name: Option<&str>, rssi: i16) {
        let new = {
            let mut state = lock(&self.state);
            let new = !state.devices.contains_key(address);
            let device = state.devices.entry(address.into()).or_default();
            device.name = name.map(Into::into);
            device.rssi = Some(rssi);
            new
        };
        let root = device_path(address);
        if new {
            let server = self.connection.object_server();
            let remote = Remote(self.clone(), address.into());
            server.at(root.as_str(), remote).await.expect("it is new");
            for (service, characteristic, _, _) in CHARACTERISTICS {
                let place = format!("{root}/{service}/{characteristic}");
                let object = Characteristic(self.clone(), characteristic);
                server.at(place, object).await.expect("it is new");
            }
            let device = lock(&self.state).devices[address].clone();
            let properties = device_properties(address, &device);
            let interfaces = Interfaces::from([("org.bluez.Device1".into(), properties)]);
            let body = (path(&root), interfaces);
            let manager = "org.freedesktop.DBus.ObjectManager";
            let signal = "InterfacesAdded";
            let sent = self
                .connection
                .emit_signal(None::<&str>, "/", manager, signal, &body);
            sent.await.expect("it is sent");
        } else {
            let changed = Properties::from([("RSSI".into(), owned(rssi))]);
            self.changed(&root, changed).await;
        }
    }

    async fn changed(&self, root: &str, changed: Properties) {
        let body = ("org.bluez.Device1", changed, Vec::<String>::new());
        let properties = "org.freedesktop.DBus.Properties";
        let signal = "PropertiesChanged";
        let sent = self
            .connection
            .emit_signal(None::<&str>, root, properties, signal, &body);
        sent.await.expect("it is sent");
    }

    /// A device that BlueZ remembers from another day, or that another program uses.
    pub async fn remember(&self, address: &str, connected: bool) {
        self.announce(address, Some("Remembered"), -50).await;
        if let Some(device) = lock(&self.state).devices.get_mut(address) {
            device.rssi = None;
            device.connected = connected;
        }
    }

    /// The device goes away.
    pub fn leave(&self, address: &str) {
        let mut state = lock(&self.state);
        state.subscribed.clear();
        if let Some(device) = state.devices.get_mut(address) {
            device.connected = false;
        }
    }

    /// Whether a characteristic, such as `char000b`, has a subscription.
    #[must_use]
    pub fn is_subscribed(&self, characteristic: &str) -> bool {
        let state = lock(&self.state);
        state.subscribed.get(characteristic).is_some_and(|socket| {
            // Closed sockets are only noticed when they are used.
            !matches!(
                rustix::net::recv(socket, &mut [0_u8; 1][..], rustix::net::RecvFlags::DONTWAIT),
                Ok((0, _))
            )
        })
    }

    /// Sends a notification.
    pub fn notify(&self, characteristic: &str, value: &[u8]) {
        let state = lock(&self.state);
        let socket = state
            .subscribed
            .get(characteristic)
            .expect("a subscription");
        send(socket, value, SendFlags::empty()).expect("somebody listens");
    }

    /// A device that announces itself every time that a scan starts.
    pub fn nearby(&self, address: &str, name: Option<&str>, rssi: i16) {
        let device = (address.into(), name.map(Into::into), rssi);
        lock(&self.state).nearby.push(device);
    }

    /// What every subscription receives at once.
    pub fn greet(&self, value: &[u8]) {
        lock(&self.state).greeting = Some(value.into());
    }

    /// Makes every connection fail.
    pub fn unreachable(&self, unreachable: bool) {
        lock(&self.state).unreachable = unreachable;
    }

    /// Makes every read ask for a pairing.
    pub fn needs_pairing(&self, needed: bool) {
        lock(&self.state).needs_pairing = needed;
    }

    /// Everything that was asked for, in order.
    #[must_use]
    pub fn calls(&self) -> Vec<String> {
        lock(&self.state).calls.clone()
    }
}
