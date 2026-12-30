// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! D-Bus objects of the daemon.

mod adc;
#[cfg(feature = "ble")]
mod ble;
mod bus;
#[cfg(feature = "can-listen")]
mod can;
mod declared;
mod flash;
mod gpio;
mod i2c;
#[cfg(feature = "infrared")]
mod infrared;
#[cfg(feature = "logic-analyzer")]
mod logic;
#[cfg(feature = "lora-sensors")]
mod lora;
#[cfg(feature = "modbus")]
mod modbus;
#[cfg(feature = "modbus")]
mod modbus_tcp;
mod network;
mod onewire;
mod pwm;
#[cfg(feature = "radio-spectrum")]
mod radio;
#[cfg(feature = "net-api")]
mod sharing;
mod spi;
mod stream;
mod uart;
mod wifi;

use std::{
    collections::HashMap,
    fs::File,
    io,
    os::fd::OwnedFd,
    sync::{Arc, Mutex, MutexGuard, PoisonError, atomic::AtomicBool},
    time::Duration,
};

use futures_util::StreamExt;
use interpres_client::{
    API_VERSION, ApiError, BUS_NAME, Bridge, BridgeChange, BusStatus, Capabilities, ChangeKind,
    ErrorCode, ExportedSession, FlagState, FlagStatus, FlashProgress, LogicProgress, OBJECT_PATH,
    PowerWarning, RecordFilter, SessionFilter, SessionInfo, SessionNotes, SessionSummary, Version,
};
use tokio::{sync::Notify, time::MissedTickBehavior};
use zbus::{
    Connection, connection,
    fdo::{DBusProxy, NameOwnerChangedStream, RequestNameFlags},
    interface,
    message::Header,
    names::{BusName, UniqueName},
    object_server::SignalEmitter,
};

#[cfg(feature = "modbus")]
use crate::authorization::RequestPermission;
use crate::{
    access::{Access, unknown},
    authorization::{Authorizer, READ, WritePermit},
    bridges::{self, Protocol},
    devices::Node,
    discovery::Registry,
    equipment, failures, gpio as gpio_engine,
    hardware::{Adapters, Hardware},
    jobs::Jobs,
    live::Captures,
    operations::{Operator, Recorded},
    power::Ports,
    pwm as pwm_engine,
    sessions::{self, Environment, Recorder, format::Request, index::Index},
    spi as spi_engine,
    worker::Worker,
};

/// How often reads are sent to the disk.
const SYNC_INTERVAL: Duration = Duration::from_secs(1);
/// USB power problems that a client which connects later still hears about.
const MAX_WARNINGS: usize = 20;
/// Most characters of what the user adds to a session.
const MAX_NAME: usize = 200;
const MAX_NOTES: usize = 20_000;

/// What the daemon knows about its hardware and who uses it.
struct State {
    registry: Registry,
    access: Access,
    ports: Ports,
    warnings: Vec<PowerWarning>,
    /// Bridges, and whether an SPI answer of each one may still arrive.
    lost_answers: HashMap<String, Arc<AtomicBool>>,
}

type SharedState = Arc<Mutex<State>>;

/// What every interface needs.
#[derive(Clone)]
struct Context {
    state: SharedState,
    operator: Operator,
    adapters: Adapters,
    authorizer: Authorizer,
    captures: Captures,
    copies: Jobs<FlashProgress>,
    signals: Jobs<LogicProgress>,
    /// Radio receivers and boards that are being asked something.
    #[cfg(any(feature = "lora-sensors", feature = "radio-spectrum"))]
    receivers: Jobs<()>,
    network: crate::network::Network,
    #[cfg(feature = "modbus")]
    modbus_tcp: crate::modbus_tcp::Devices,
    #[cfg(feature = "net-api")]
    sharing: sharing::Sharing,
    /// Missing if BLE is disabled.
    #[cfg(feature = "ble")]
    radio: Option<crate::ble::Radio>,
    /// Missing if captures of the Bluetooth traffic are disabled.
    #[cfg(feature = "ble-capture")]
    traffic: Option<crate::traffic::Traffic>,
    /// Something may have changed the state of a bus.
    changed: Arc<Notify>,
    /// The connected devices must be read again.
    look: Arc<Notify>,
}

/// A bus that its client may operate now.
struct Device<D> {
    worker: Arc<Worker<D>>,
    bridge: &'static bridges::Bridge,
    /// The clock of an I2C bus now, if it is known.
    clock_hz: Option<u32>,
    /// What will be recorded, without the operation.
    request: Request,
}

