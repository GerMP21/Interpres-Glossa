// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Bluetooth Low Energy through BlueZ, the service of the system. It only looks and
//! reads: nothing here can write a characteristic, pair or turn the radio on.

use std::{
    collections::{BTreeMap, HashMap},
    io,
    os::fd::OwnedFd,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, SystemTime},
};

use futures_util::StreamExt as _;
use interpres_client::{
    ApiError, BleCharacteristic, BleDevice, BleRadio, BleScan, BleService, ErrorCode, RadioState,
};
use interpres_common::session::{Equipment, Outcome, Request, Status, UsedBridge, timestamp};
use interpres_decoders::ble as names;
use jiff::ZonedDateTime;
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    net::{RecvFlags, recv},
};
use serde_json::{Value as Json, json};
use tokio::{sync::Mutex as Turn, task::AbortHandle, time::timeout};
use zbus::{
    Connection, MatchRule, MessageStream, ObjectPath, OwnedFd as BusFd, Variant,
    fdo::{DBusProxy, ManagedObjects, ObjectManagerProxy},
    message::Type,
    names::BusName,
};

use crate::{
    authorization::SubscriptionPermit,
    live::{Batch, Feed, Item, Store},
    operations::{Operator, Recorded},
    properties::{Properties, get, is, text, texts},
};

const SERVICE: &str = "org.bluez";
const ADAPTER: &str = "org.bluez.Adapter1";
const DEVICE: &str = "org.bluez.Device1";
const GATT_SERVICE: &str = "org.bluez.GattService1";
const GATT_CHARACTERISTIC: &str = "org.bluez.GattCharacteristic1";

/// Any answer that does not wait for another device.
const ANSWER: Duration = Duration::from_secs(5);
const CONNECT: Duration = Duration::from_secs(30);
/// Listing the services of a slow device.
const RESOLVE: Duration = Duration::from_secs(20);
const READ: Duration = Duration::from_secs(15);
/// How often a subscription looks at whether it must stop.
const TICK: Duration = Duration::from_millis(100);
/// More than the 512 bytes that a characteristic can have.
const LARGEST: usize = 4096;
/// Devices of one scan. Random addresses change, so a long one would never end.
const MAX_DEVICES: usize = 2000;

/// Properties of one object, by its interface.
fn of<'a>(objects: &'a ManagedObjects, path: &str, interface: &str) -> Option<&'a Properties> {
    let path = ObjectPath::try_from(path).ok()?;
    let interfaces = objects.get(&path)?;
    let mut interfaces = interfaces.iter();
    interfaces
        .find(|(name, _)| name.as_str() == interface)
        .map(|(_, properties)| properties)
}

/// Every object with an interface, in the order of their paths.
fn with<'a>(objects: &'a ManagedObjects, interface: &str) -> BTreeMap<&'a str, &'a Properties> {
    let paths = objects.keys().map(|path| path.as_str());
    paths
        .filter_map(|path| Some((path, of(objects, path, interface)?)))
        .collect()
}

/// Identifier of a radio in the sessions.
fn bus_of(adapter: &str) -> String {
    let name = adapter.rsplit('/').next().unwrap_or_default();
    format!("bluetooth-{name}/ble")
}

fn action(state: RadioState) -> &'static str {
    match state {
        RadioState::On => "",
        RadioState::Off => {
            "Turn it on in the settings of the system, or with `bluetoothctl power on`."
        }
        RadioState::Blocked => {
            "Turn airplane mode off, use the switch of the computer, or run `rfkill unblock \
             bluetooth`. Then turn the radio on."
        }
        RadioState::Missing => {
            "Check that this computer has Bluetooth, and that it is enabled in its firmware."
        }
        RadioState::NoService => "Start it with `sudo systemctl start bluetooth`.",
    }
}

fn radio_of(state: RadioState, bus: String) -> BleRadio {
    BleRadio {
        bus,
        state,
        action: action(state).into(),
        scanning: false,
    }
}

/// The first radio, and its path.
fn radio(objects: &ManagedObjects) -> (BleRadio, String) {
    let adapters = with(objects, ADAPTER);
    let Some((path, properties)) = adapters.into_iter().next() else {
        return (radio_of(RadioState::Missing, String::new()), String::new());
    };
    // Older versions of BlueZ only have `Powered`.
    let state = match text(properties, "PowerState").as_deref() {
        Some("off-blocked") => RadioState::Blocked,
        _ if is(properties, "Powered") => RadioState::On,
        _ => RadioState::Off,
    };
    (radio_of(state, bus_of(path)), path.into())
}