impl Context {
    /// Returns to input what a client left as output on a bus, and stops its signals.
    async fn free_outputs(&self, bus: &str, client: &str) -> Result<(), ApiError> {
        let protocol = {
            let state = lock(&self.state);
            state.registry.node(bus).map(Node::protocol)
        };
        match protocol {
            Some(Protocol::Gpio) => {
                let release =
                    |a: &mut Box<dyn gpio_engine::Adapter>| gpio_engine::release_all(&mut **a);
                let limit = gpio_engine::LIMIT;
                self.undo(bus, client, "gpio.release", limit, release).await
            }
            Some(Protocol::Pwm) => {
                let release =
                    |a: &mut Box<dyn pwm_engine::Adapter>| pwm_engine::release_all(&mut **a);
                let limit = pwm_engine::LIMIT;
                self.undo(bus, client, "pwm.release", limit, release).await
            }
            _ => Ok(()),
        }
    }

    /// Undoes what a client did on a bus, if it operated it.
    async fn undo<D: Send + 'static, T: Recorded + Send + 'static>(
        &self,
        bus: &str,
        client: &str,
        operation: &str,
        limit: Duration,
        release: impl FnOnce(&mut D) -> std::io::Result<T> + Send + 'static,
    ) -> Result<(), ApiError> {
        let found = {
            let mut state = lock(&self.state);
            if !state.access.operated_by(client).iter().any(|b| b == bus) {
                return Ok(());
            }
            let label = state.access.status(bus).client;
            let start = |_: &Node| Err(std::io::Error::other("it was not operated"));
            let found = state.access.worker::<D>(bus, client, start)?;
            (found, label)
        };
        let ((worker, node), label) = found;
        let request = Request {
            client: label,
            bus: bus.into(),
            bridge: bus.split('/').next().unwrap_or_default().into(),
            operation: operation.into(),
            ..Request::default()
        };
        self.operator
            .make_safe(&worker, node.bridge(), limit, request, release)
            .await
            .map(|_| ())
    }

    /// Ends whatever takes a bus for a long time, once it is recorded.
    async fn stop_work(&self, bus: &str) {
        // First, since it can be about to start a capture.
        #[cfg(any(feature = "lora-sensors", feature = "radio-spectrum"))]
        self.receivers.stop(bus).await;
        self.captures.stop(bus).await;
        self.copies.stop(bus).await;
        self.signals.stop(bus).await;
    }

    /// Takes everything back from a client that left.
    async fn leave(&self, client: &str) {
        self.authorizer.forget(client);
        #[cfg(feature = "net-api")]
        self.sharing.leave(client).await;
        for bus in self.network.of_client(client) {
            let _ = self.network.close(client, &bus);
            self.captures.stop(&bus).await;
        }
        #[cfg(feature = "modbus")]
        self.modbus_tcp.leave(client);
        #[cfg(feature = "ble-capture")]
        if let Some(traffic) = &self.traffic {
            traffic.stop(client).await;
        }
        #[cfg(feature = "ble")]
        self.leave_radio(client).await;
        let buses = lock(&self.state).access.buses_of(client);
        for bus in buses {
            self.stop_work(&bus).await;
            if let Err(error) = self.free_outputs(&bus, client).await {
                eprintln!("interpres: {bus} may still have outputs: {error}");
            }
        }
        lock(&self.state).access.release_client(client);
        self.changed.notify_one();
    }

    /// Ends the subscriptions to a device, and then its connection.
    #[cfg(feature = "ble")]
    async fn leave_device(&self, client: &str, address: &str) -> Result<(), ApiError> {
        let Some(radio) = &self.radio else {
            return Ok(());
        };
        for capture in radio.captures(client, address)? {
            self.captures.stop(&capture).await;
        }
        radio.disconnect(client, address).await
    }

    #[cfg(feature = "ble")]
    async fn leave_radio(&self, client: &str) {
        let Some(radio) = &self.radio else {
            return;
        };
        for address in radio.devices_of(client) {
            if let Err(error) = self.leave_device(client, &address).await {
                eprintln!("interpres: {address} was not left well: {error}");
            }
        }
        if radio.is_scanning(client)
            && let Err(error) = radio.stop_scan(client).await
        {
            eprintln!("interpres: a scan did not end well: {error}");
        }
    }

    /// Waits for a change of who looks at this computer, and announces it.
    async fn announce_sharing(&self, connection: &Connection) {
        #[cfg(feature = "net-api")]
        {
            self.sharing.changed.notified().await;
            let announced = async {
                let emitter = SignalEmitter::new(connection, interpres_client::SHARING_PATH)?;
                sharing::Interface::state_changed(&emitter, self.sharing.state()).await
            };
            if let Err(error) = announced.await {
                eprintln!("interpres: cannot announce who looks at this computer: {error}");
            }
        }
        #[cfg(not(feature = "net-api"))]
        {
            let _ = connection;
            std::future::pending().await
        }
    }

    async fn may_read(&self, connection: &Connection, header: &Header<'_>) -> Result<(), ApiError> {
        self.authorizer
            .check(connection, header, READ, &HashMap::new())
            .await
    }

    /// The only way for an interface to obtain permission to write.
    async fn permit(
        &self,
        connection: &Connection,
        header: &Header<'_>,
        bus: &str,
    ) -> Result<WritePermit, ApiError> {
        let client = sender(header)?.as_str();
        let (voltage, label) = {
            let access = &mut lock(&self.state).access;
            (access.voltage(bus, client)?, access.status(bus).client)
        };
        let session = self.operator.session(bus).await?;
        self.authorizer
            .permit(connection, header, &label, bus, Some(voltage), session)
            .await
    }

    /// The only way to obtain permission to ask a LoRa board for its state.
    #[cfg(feature = "lora-sensors")]
    async fn permit_board(
        &self,
        connection: &Connection,
        header: &Header<'_>,
        bus: &str,
    ) -> Result<crate::authorization::BoardPermission, ApiError> {
        let session = self.operator.session(bus).await?;
        self.authorizer
            .permit_board(connection, header, bus, session)
            .await
    }

    /// The voltage that the caller declared, which is needed to send anything.
    #[cfg(feature = "modbus")]
    fn declared(&self, bus: &str, header: &Header<'_>) -> Result<u32, ApiError> {
        let client = sender(header)?.as_str();
        lock(&self.state).access.voltage(bus, client)
    }

    /// The only way to obtain permission to send Modbus requests.
    #[cfg(feature = "modbus")]
    async fn permit_requests(
        &self,
        connection: &Connection,
        header: &Header<'_>,
        bus: &str,
    ) -> Result<RequestPermission, ApiError> {
        let voltage = self.declared(bus, header)?;
        let label = lock(&self.state).access.status(bus).client;
        let session = self.operator.session(bus).await?;
        self.authorizer
            .permit_requests(connection, header, &label, bus, voltage, session)
            .await
    }

    /// How to open an SPI bus, whose bridge can have others.
    fn open_spi(&self, bus: &str) -> impl Fn(&Node) -> Box<dyn spi_engine::Adapter> + 'static {
        let open = self.adapters.spi.clone();
        let bridge = bus.split('/').next().unwrap_or_default().to_owned();
        let lost = lock(&self.state)
            .lost_answers
            .entry(bridge)
            .or_default()
            .clone();
        move |node| {
            let adapter = open(node);
            if node.bridge().late_spi_answers {
                return Box::new(spi_engine::Guarded::new(adapter, lost.clone()));
            }
            adapter
        }
    }

    /// Finds the caller's bus and starts its thread if needed.
    fn device<D: Send + 'static>(
        &self,
        bus: &str,
        header: &Header<'_>,
        protocol: Protocol,
        open: impl Fn(&Node) -> D + Send + 'static,
    ) -> Result<Device<D>, ApiError> {
        let sender = sender(header)?;
        let mut state = lock(&self.state);
        let node = state.registry.node(bus).ok_or_else(|| unknown(bus))?;
        if node.protocol() != protocol {
            let message = format!("This is not a bus of type `{}`", protocol.as_str());
            return Err(failures::unsupported(bus, message));
        }
        let start = |node: &Node| {
            let node = node.clone();
            Worker::start(node.name(), {
                let node = node.clone();
                move || Ok(open(&node))
            })
        };
        let (worker, node) = state.access.worker(bus, sender.as_str(), start)?;
        Ok(Device {
            worker,
            bridge: node.bridge(),
            clock_hz: node.i2c_clock(),
            request: Request {
                client: state.access.status(bus).client,
                bus: bus.into(),
                bridge: bus.split('/').next().unwrap_or_default().into(),
                ..Request::default()
            },
        })
    }
}

struct Daemon {
    flags: Vec<FlagStatus>,
    context: Context,
    index: Arc<Mutex<Index>>,
}

#[interface(name = "eco.interpres.Daemon")]
impl Daemon {
    /// Version of the API. Clients call this before anything else.
    fn get_api_version(&self) -> Version {
        API_VERSION
    }

    /// Versions, connected bridges with their limits, the state of every bus and flag.
    fn get_capabilities(&self) -> Capabilities {
        Capabilities {
            api_version: API_VERSION,
            program_version: env!("CARGO_PKG_VERSION").into(),
            status: self.get_bus_status(),
            bridges: self.get_bridges(),
            flags: self.flags.clone(),
            power_warnings: lock(&self.context.state).warnings.clone(),
        }
    }