fn device(properties: &Properties, last_seen: Option<&String>) -> BleDevice {
    let rssi: Option<i16> = get(properties, "RSSI");
    BleDevice {
        address: text(properties, "Address").unwrap_or_default(),
        address_type: text(properties, "AddressType").unwrap_or_default(),
        // Without a name, `Alias` is only the address again.
        name: text(properties, "Name").unwrap_or_default(),
        rssi_dbm: rssi.unwrap_or_default(),
        rssi_known: rssi.is_some(),
        services: texts(properties, "UUIDs"),
        last_seen: last_seen.cloned().unwrap_or_default(),
        connected: is(properties, "Connected"),
    }
}

/// The number at the end of `…/service000a/char000b`.
fn handle(path: &str, kind: &str) -> Option<u16> {
    let digits = path.rsplit('/').next()?.strip_prefix(kind)?;
    u16::from_str_radix(digits, 16).ok()
}

/// What a device offers, in the order of its handles.
fn services(objects: &ManagedObjects, device: &str) -> Vec<BleService> {
    let inside = |path: &str, parent: &str| {
        let rest = path.strip_prefix(parent);
        rest.is_some_and(|rest| rest.starts_with('/'))
    };
    let mut services = Vec::new();
    for (path, properties) in with(objects, GATT_SERVICE) {
        let Some(handle_of_service) = handle(path, "service").filter(|_| inside(path, device))
        else {
            continue;
        };
        let characteristics = with(objects, GATT_CHARACTERISTIC).into_iter();
        let characteristics = characteristics.filter(|(inner, _)| inside(inner, path));
        let mut characteristics: Vec<_> = characteristics
            .filter_map(|(inner, properties)| {
                let uuid = text(properties, "UUID").unwrap_or_default();
                Some(BleCharacteristic {
                    handle: handle(inner, "char")?,
                    name: names::characteristic(&uuid).unwrap_or_default().into(),
                    uuid,
                    operations: texts(properties, "Flags"),
                })
            })
            .collect();
        characteristics.sort_by_key(|characteristic| characteristic.handle);
        let uuid = text(properties, "UUID").unwrap_or_default();
        services.push(BleService {
            handle: handle_of_service,
            name: names::service(&uuid).unwrap_or_default().into(),
            uuid,
            characteristics,
        });
    }
    services.sort_by_key(|service| service.handle);
    services
}