    /// Connected bridges with their buses and limits.
    fn get_bridges(&self) -> Vec<Bridge> {
        lock(&self.context.state).registry.bridges()
    }

    /// State of every connected bus.
    fn get_bus_status(&self) -> Vec<BusStatus> {
        let state = lock(&self.context.state);
        let buses = state.registry.buses();
        buses.map(|(bus, _)| state.access.status(bus)).collect()
    }

    /// Opens a session with a name.
    async fn open_session(
        &self,
        name: String,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
    ) -> Result<SessionInfo, ApiError> {
        self.context.may_read(connection, &header).await?;
        let dbus = DBusProxy::new(connection).await.map_err(ApiError::from)?;
        let client = describe(&dbus, sender(&header)?).await;
        let open = move |recorder: &mut Recorder| recorder.open(&name, &client);
        let result = self.context.operator.recorder(open).await;
        result.map_err(|error| session_error(&error))
    }

    /// Closes the current session. The list is empty if there was none.
    async fn close_session(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
    ) -> Result<Vec<SessionInfo>, ApiError> {
        self.context.may_read(connection, &header).await?;
        let result = self.context.operator.recorder(Recorder::close).await;
        let closed = result.map_err(|error| session_error(&error))?;
        Ok(closed.into_iter().collect())
    }

    /// Every session, from the newest.
    async fn get_sessions(&self) -> Result<Vec<SessionInfo>, ApiError> {
        let result = self
            .context
            .operator
            .recorder(|recorder| recorder.list())
            .await;
        result.map_err(|error| session_error(&error))
    }

    /// The sessions that the filter accepts, from the newest.
    async fn find_sessions(
        &self,
        filter: SessionFilter,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
    ) -> Result<Vec<SessionSummary>, ApiError> {
        self.context.may_read(connection, &header).await?;
        let index = Arc::clone(&self.index);
        let find = move || lock_index(&index).find(&filter);
        blocking(find).await.map_err(|error| lookup_error(&error))
    }

    /// The content of `sesion.toml`, which says with what a session was recorded.
    async fn get_session_metadata(
        &self,
        id: String,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
    ) -> Result<String, ApiError> {
        self.context.may_read(connection, &header).await?;
        let root = self.context.operator.recorder(|r| Ok(r.root().to_owned()));
        let root = root.await.map_err(|error| lookup_error(&error))?;
        let read = move || sessions::index::metadata(&root, &id);
        blocking(read).await.map_err(|error| lookup_error(&error))
    }

    /// Some records of a session, as they are in its file.
    async fn get_session_records(
        &self,
        id: String,
        after: u64,
        count: u32,
        filter: RecordFilter,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
    ) -> Result<Vec<String>, ApiError> {
        self.context.may_read(connection, &header).await?;
        let root = self.context.operator.recorder(|r| Ok(r.root().to_owned()));
        let root = root.await.map_err(|error| lookup_error(&error))?;
        // Outside the recorder, which other operations need meanwhile.
        let read = move || sessions::index::records(&root, &id, after, count, filter);
        blocking(read).await.map_err(|error| lookup_error(&error))
    }

    /// Replaces the name and the notes that the user adds to a session.
    async fn annotate_session(
        &self,
        id: String,
        name: String,
        text: String,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
    ) -> Result<SessionNotes, ApiError> {
        self.context.may_read(connection, &header).await?;
        if name.chars().count() > MAX_NAME || text.chars().count() > MAX_NOTES {
            return Err(ApiError::new(
                ErrorCode::Unsupported,
                format!("A name has up to {MAX_NAME} characters, and notes up to {MAX_NOTES}"),
                "Write something shorter.",
            ));
        }
        let annotate = move |r: &mut Recorder| r.annotate(&id, &name, &text);
        let notes = self.context.operator.recorder(annotate).await;
        notes.map_err(|error| lookup_error(&error))
    }

    /// Writes a session that is not open to a file of the caller, as a `tar.zst`
    /// package with the hash of every file.
    async fn export_session(
        &self,
        id: String,
        file: zbus::OwnedFd,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
    ) -> Result<ExportedSession, ApiError> {
        self.context.may_read(connection, &header).await?;
        let file = File::from(OwnedFd::from(file));
        // Anything else could block a thread forever.
        if !file.metadata().is_ok_and(|details| details.is_file()) {
            return Err(ApiError::new(
                ErrorCode::Unsupported,
                "The destination is not a file",
                "Export to a normal file.",
            ));
        }
        let operator = &self.context.operator;
        let directory = operator.recorder(move |r| r.finished(&id)).await;
        let directory = directory.map_err(|error| export_error(&error))?;
        // Outside the recorder, which other operations need meanwhile.
        let export = move || sessions::export::export(&directory, &file);
        let exported = tokio::task::spawn_blocking(export).await;
        let exported = exported.map_err(io::Error::other).flatten();
        let package = exported.map_err(|error| export_error(&error))?;
        Ok(ExportedSession {
            hash: package.hash,
            size: package.size,
        })
    }