/// Explains an error of BlueZ, whose exact text is always in the message.
fn explain(bus: &str, what: &str, error: &zbus::Error) -> ApiError {
    let (name, detail) = match error {
        zbus::Error::MethodError(name, detail, _) => {
            (name.as_str(), detail.clone().unwrap_or_default())
        }
        other => ("", other.to_string()),
    };
    let short = name.rsplit('.').next().unwrap_or_default();
    let (code, action) = match short {
        "NotConnected" => (
            ErrorCode::Disconnected,
            "The device left. Bring it closer and connect again.",
        ),
        "InProgress" => (ErrorCode::Busy, "Wait for the other operation to end."),
        "NotReady" => (
            ErrorCode::Unsupported,
            "The radio is off. Turn it on in the settings of the system.",
        ),
        "NotPermitted" | "NotSupported" => (
            ErrorCode::Unsupported,
            "The device does not permit it. See what it permits with `interpres-cli ble inspect`.",
        ),
        "NotAuthorized" | "AuthenticationFailed" | "AuthenticationRejected" => (
            ErrorCode::BusFailure,
            "The device asks to be paired. Interpres does not pair: do it in the settings of the \
             system, and try again.",
        ),
        "ServiceUnknown" | "NameHasNoOwner" => (
            ErrorCode::BusFailure,
            "Start it with `sudo systemctl start bluetooth`.",
        ),
        "UnknownObject" | "DoesNotExist" => (
            ErrorCode::Disconnected,
            "The device is not known any more. Scan and connect again.",
        ),
        _ => (
            ErrorCode::BusFailure,
            "Bring the device closer and check that nobody else is connected to it.",
        ),
    };
    let said = if detail.is_empty() { short } else { &detail };
    ApiError::new(code, format!("{what}: {said}"), action).on_bus(bus)
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Who uses the radio.
#[derive(Default)]
struct State {
    /// Scans in progress, by the D-Bus name of their client.
    scans: HashMap<String, Scan>,
    /// Hears the devices while there are scans.
    listener: Option<AbortHandle>,
    /// Devices that have a client, by their address.
    held: BTreeMap<String, Held>,
    /// When each device was heard for the last time since the daemon started, by its
    /// path. It is what allows a connection.
    heard: HashMap<String, String>,
}

struct Scan {
    request: Request,
    started: std::time::Instant,
    /// Paths in the order in which they were heard, and when.
    order: Vec<String>,
    seen: HashMap<String, String>,
}

#[derive(Clone)]
struct Held {
    client: String,
    label: String,
    path: String,
    /// Whether the connection exists because of Interpres.
    opened: bool,
    /// Characteristics with a subscription.
    subscriptions: Vec<u16>,
}

/// The radio, shared by every client.
#[derive(Clone)]
pub struct Radio {
    connection: Connection,
    operator: Operator,
    state: Arc<Mutex<State>>,
    /// Starting and ending scans needs several calls that must not mix.
    turn: Arc<Turn<()>>,
}

/// A characteristic that its client may use now.
struct Target {
    bus: String,
    path: String,
    characteristic: BleCharacteristic,
}

impl Target {
    fn request(&self, label: &str, operation: &str, address: &str) -> Request {
        Request {
            parameters: json!({
                "device": address,
                "handle": self.characteristic.handle,
                "uuid": self.characteristic.uuid,
            }),
            ..request(&self.bus, label, operation)
        }
    }
}

pub(crate) fn request(bus: &str, label: &str, operation: &str) -> Request {
    Request {
        client: label.into(),
        bus: bus.into(),
        bridge: bus.split('/').next().unwrap_or_default().into(),
        operation: operation.into(),
        ..Request::default()
    }
}

/// Name of a subscription among the captures of the daemon.
#[must_use]
pub fn subscription(bus: &str, address: &str, characteristic: u16) -> String {
    format!("{bus}/{}", sender(address, characteristic))
}

/// How a session names who sent a notification.
fn sender(address: &str, characteristic: u16) -> String {
    format!("{address}/{characteristic:04x}")
}

impl Recorded for Vec<BleService> {
    fn details(&self) -> Json {
        json!({ "services": self })
    }
}

/// A subscription that BlueZ accepted.
pub struct Subscribed(OwnedFd);

impl Recorded for Subscribed {}

impl Radio {
    #[must_use]
    pub fn new(connection: Connection, operator: Operator) -> Self {
        Self {
            connection,
            operator,
            state: Arc::default(),
            turn: Arc::default(),
        }
    }

    /// Everything that BlueZ knows, or nothing if it is not running. It never starts it.
    async fn objects(&self) -> Result<Option<ManagedObjects>, ApiError> {
        let failed = |error: &zbus::Error| explain("", "Bluetooth could not be asked", error);
        let read = async {
            let dbus = DBusProxy::new(&self.connection).await?;
            let name = BusName::try_from(SERVICE)?;
            if !dbus.name_has_owner(name).await? {
                return Ok(None);
            }
            let manager = ObjectManagerProxy::new(&self.connection, SERVICE, "/").await?;
            let objects = manager.get_managed_objects().await?;
            zbus::Result::Ok(Some(objects))
        };
        match timeout(ANSWER, read).await {
            Ok(objects) => objects.map_err(|error| failed(&error)),
            Err(_) => Err(late("", "Bluetooth did not answer")),
        }
    }

    /// The radio, whatever its state is.
    ///
    /// # Errors
    ///
    /// Fails if BlueZ is running and does not answer.
    pub async fn radio(&self) -> Result<BleRadio, ApiError> {
        let Some(objects) = self.objects().await? else {
            return Ok(radio_of(RadioState::NoService, String::new()));
        };
        let (mut radio, path) = radio(&objects);
        let discovering =
            of(&objects, &path, ADAPTER).is_some_and(|adapter| is(adapter, "Discovering"));
        radio.scanning = discovering && !lock(&self.state).scans.is_empty();
        Ok(radio)
    }

    /// The radio if it is on, its path and everything that BlueZ knows.
    async fn ready(&self) -> Result<(String, String, ManagedObjects), ApiError> {
        let objects = self.objects().await?;
        let (radio, path) = match &objects {
            Some(objects) => radio(objects),
            None => (
                radio_of(RadioState::NoService, String::new()),
                String::new(),
            ),
        };
        let what = match radio.state {
            RadioState::On => return Ok((radio.bus, path, objects.unwrap_or_default())),
            RadioState::Off => "The Bluetooth radio is off",
            RadioState::Blocked => "The Bluetooth radio is blocked",
            RadioState::Missing => "There is no Bluetooth radio",
            RadioState::NoService => "The Bluetooth service of the system is not running",
        };
        let error = ApiError::new(ErrorCode::Unsupported, what, radio.action);
        Err(if radio.bus.is_empty() {
            error
        } else {
            error.on_bus(radio.bus)
        })
    }

    async fn call<T: serde::de::DeserializeOwned + zbus::Type>(
        &self,
        limit: Duration,
        place: (&str, &str, &str),
        body: &(impl serde::Serialize + zbus::DynamicType + Sync),
    ) -> Result<T, Failure> {
        let (path, interface, method) = place;
        let call = self
            .connection
            .call_method(Some(SERVICE), path, Some(interface), method, body);
        let reply = timeout(limit, call).await.map_err(|_| Failure::Late)??;
        Ok(reply.body().deserialize::<T>()?)
    }

    /// Starts to look for devices for a client. Asking again changes nothing.
    ///
    /// # Errors
    ///
    /// Fails if the radio cannot be used or nothing can be recorded.
    pub async fn start_scan(&self, client: &str, label: &str) -> Result<(), ApiError> {
        let _turn = self.turn.lock().await;
        if lock(&self.state).scans.contains_key(client) {
            return Ok(());
        }
        let (bus, path, _) = self.ready().await?;
        self.operator.session(&bus).await?;
        self.operator
            .recorder(|recorder| {
                recorder.add_equipment(equipment());
                Ok(())
            })
            .await
            .map_err(|error| ApiError::new(ErrorCode::NotRecorded, error.to_string(), ""))?;
        let first = lock(&self.state).listener.is_none();
        if first {
            let failed = |failure: Failure| failure.explain(&bus, "The scan did not start");
            // Before the scan, so that nothing is missed.
            let listener = self.listen().await.map_err(|e| failed(e.into()))?;
            lock(&self.state).listener = Some(listener);
            let filter = HashMap::from([
                ("Transport", Variant::from("le")),
                // Without it, a device that repeats the same is only heard once.
                ("DuplicateData", Variant::from(true)),
            ]);
            let started = async {
                let place = (path.as_str(), ADAPTER, "SetDiscoveryFilter");
                self.call::<()>(ANSWER, place, &(filter,)).await?;
                let place = (path.as_str(), ADAPTER, "StartDiscovery");
                self.call::<()>(ANSWER, place, &()).await
            };
            if let Err(failure) = started.await {
                self.stop_listening();
                if matches!(failure, Failure::Late) {
                    let _ = self.stop_discovery(&path).await;
                }
                return Err(failed(failure));
            }
        }
        let scan = Scan {
            request: request(&bus, label, "ble.scan"),
            started: std::time::Instant::now(),
            order: Vec::new(),
            seen: HashMap::new(),
        };
        lock(&self.state).scans.insert(client.into(), scan);
        Ok(())
    }

    fn stop_listening(&self) {
        if let Some(listener) = lock(&self.state).listener.take() {
            listener.abort();
        }
    }

    async fn stop_discovery(&self, path: &str) -> Result<(), Failure> {
        // Only the one of this program: the scan of another one goes on.
        let place = (path, ADAPTER, "StopDiscovery");
        self.call::<()>(ANSWER, place, &()).await
    }

    /// Notes when each device is heard. BlueZ does not say it.
    async fn listen(&self) -> zbus::Result<AbortHandle> {
        let dbus = DBusProxy::new(&self.connection).await?;
        // The real name, since any program can send signals.
        let owner = dbus.get_name_owner(BusName::try_from(SERVICE)?).await?;
        let rule = MatchRule::builder()
            .msg_type(Type::Signal)
            .sender(owner.into_inner())
            .build()?;
        let mut signals = MessageStream::for_match_rule(rule, &self.connection, None).await?;
        let state = Arc::clone(&self.state);
        let task = tokio::spawn(async move {
            while let Some(Ok(signal)) = signals.next().await {
                if let Some(path) = heard(&signal) {
                    let now = timestamp(&ZonedDateTime::now());
                    note(&mut lock(&state), &path, &now);
                }
            }
        });
        Ok(task.abort_handle())
    }

    /// What the scan of a client has heard.
    ///
    /// # Errors
    ///
    /// Fails if the client is not scanning.
    pub async fn devices(&self, client: &str) -> Result<BleScan, ApiError> {
        let radio = self.radio().await?;
        let objects = self.objects().await?.unwrap_or_default();
        let state = lock(&self.state);
        let scan = state.scans.get(client).ok_or_else(not_scanning)?;
        Ok(BleScan {
            radio,
            devices: found(&objects, scan),
        })
    }

    /// Ends the scan of a client, and records what it heard.
    ///
    /// # Errors
    ///
    /// Fails if the client is not scanning or the result cannot be recorded.
    pub async fn stop_scan(&self, client: &str) -> Result<BleScan, ApiError> {
        let _turn = self.turn.lock().await;
        // Before it stops, because BlueZ forgets the signals then.
        let objects = self.objects().await;
        let (scan, last) = {
            let mut state = lock(&self.state);
            let scan = state.scans.remove(client).ok_or_else(not_scanning)?;
            (scan, state.scans.is_empty())
        };
        if last {
            self.stop_listening();
            let adapter = scan.request.bridge.trim_start_matches("bluetooth-");
            let path = format!("/org/bluez/{adapter}");
            // If it fails, the radio was turned off and nothing is being scanned.
            if let Err(failure) = self.stop_discovery(&path).await {
                let bus = &scan.request.bus;
                eprintln!(
                    "interpres: {}",
                    failure.explain(bus, "The scan did not stop")
                );
            }
        }
        let objects = objects?.unwrap_or_default();
        let devices = found(&objects, &scan);
        let duration = u64::try_from(scan.started.elapsed().as_micros()).ok();
        let bus = scan.request.bus.clone();
        let outcome = Outcome {
            duration_us: duration,
            ..done(json!({ "devices": devices }))
        };
        let request = scan.request;
        self.operator
            .recorder(move |recorder| recorder.operation(request, outcome))
            .await
            .map_err(|error| not_stored(&bus, &error))?;
        let (radio, _) = radio(&objects);
        Ok(BleScan { radio, devices })
    }

    /// Name of the bus, and whether a device is connected now.
    ///
    /// # Errors
    ///
    /// Fails if the radio is not on.
    pub async fn is_connected(&self, address: &str) -> Result<(String, bool), ApiError> {
        let (bus, _, objects) = self.ready().await?;
        let devices = with(&objects, DEVICE);
        let connected = devices.values().any(|properties| {
            is(properties, "Connected")
                && text(properties, "Address").is_some_and(|a| a.eq_ignore_ascii_case(address))
        });
        Ok((bus, connected))
    }

    /// Connects a client to a device, and lists what it offers.
    ///
    /// # Errors
    ///
    /// Fails if the device was not heard, belongs to another client or does not answer.
    pub async fn connect(
        &self,
        client: &str,
        label: &str,
        address: &str,
    ) -> Result<Vec<BleService>, ApiError> {
        let (bus, adapter, objects) = self.ready().await?;
        let unknown = || {
            ApiError::new(
                ErrorCode::NoResponse,
                format!("The device {address} was not heard"),
                "Scan first, close to the device. Its address may have changed.",
            )
            .on_bus(&bus)
        };
        let devices = with(&objects, DEVICE);
        let found = devices.into_iter().find(|(path, properties)| {
            path.starts_with(&adapter)
                && text(properties, "Address").is_some_and(|a| a.eq_ignore_ascii_case(address))
        });
        let (path, properties) = found.ok_or_else(unknown)?;
        let address = &text(properties, "Address").unwrap_or_default();
        let connected = is(properties, "Connected");
        {
            let mut state = lock(&self.state);
            if !connected && !state.heard.contains_key(path) {
                return Err(unknown());
            }
            match state.held.get_mut(address) {
                Some(held) if held.client != client => return Err(taken(&bus, held)),
                // It may have left and come back.
                Some(held) => held.opened |= !connected,
                None => {
                    let held = Held {
                        client: client.into(),
                        label: label.into(),
                        path: path.into(),
                        opened: !connected,
                        subscriptions: Vec::new(),
                    };
                    state.held.insert(address.clone(), held);
                }
            }
        }
        let mut request = request(&bus, label, "ble.connect");
        request.parameters = json!({
            "device": address,
            "address_type": text(properties, "AddressType").unwrap_or_default(),
        });
        let open = self.open(&bus, path, connected);
        let result = self.operator.ask(request, open).await;
        if result.is_err() {
            let held = lock(&self.state).held.remove(address);
            if let Some(held) = held {
                self.close(&held).await;
            }
        }
        result
    }

    async fn open(
        &self,
        bus: &str,
        path: &str,
        connected: bool,
    ) -> Result<Vec<BleService>, ApiError> {
        if !connected {
            let place = (path, DEVICE, "Connect");
            let opened = self.call::<()>(CONNECT, place, &()).await;
            opened.map_err(|failure| failure.explain(bus, "The device did not connect"))?;
        }
        let list = async {
            loop {
                let objects = self.objects().await?.unwrap_or_default();
                let device = of(&objects, path, DEVICE);
                if device.is_some_and(|device| is(device, "ServicesResolved")) {
                    return Ok(services(&objects, path));
                }
                if !device.is_some_and(|device| is(device, "Connected")) {
                    let message = "The device left before it said what it offers";
                    let action = "Bring it closer and try again.";
                    return Err(ApiError::new(ErrorCode::Disconnected, message, action).on_bus(bus));
                }
                tokio::time::sleep(TICK).await;
            }
        };
        timeout(RESOLVE, list)
            .await
            .unwrap_or_else(|_| Err(late(bus, "The device did not say what it offers")))
    }

    /// Ends a connection, unless another program made it.
    async fn close(&self, held: &Held) {
        if !held.opened {
            return;
        }
        // It also cancels a connection that did not finish.
        let place = (held.path.as_str(), DEVICE, "Disconnect");
        if let Err(Failure::Late) = self.call::<()>(ANSWER, place, &()).await {
            eprintln!(
                "interpres: {} may still be connected",
                held.path.rsplit('/').next().unwrap_or_default()
            );
        }
    }

    /// The device of a client.
    fn held(&self, client: &str, address: &str) -> Result<Held, ApiError> {
        let state = lock(&self.state);
        let held = state.held.get(address);
        held.filter(|held| held.client == client)
            .cloned()
            .ok_or_else(|| {
                ApiError::new(
                    ErrorCode::NotAcquired,
                    format!("This client is not connected to {address}"),
                    "Connect to the device first.",
                )
            })
    }

    async fn target(&self, held: &Held, characteristic: u16) -> Result<Target, ApiError> {
        let (bus, _, objects) = self.ready().await?;
        let all = with(&objects, GATT_CHARACTERISTIC).into_iter();
        let found = all
            .filter(|(path, _)| path.starts_with(&format!("{}/", held.path)))
            .find(|(path, _)| handle(path, "char") == Some(characteristic));
        let (path, properties) = found.ok_or_else(|| {
            let connected = of(&objects, &held.path, DEVICE);
            if connected.is_some_and(|device| is(device, "Connected")) {
                let message = format!("There is no characteristic {characteristic:04x}");
                let action = "See the ones it has with `interpres-cli ble inspect`.";
                ApiError::new(ErrorCode::Unsupported, message, action).on_bus(&bus)
            } else {
                let action = "Bring it closer and connect again.";
                ApiError::new(ErrorCode::Disconnected, "The device left", action).on_bus(&bus)
            }
        })?;
        let uuid = text(properties, "UUID").unwrap_or_default();
        Ok(Target {
            path: path.into(),
            characteristic: BleCharacteristic {
                handle: characteristic,
                name: String::new(),
                uuid,
                operations: texts(properties, "Flags"),
            },
            bus,
        })
    }

    /// Reads a characteristic of a device of the client.
    ///
    /// # Errors
    ///
    /// Fails if the characteristic cannot be read, with the reason of the device.
    pub async fn read(
        &self,
        client: &str,
        address: &str,
        characteristic: u16,
    ) -> Result<Vec<u8>, ApiError> {
        let held = self.held(client, address)?;
        let target = self.target(&held, characteristic).await?;
        if !target.characteristic.can_read() {
            return Err(not_offered(&target, "be read"));
        }
        let request = target.request(&held.label, "ble.read", address);
        let read = async {
            let place = (target.path.as_str(), GATT_CHARACTERISTIC, "ReadValue");
            let options = HashMap::<&str, Variant<'_>>::new();
            let value = self.call::<Vec<u8>>(READ, place, &(options,)).await;
            value.map_err(|failure| {
                failure.explain(&target.bus, "The characteristic could not be read")
            })
        };
        self.operator.ask(request, read).await
    }

    /// Checks that a client can subscribe, before it asks for permission. Returns the
    /// bus where it will be recorded.
    ///
    /// # Errors
    ///
    /// Fails if the characteristic does not notify.
    pub async fn check_subscription(
        &self,
        client: &str,
        address: &str,
        characteristic: u16,
    ) -> Result<String, ApiError> {
        let held = self.held(client, address)?;
        let target = self.target(&held, characteristic).await?;
        if target.characteristic.can_subscribe() {
            Ok(target.bus)
        } else {
            Err(not_offered(&target, "notify"))
        }
    }

    /// Subscribes a client. BlueZ writes the descriptor that starts the notifications,
    /// which is why it needs a permit.
    ///
    /// # Errors
    ///
    /// Fails if another program is subscribed or the device does not accept.
    pub async fn subscribe(
        &self,
        permit: SubscriptionPermit,
        client: &str,
        address: &str,
        characteristic: u16,
    ) -> Result<(Notifications, Recording), ApiError> {
        let held = self.held(client, address)?;
        let target = self.target(&held, characteristic).await?;
        let bus = target.bus.clone();
        let request = target.request(&held.label, "ble.subscribe", address);
        let session = self.operator.session(&bus).await?;
        let recording = Recording {
            operator: self.operator.clone(),
            request: request.clone(),
            from: sender(address, characteristic),
            session,
            notifications: 0,
        };
        let acquire = |_permit: SubscriptionPermit| async {
            let place = (target.path.as_str(), GATT_CHARACTERISTIC, "AcquireNotify");
            let options = HashMap::<&str, Variant<'_>>::new();
            let acquired = self.call::<(BusFd, u16)>(READ, place, &(options,)).await;
            match acquired {
                Ok((socket, _mtu)) => Ok(Subscribed(socket.into())),
                Err(Failure::Bus(zbus::Error::MethodError(name, detail, _)))
                    if name.ends_with(".NotPermitted") =>
                {
                    let said = detail.unwrap_or_default();
                    let message = format!("The characteristic is already notifying: {said}");
                    let action = "Close the other program that listens to it.";
                    Err(ApiError::new(ErrorCode::Busy, message, action).on_bus(&bus))
                }
                Err(failure) => {
                    Err(failure.explain(&bus, "The device did not accept the subscription"))
                }
            }
        };
        let Subscribed(socket) = self.operator.subscribe(permit, request, acquire).await?;
        if let Some(held) = lock(&self.state).held.get_mut(address) {
            held.subscriptions.push(characteristic);
        }
        Ok((Notifications { socket }, recording))
    }

    /// Forgets a subscription, and returns its name among the captures.
    ///
    /// # Errors
    ///
    /// Fails if the device is not of the client.
    pub fn unsubscribe(
        &self,
        client: &str,
        address: &str,
        characteristic: u16,
    ) -> Result<String, ApiError> {
        let held = self.held(client, address)?;
        if let Some(held) = lock(&self.state).held.get_mut(address) {
            held.subscriptions.retain(|other| *other != characteristic);
        }
        Ok(held.capture(address, characteristic))
    }

    /// Names of the captures of a device, which must end before it is left.
    ///
    /// # Errors
    ///
    /// Fails if the device is not of the client.
    pub fn captures(&self, client: &str, address: &str) -> Result<Vec<String>, ApiError> {
        let held = self.held(client, address)?;
        let subscriptions = held.subscriptions.iter();
        Ok(subscriptions
            .map(|characteristic| held.capture(address, *characteristic))
            .collect())
    }

    /// Leaves a device of a client.
    ///
    /// # Errors
    ///
    /// Fails if the device is not of the client or this cannot be recorded.
    pub async fn disconnect(&self, client: &str, address: &str) -> Result<(), ApiError> {
        let held = self.held(client, address)?;
        self.close(&held).await;
        lock(&self.state).held.remove(address);
        let bus = held.bus();
        let mut request = request(&bus, &held.label, "ble.disconnect");
        request.parameters = json!({ "device": address });
        let outcome = done(json!({ "closed": held.opened }));
        self.operator
            .recorder(move |recorder| recorder.operation(request, outcome))
            .await
            .map_err(|error| not_stored(&bus, &error))
    }

    /// The devices of a client.
    #[must_use]
    pub fn devices_of(&self, client: &str) -> Vec<String> {
        let state = lock(&self.state);
        let held = state.held.iter();
        held.filter(|(_, held)| held.client == client)
            .map(|(address, _)| address.clone())
            .collect()
    }

    #[must_use]
    pub fn is_scanning(&self, client: &str) -> bool {
        lock(&self.state).scans.contains_key(client)
    }

    /// Every client that uses the radio.
    #[must_use]
    pub fn clients(&self) -> Vec<String> {
        let state = lock(&self.state);
        let held = state.held.values().map(|held| held.client.clone());
        held.chain(state.scans.keys().cloned()).collect()
    }
}

impl Held {
    fn bus(&self) -> String {
        let adapter = self
            .path
            .rsplit_once('/')
            .map_or("", |(adapter, _)| adapter);
        bus_of(adapter)
    }

    fn capture(&self, address: &str, characteristic: u16) -> String {
        subscription(&self.bus(), address, characteristic)
    }
}

/// How the radio appears in the sessions.
fn equipment() -> Equipment {
    let mut equipment = Equipment::default();
    for number in 0..4 {
        let id = format!("bluetooth-hci{number}");
        let used = UsedBridge {
            id: id.clone(),
            model: Some("Bluetooth radio of the computer".into()),
            ..UsedBridge::default()
        };
        equipment.bridges.insert(id, used);
    }
    equipment
}

/// The device that a signal says that was heard now.
fn heard(signal: &zbus::Message) -> Option<String> {
    let header = signal.header();
    match header.member()?.as_str() {
        "InterfacesAdded" => {
            type Added<'a> = (ObjectPath<'a>, HashMap<String, Properties>);
            let body = signal.body();
            let (path, interfaces) = body.deserialize::<Added<'_>>().ok()?;
            // BlueZ also adds the devices that it remembers, without a signal.
            let device = interfaces.get(DEVICE)?;
            device
                .contains_key("RSSI")
                .then(|| path.as_str().to_owned())
        }
        "PropertiesChanged" => {
            let body = signal.body();
            let (interface, changed, _) = body
                .deserialize::<(String, Properties, Vec<String>)>()
                .ok()?;
            let news = ["RSSI", "ManufacturerData", "ServiceData", "AdvertisingData"];
            let device = interface == DEVICE;
            let news = device && news.iter().any(|name| changed.contains_key(*name));
            news.then(|| header.path().map(|path| path.as_str().to_owned()))?
        }
        _ => None,
    }
}