    /// Opens a `.sr` file of a session, only to read it.
    async fn open_capture(
        &self,
        id: String,
        name: String,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
    ) -> Result<zbus::OwnedFd, ApiError> {
        self.context.may_read(connection, &header).await?;
        let open = move |recorder: &mut Recorder| recorder.open_capture(&id, &name);
        let file = self.context.operator.recorder(open).await;
        let file = file.map_err(|error| {
            let message = format!("The capture was not opened: {error}");
            let action = "See the files of the session with `interpres-cli session show`.";
            let mut result = ApiError::new(ErrorCode::Internal, message, action);
            result.errno = error.raw_os_error();
            result
        })?;
        Ok(OwnedFd::from(file).into())
    }

    /// A bridge was connected, disconnected or changed its buses.
    #[zbus(signal)]
    async fn bridge_changed(emitter: &SignalEmitter<'_>, change: BridgeChange) -> zbus::Result<()>;

    /// The kernel reported overcurrent in a USB port.
    #[zbus(signal)]
    async fn power_warned(emitter: &SignalEmitter<'_>, warning: PowerWarning) -> zbus::Result<()>;
}

/// Runs something that waits for the disk.
async fn blocking<T: Send + 'static>(
    action: impl FnOnce() -> io::Result<T> + Send + 'static,
) -> io::Result<T> {
    let result = tokio::task::spawn_blocking(action).await;
    result.map_err(io::Error::other).flatten()
}

fn lock_index(index: &Mutex<Index>) -> MutexGuard<'_, Index> {
    index.lock().unwrap_or_else(PoisonError::into_inner)
}

fn lookup_error(error: &io::Error) -> ApiError {
    let (code, action) = match error.kind() {
        io::ErrorKind::InvalidInput => (ErrorCode::Unsupported, "Write the day as 2026-12-23."),
        io::ErrorKind::NotFound => (
            ErrorCode::Internal,
            "List the sessions again. It may have been moved.",
        ),
        io::ErrorKind::InvalidData => (
            ErrorCode::Internal,
            "Its files are damaged or come from a later version. They were left as they are.",
        ),
        _ => (
            ErrorCode::Internal,
            "Check the disk space and the sessions directory.",
        ),
    };
    let message = format!("The sessions could not be used: {error}");
    let mut result = ApiError::new(code, message, action);
    result.errno = error.raw_os_error();
    result
}

fn export_error(error: &io::Error) -> ApiError {
    let action = match error.kind() {
        io::ErrorKind::ResourceBusy => "Close it first with `interpres-cli session close`.",
        io::ErrorKind::NotFound => "List the sessions with `interpres-cli session list`.",
        _ => "Check the disk space. The file is not complete, so delete it.",
    };
    let message = format!("The session was not exported: {error}");
    let mut result = ApiError::new(ErrorCode::Internal, message, action);
    result.errno = error.raw_os_error();
    result
}

fn session_error(error: &std::io::Error) -> ApiError {
    if error.kind() == std::io::ErrorKind::AlreadyExists {
        return ApiError::new(
            ErrorCode::SessionOpen,
            format!("Cannot open another session: {error}"),
            "Close it with `interpres-cli session close`.",
        );
    }
    if error.kind() == io::ErrorKind::ResourceBusy {
        return ApiError::new(
            ErrorCode::Busy,
            format!("The session was not closed: {error}"),
            "Wait until it ends, or stop it.",
        );
    }
    let mut result = ApiError::new(
        ErrorCode::NotRecorded,
        format!("The sessions could not be used: {error}"),
        "Check the disk space and the sessions directory.",
    );
    result.errno = error.raw_os_error();
    result
}

fn sender<'a>(header: &'a Header<'_>) -> Result<&'a UniqueName<'a>, ApiError> {
    header.sender().ok_or_else(|| {
        ApiError::new(
            ErrorCode::Internal,
            "The request does not say who sent it",
            "Use the system bus.",
        )
    })
}