fn note(state: &mut State, path: &str, now: &str) {
    if state.heard.len() < MAX_DEVICES || state.heard.contains_key(path) {
        state.heard.insert(path.into(), now.into());
    }
    for scan in state.scans.values_mut() {
        if scan.seen.contains_key(path) {
            scan.seen.insert(path.into(), now.into());
        } else if scan.order.len() < MAX_DEVICES {
            scan.order.push(path.into());
            scan.seen.insert(path.into(), now.into());
        }
    }
}

/// The devices of a scan, and then the connected ones that it did not hear, because a
/// connected device often stops announcing itself.
fn found(objects: &ManagedObjects, scan: &Scan) -> Vec<BleDevice> {
    let all = with(objects, DEVICE);
    let heard = scan.order.iter().filter_map(|path| {
        let properties = all.get(path.as_str())?;
        Some(device(properties, scan.seen.get(path)))
    });
    let connected = all.iter().filter(|(path, properties)| {
        !scan.seen.contains_key(**path) && is(properties, "Connected")
    });
    heard
        .chain(connected.map(|(_, properties)| device(properties, None)))
        .collect()
}

enum Failure {
    Late,
    Bus(zbus::Error),
}

impl From<zbus::Error> for Failure {
    fn from(error: zbus::Error) -> Self {
        Self::Bus(error)
    }
}