/// Name of a client's program, so that a person can recognize it.
async fn describe(dbus: &DBusProxy<'_>, client: &UniqueName<'_>) -> String {
    let name = BusName::from(client.to_owned());
    let Ok(pid) = dbus.get_connection_unix_process_id(name).await else {
        return client.to_string();
    };
    match std::fs::read_to_string(format!("/proc/{pid}/comm")) {
        Ok(program) => {
            // Any program chooses its own name, and this one goes to the log.
            let safe = |c: char| {
                if c == ' ' || c.is_ascii_graphic() && c != '"' {
                    c
                } else {
                    '?'
                }
            };
            let program: String = program.trim().chars().map(safe).collect();
            format!("{program} (PID {pid})")
        }
        Err(_) => format!("PID {pid}"),
    }
}

fn already_open(bus: &str) -> ApiError {
    ApiError::new(
        ErrorCode::Busy,
        "The port is already open",
        "Release the bus before using other settings.",
    )
    .on_bus(bus)
}

/// Explains why a capture did not start.
fn not_started(bus: &str, error: &std::io::Error) -> ApiError {
    if error.kind() == std::io::ErrorKind::AlreadyExists {
        return already_open(bus);
    }
    ApiError::new(
        ErrorCode::Internal,
        format!("The capture could not start: {error}"),
        "Check the system's resources.",
    )
    .on_bus(bus)
}

/// A panic elsewhere does not make the state invalid.
fn lock(state: &SharedState) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The daemon's service, already published.
pub struct Service {
    connection: Connection,
    /// Programs that connect to D-Bus or leave it.
    clients: NameOwnerChangedStream,
    objects: bus::Objects,
    context: Context,
    /// Nothing is watched when USB bridges are disabled.
    hardware: Option<Hardware>,
}

impl Service {
    /// Publishes the daemon on the bus that `builder` connects to.
    ///
    /// # Errors
    ///
    /// Fails if the bus cannot be reached or the name belongs to another daemon.
    pub async fn start(
        builder: connection::Builder<'_>,
        flags: Vec<FlagStatus>,
        hardware: Hardware,
        operator: Operator,
    ) -> zbus::Result<Self> {
        let is_on = |name: &str| {
            let mut flags = flags.iter();
            flags.any(|flag| flag.name == name && flag.state == FlagState::On)
        };
        let enabled = is_on("usb_bridges");
        let buses = bus::Enabled {
            can: is_on("can_listen"),
            modbus: is_on("modbus_read"),
            infrared: is_on("ir"),
            spectrum: is_on("radio_spectrum"),
            sensors: is_on("radio_sensors"),
            lora: is_on("lora_sensors"),
        };
        #[cfg(feature = "net-api")]
        #[cfg(feature = "modbus")]
        let read_modbus = is_on("modbus_read");
        let shared = is_on("net_api");
        let labels = hardware.adapters.gpio_label.clone();
        let mut registry = Registry::new(&hardware.sysfs).with_labels(labels);
        for flag in ["ch347", "pico", "logic_analyzer"] {
            if is_on(flag) {
                registry.enable(flag);
            }
        }
        if enabled {
            registry.refresh();
        }
        let environment = Environment {
            computer: equipment::computer(&hardware.sysfs),
            flags: flags
                .iter()
                .map(|flag| (flag.name.clone(), flag.state.as_str().into()))
                .collect(),
        };
        let connected = equipment::describe(&registry.bridges(), &registry);
        operator.recorder_now(|recorder| {
            recorder.set_environment(environment);
            recorder.add_equipment(connected);
            Ok(())
        })?;
        let state = Arc::new(Mutex::new(State {
            registry,
            access: Access::default(),
            ports: Ports::new(&hardware.sysfs),
            warnings: Vec::new(),
            lost_answers: HashMap::new(),
        }));
        let index = Index::new(operator.recorder_now(|r| Ok(r.root().to_owned()))?);
        // Its objects are added before the name is requested.
        let connection = builder.build().await?;
        #[cfg(feature = "ble")]
        let radio =
            is_on("ble").then(|| crate::ble::Radio::new(connection.clone(), operator.clone()));
        let context = Context {
            state,
            network: crate::network::Network::new(operator.clone()),
            #[cfg(feature = "modbus")]
            modbus_tcp: crate::modbus_tcp::Devices::new(operator.clone()),
            #[cfg(feature = "net-api")]
            sharing: sharing::Sharing::default(),
            operator,
            adapters: hardware.adapters.clone(),
            authorizer: Authorizer::default(),
            captures: Captures::default(),
            copies: Jobs::new("A memory is being copied on this bus. Nothing was sent"),
            signals: Jobs::new("The analyzer is already in use"),
            #[cfg(any(feature = "lora-sensors", feature = "radio-spectrum"))]
            receivers: Jobs::new("The receiver is already in use"),
            #[cfg(feature = "ble")]
            radio,
            #[cfg(feature = "ble-capture")]
            traffic: is_on("ble_capture").then(crate::traffic::Traffic::default),
            changed: Arc::default(),
            look: Arc::default(),
        };
        let daemon = Daemon {
            flags,
            context: context.clone(),
            index: Arc::new(Mutex::new(index)),
        };
        let server = connection.object_server();
        server.at(OBJECT_PATH, daemon).await?;
        #[cfg(feature = "ble")]
        {
            let ble = ble::Ble {
                radio: context.radio.clone(),
                context: context.clone(),
            };
            server.at(interpres_client::BLE_PATH, ble).await?;
        }
        let meter = Arc::clone(&hardware.adapters.wifi);
        let operator = context.operator.clone();
        let wifi = wifi::Wifi {
            wifi: crate::wifi::Wifi::new(connection.clone(), operator, meter),
            context: context.clone(),
        };
        server.at(interpres_client::WIFI_PATH, wifi).await?;
        let network = network::Network {
            context: context.clone(),
        };
        server.at(interpres_client::NETWORK_PATH, network).await?;
        #[cfg(feature = "modbus")]
        {
            let modbus_tcp = modbus_tcp::ModbusTcp {
                context: context.clone(),
                enabled: read_modbus,
            };
            server
                .at(interpres_client::NETWORK_PATH, modbus_tcp)
                .await?;
        }
        #[cfg(feature = "net-api")]
        {
            let sharing = sharing::Interface {
                context: context.clone(),
                enabled: shared,
            };
            server.at(interpres_client::SHARING_PATH, sharing).await?;
        }
        let mut objects = bus::Objects::new(connection.clone(), context.clone(), buses);
        objects.update().await?;
        // Before the name exists, so no client can leave unnoticed.
        let clients = DBusProxy::new(&connection)
            .await?
            .receive_name_owner_changed()
            .await?;
        // By default a second daemon would wait in a queue for the name.
        connection
            .request_name_with_flags(BUS_NAME, RequestNameFlags::DO_NOT_QUEUE)
            .await?;
        Ok(Self {
            connection,
            clients,
            objects,
            context,
            hardware: enabled.then_some(hardware),
        })
    }

    /// The captures in progress.
    #[must_use]
    pub fn captures(&self) -> Captures {
        self.context.captures.clone()
    }

    /// What must be done before the program ends.
    #[must_use]
    pub fn stopper(&self) -> Stopper {
        Stopper(self.context.clone())
    }

    async fn warn_of_power(&self, emitter: &SignalEmitter<'_>, warning: PowerWarning) {
        let (port, bridges) = (warning.port.clone(), warning.bridges.clone());
        let events = warning.events;
        let record = move |recorder: &mut Recorder| recorder.overcurrent(&port, events, &bridges);
        if let Err(error) = self.context.operator.recorder(record).await {
            eprintln!("interpres: cannot record overcurrent: {error}");
        }
        if let Err(error) = Daemon::power_warned(emitter, warning).await {
            eprintln!("interpres: cannot announce overcurrent: {error}");
        }
    }

    /// Announces hardware changes until something essential fails.
    ///
    /// # Errors
    ///
    /// Always ends with the reason why the daemon cannot continue.
    pub async fn run(self) -> Result<(), String> {
        let connection = self.connection.clone();
        let stopper = Stopper(self.context.clone());
        let result = self.serve().await;
        // Leaving a radio needs the connection, whose own objects keep it open.
        stopper.stop().await;
        let _ = connection.close().await;
        result
    }