impl Failure {
    fn explain(&self, bus: &str, what: &str) -> ApiError {
        match self {
            Self::Late => late(bus, &format!("{what}: there was no answer in time")),
            Self::Bus(error) => explain(bus, what, error),
        }
    }
}

fn late(bus: &str, message: &str) -> ApiError {
    let action = "Bring the device closer and try again.";
    let error = ApiError::new(ErrorCode::Timeout, message, action);
    if bus.is_empty() {
        error
    } else {
        error.on_bus(bus)
    }
}

fn not_scanning() -> ApiError {
    let message = "This client is not scanning";
    ApiError::new(ErrorCode::NotAcquired, message, "Start a scan first.")
}

fn taken(bus: &str, held: &Held) -> ApiError {
    ApiError::new(
        ErrorCode::Busy,
        format!("The device is in use by {}", held.label),
        "Wait until it is released, or close that program.",
    )
    .on_bus(bus)
}

fn not_offered(target: &Target, what: &str) -> ApiError {
    let characteristic = &target.characteristic;
    ApiError::new(
        ErrorCode::Unsupported,
        format!(
            "The characteristic {:04x} cannot {what}. It permits: {}",
            characteristic.handle,
            characteristic.operations.join(", ")
        ),
        "Choose another one of the device.",
    )
    .on_bus(&target.bus)
}