    async fn serve(mut self) -> Result<(), String> {
        let emitter = SignalEmitter::new(&self.connection, OBJECT_PATH)
            .map_err(|error| format!("cannot send signals: {error}"))?;
        let mut sync = tokio::time::interval(SYNC_INTERVAL);
        sync.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            let notice = async {
                match &mut self.hardware {
                    Some(hardware) => hardware.changes.recv().await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                _ = sync.tick() => {
                    if let Err(error) = self.context.operator.recorder(Recorder::sync).await {
                        eprintln!("interpres: cannot store the session: {error}");
                    }
                    self.objects.announce().await;
                    continue;
                }
                () = self.context.changed.notified() => {
                    self.objects.announce().await;
                    continue;
                }
                change = self.clients.next() => {
                    let Some(change) = change else {
                        return Err("programs that leave are no longer announced".into());
                    };
                    if let Ok(change) = change.args()
                        && change.new_owner().is_none()
                    {
                        // Not here, since a bus can take seconds to answer.
                        let context = self.context.clone();
                        let client = change.name().to_string();
                        tokio::spawn(async move { context.leave(&client).await });
                    }
                    continue;
                }
                () = self.context.announce_sharing(&self.connection) => continue,
                () = self.context.look.notified() => {}
                () = self.connection.closed() => {
                    return Err("lost the connection to the system bus".into());
                }
                notice = notice => if notice.is_none() {
                    return Err("device changes are no longer announced".into());
                },
            }
            let (changes, lost, warnings) = {
                let mut state = lock(&self.context.state);
                let changes = state.registry.refresh();
                for change in &changes {
                    if change.kind == ChangeKind::Disconnected {
                        state.lost_answers.remove(&change.bridge.id);
                    }
                }
                let gone: Vec<_> = changes
                    .iter()
                    .filter(|change| change.kind == ChangeKind::Disconnected)
                    .flat_map(|change| &change.bridge.buses)
                    .map(|bus| bus.id.as_str())
                    .collect();
                let State {
                    registry, access, ..
                } = &mut *state;
                let lost = access.forget_missing(registry, &gone);
                let warnings = state.power_warnings(&changes);
                (changes, lost, warnings)
            };
            // First of all, since it can explain everything that follows.
            for warning in warnings {
                self.warn_of_power(&emitter, warning).await;
            }
            for bus in &lost {
                self.context.stop_work(bus).await;
            }
            let bridges: Vec<_> = changes.iter().map(|c| c.bridge.clone()).collect();
            let connected = equipment::describe(&bridges, &lock(&self.context.state).registry);
            let known = self.context.operator.recorder(move |recorder| {
                recorder.add_equipment(connected);
                Ok(())
            });
            if let Err(error) = known.await {
                eprintln!("interpres: sessions will not describe a bridge: {error}");
            }
            // Whoever hears about a bridge can already use its buses.
            if let Err(error) = self.objects.update().await {
                eprintln!("interpres: cannot publish a bus: {error}");
            }
            self.objects.announce().await;
            let outputs = |bus: &String| bus.ends_with("/gpio") || bus.ends_with("/pwm");
            for bus in lost.into_iter().filter(outputs) {
                let record = move |recorder: &mut Recorder| {
                    recorder.loss(Some(&bus), "output_state_unknown", None)
                };
                if let Err(error) = self.context.operator.recorder(record).await {
                    eprintln!("interpres: cannot record a disconnection: {error}");
                }
            }
            for change in changes {
                if change.kind == ChangeKind::Disconnected {
                    let bridge = change.bridge.id.clone();
                    let record = move |recorder: &mut Recorder| {
                        recorder.loss(Some(&bridge), "bridge_disconnected", None)
                    };
                    if let Err(error) = self.context.operator.recorder(record).await {
                        eprintln!("interpres: cannot record a disconnection: {error}");
                    }
                }
                if let Err(error) = Daemon::bridge_changed(&emitter, change).await {
                    eprintln!("interpres: cannot announce a change: {error}");
                }
            }
        }
    }
}

impl State {
    /// What the kernel reported about USB power since the last time.
    fn power_warnings(&mut self, changes: &[BridgeChange]) -> Vec<PowerWarning> {
        let mut bridges = self.registry.bridges();
        // The kernel cuts the power, so the affected bridge may be gone already.
        let gone = changes
            .iter()
            .filter(|change| change.kind == ChangeKind::Disconnected);
        bridges.extend(gone.map(|change| change.bridge.clone()));
        let time = sessions::format::timestamp(&jiff::ZonedDateTime::now());
        let mut new = Vec::new();
        for found in self.ports.refresh(&bridges) {
            let last = self.warnings.last().map_or(0, |warning| warning.number);
            let warning = PowerWarning {
                number: last + 1,
                time: time.clone(),
                port: found.port,
                events: found.events,
                bridges: found.bridges,
            };
            self.warnings.push(warning.clone());
            new.push(warning);
        }
        let old = self.warnings.len().saturating_sub(MAX_WARNINGS);
        self.warnings.drain(..old);
        new
    }
}

/// Leaves the hardware in its safe state.
pub struct Stopper(Context);

impl Stopper {
    /// Returns every output to input and takes back every bus.
    pub async fn stop(self) {
        #[cfg(feature = "net-api")]
        self.0.sharing.stop().await;
        let mut clients = lock(&self.0.state).access.clients();
        clients.extend(self.0.network.clients());
        #[cfg(feature = "modbus")]
        clients.extend(self.0.modbus_tcp.clients());
        #[cfg(feature = "ble")]
        clients.extend(self.0.radio.iter().flat_map(crate::ble::Radio::clients));
        #[cfg(feature = "ble-capture")]
        clients.extend(
            self.0
                .traffic
                .iter()
                .filter_map(crate::traffic::Traffic::client),
        );
        for client in clients {
            self.0.leave(&client).await;
        }
    }
}