fn not_stored(bus: &str, error: &io::Error) -> ApiError {
    let mut result = ApiError::new(
        ErrorCode::NotRecorded,
        format!("The session could not be written: {error}. The result was discarded"),
        "Free some disk space and check the sessions directory.",
    )
    .on_bus(bus);
    result.errno = error.raw_os_error();
    result
}

fn done(details: Json) -> Outcome {
    Outcome {
        result: Status::Ok,
        read: String::new(),
        details,
        error: None,
        duration_us: None,
    }
}

/// The socket where BlueZ leaves each notification in its own packet. Closing it ends
/// the subscription.
pub struct Notifications {
    socket: OwnedFd,
}

impl Feed for Notifications {
    fn read(&mut self) -> io::Result<Batch> {
        let wait = Timespec {
            tv_sec: 0,
            tv_nsec: TICK.as_nanos() as _,
        };
        let mut ready = [PollFd::new(&self.socket, PollFlags::IN)];
        if poll(&mut ready, Some(&wait))? == 0 {
            return Ok(Batch::default());
        }
        let ended = ready[0]
            .revents()
            .intersects(PollFlags::HUP | PollFlags::ERR);
        let mut data = vec![0; LARGEST];
        let (length, _) = match recv(&self.socket, &mut data[..], RecvFlags::DONTWAIT) {
            Ok(received) => received,
            Err(rustix::io::Errno::AGAIN) => return Ok(Batch::default()),
            Err(error) => return Err(error.into()),
        };
        // A notification can be empty, but not after the other side closed.
        if length == 0 && ended {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "the device disconnected or stopped notifying",
            ));
        }
        data.truncate(length);
        let now = SystemTime::UNIX_EPOCH.elapsed().unwrap_or_default();
        Ok(Batch {
            items: vec![Item {
                time_ns: u64::try_from(now.as_nanos()).unwrap_or(u64::MAX),
                data,
            }],
            ..Batch::default()
        })
    }
}

/// Records the notifications of a subscription.
pub struct Recording {
    operator: Operator,
    /// Repeated in every session that the subscription reaches.
    request: Request,
    from: String,
    session: String,
    notifications: u64,
}

impl Store for Recording {
    fn store(&mut self, batch: &Batch, dropped: u64) -> io::Result<()> {
        let bus = self.request.bus.clone();
        self.operator.recorder_now(|recorder| {
            // The user can close a session while the subscription goes on.
            let session = recorder.prepare()?.to_owned();
            if session != self.session {
                recorder.operation(self.request.clone(), done(Json::Null))?;
                self.session = session;
            }
            if dropped > 0 {
                recorder.loss(Some(&bus), "disk_too_slow", Some(dropped))?;
            }
            for item in &batch.items {
                recorder.message(&bus, Some(&self.from), item.time_ns, &item.data)?;
                self.notifications += 1;
            }
            Ok(())
        })
    }

    fn end(&mut self, reason: &str) -> io::Result<()> {
        let request = Request {
            operation: "ble.stop".into(),
            ..self.request.clone()
        };
        let details = json!({ "reason": reason, "notifications": self.notifications });
        self.operator
            .recorder_now(|recorder| recorder.operation(request, done(details)))
    }
}
