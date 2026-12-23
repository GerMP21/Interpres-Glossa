// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: GPL-3.0-or-later

//! D-Bus objects of the daemon.

mod adc;
#[cfg(feature = "can-listen")]
mod can;
mod gpio;
mod i2c;
#[cfg(feature = "modbus")]
mod modbus;
mod stream;
mod uart;

use std::{
    collections::HashMap,
    fs::File,
    io,
    os::fd::OwnedFd,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use futures_util::StreamExt;
use interpres_api::{
    API_VERSION, ApiError, BUS_NAME, Bridge, BridgeChange, BusStatus, Capabilities, ChangeKind,
    ErrorCode, ExportedSession, FlagState, FlagStatus, OBJECT_PATH, RS232_MV, RS485_MV,
    RecordFilter, SessionFilter, SessionInfo, SessionNotes, SessionSummary, Version, VoltageCheck,
};
use tokio::time::MissedTickBehavior;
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
    access::{Access, Client, unknown},
    authorization::{Authorizer, READ, WritePermit},
    bridges::{self, Protocol},
    devices::Node,
    discovery::Registry,
    failures, gpio as gpio_engine,
    hardware::{Adapters, Hardware},
    live::Captures,
    operations::Operator,
    sessions::{self, Recorder, format::Request, index::Index},
    worker::Worker,
};

/// How often reads are sent to the disk.
const SYNC_INTERVAL: Duration = Duration::from_secs(1);
/// Most characters of what the user adds to a session.
const MAX_NAME: usize = 200;
const MAX_NOTES: usize = 20_000;
/// Voltages that a circuit can be declared to have.
const VOLTAGES_MV: [u32; 2] = [3300, 5000];

/// What the daemon knows about its hardware and who uses it.
struct State {
    registry: Registry,
    access: Access,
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
}

/// A bus that its client may operate now.
struct Device<D> {
    worker: Arc<Worker<D>>,
    bridge: &'static bridges::Bridge,
    /// What will be recorded, without the operation.
    request: Request,
}

impl Context {
    /// Returns to input what a client left as output on a bus.
    async fn free_outputs(&self, bus: &str, client: &str) -> Result<(), ApiError> {
        let found = {
            let mut state = lock(&self.state);
            if !state.access.operated_by(client).iter().any(|b| b == bus) {
                return Ok(());
            }
            let label = state.access.status(bus).client;
            let start = |_: &Node| Err(std::io::Error::other("it was not operated"));
            let node = state.registry.node(bus);
            if node.is_none_or(|node| node.protocol() != Protocol::Gpio) {
                return Ok(());
            }
            let found = state
                .access
                .worker::<Box<dyn gpio_engine::Adapter>>(bus, client, start)?;
            (found, label)
        };
        let ((worker, node), label) = found;
        let request = Request {
            client: label,
            bus: bus.into(),
            bridge: bus.split('/').next().unwrap_or_default().into(),
            operation: "gpio.release".into(),
            ..Request::default()
        };
        self.operator
            .make_safe(&worker, node.bridge(), gpio_engine::LIMIT, request, |a| {
                gpio_engine::release_all(&mut **a)
            })
            .await
            .map(|_| ())
    }

    /// Takes everything back from a client that left.
    async fn leave(&self, client: &str) {
        self.authorizer.forget(client);
        let buses = lock(&self.state).access.buses_of(client);
        for bus in buses {
            self.captures.stop(&bus).await;
            if let Err(error) = self.free_outputs(&bus, client).await {
                eprintln!("interpres: {bus} may still have outputs: {error}");
            }
        }
        lock(&self.state).access.release_client(client);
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
            .permit(connection, header, &label, bus, voltage, session)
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

    /// Versions, available buses and the state of every flag.
    fn get_capabilities(&self) -> Capabilities {
        let bridges = lock(&self.context.state).registry.bridges();
        Capabilities {
            api_version: API_VERSION,
            program_version: env!("CARGO_PKG_VERSION").into(),
            buses: bridges
                .into_iter()
                .flat_map(|bridge| bridge.buses)
                .collect(),
            flags: self.flags.clone(),
        }
    }

    /// Connected bridges with their buses and limits.
    fn get_bridges(&self) -> Vec<Bridge> {
        lock(&self.context.state).registry.bridges()
    }

    /// Gives a bus to the caller until it releases it or leaves.
    async fn acquire_bus(
        &self,
        bus: &str,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
    ) -> Result<(), ApiError> {
        self.context.may_read(connection, &header).await?;
        let sender = sender(&header)?;
        let dbus = DBusProxy::new(connection).await?;
        let client = Client {
            name: sender.to_string(),
            label: describe(&dbus, sender).await,
        };
        {
            let mut state = lock(&self.context.state);
            let State { registry, access } = &mut *state;
            access.acquire(registry, bus, client)?;
        }
        // It may have left before the bus was its own, when there was nothing to
        // release yet.
        let name = BusName::from(sender.to_owned());
        if !dbus.name_has_owner(name).await.unwrap_or(false) {
            lock(&self.context.state)
                .access
                .release_client(sender.as_str());
        }
        Ok(())
    }

    /// Takes the bus back from the caller.
    async fn release_bus(
        &self,
        bus: &str,
        #[zbus(header)] header: Header<'_>,
    ) -> Result<(), ApiError> {
        let client = sender(&header)?.as_str();
        let owned = lock(&self.context.state).access.buses_of(client);
        if owned.iter().any(|owned| owned == bus) {
            self.context.captures.stop(bus).await;
        }
        let freed = self.context.free_outputs(bus, client).await;
        lock(&self.context.state).access.release(bus, client)?;
        freed
    }

    /// Declares the voltage of the circuit, in millivolts, until the caller
    /// releases the bus. Writes need it.
    async fn declare_voltage(
        &self,
        bus: &str,
        millivolts: u32,
        #[zbus(header)] header: Header<'_>,
    ) -> Result<VoltageCheck, ApiError> {
        let serial = lock(&self.context.state)
            .registry
            .node(bus)
            .is_some_and(|node| node.protocol() == Protocol::Uart);
        if !VOLTAGES_MV.contains(&millivolts)
            && !(serial && [RS232_MV, RS485_MV].contains(&millivolts))
        {
            let message = "The voltage must be 3.3 V or 5 V";
            return Err(failures::unsupported(bus, message));
        }
        let client = sender(&header)?.as_str();
        let node = lock(&self.context.state)
            .access
            .declare_voltage(bus, client, millivolts)?;
        let measure = Arc::clone(&self.context.adapters.target_voltage);
        let measured = tokio::task::spawn_blocking(move || measure(&node)).await;
        let measured_mv = measured.ok().flatten();
        let warning = match measured_mv {
            Some(measured) if measured.abs_diff(millivolts) > millivolts / 10 => format!(
                "{} V was declared, but the bridge measures {:.2} V. Check the circuit before \
                 writing.",
                f64::from(millivolts) / 1000.0,
                f64::from(measured) / 1000.0
            ),
            _ => String::new(),
        };
        Ok(VoltageCheck {
            declared_mv: millivolts,
            measured_mv: measured_mv.unwrap_or_default(),
            warning,
        })
    }

    /// State of every connected bus.
    fn get_bus_status(&self) -> Vec<BusStatus> {
        let state = lock(&self.context.state);
        let bridges = state.registry.bridges();
        bridges
            .iter()
            .flat_map(|bridge| &bridge.buses)
            .map(|bus| state.access.status(&bus.id))
            .collect()
    }

    /// Opens a session with a name.
    async fn open_session(
        &self,
        name: String,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
    ) -> Result<SessionInfo, ApiError> {
        self.context.may_read(connection, &header).await?;
        let result = self.context.operator.recorder(move |r| r.open(&name)).await;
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

    /// A bridge was connected, disconnected or changed its buses.
    #[zbus(signal)]
    async fn bridge_changed(emitter: &SignalEmitter<'_>, change: BridgeChange) -> zbus::Result<()>;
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
        #[cfg(feature = "can-listen")]
        let can_enabled = is_on("can_listen");
        #[cfg(feature = "modbus")]
        let modbus_enabled = is_on("modbus_read");
        let mut registry = Registry::new(&hardware.sysfs);
        if enabled {
            registry.refresh();
        }
        let state = Arc::new(Mutex::new(State {
            registry,
            access: Access::default(),
        }));
        let index = Index::new(operator.recorder_now(|r| Ok(r.root().to_owned()))?);
        let context = Context {
            state,
            operator,
            adapters: hardware.adapters.clone(),
            authorizer: Authorizer::default(),
            captures: Captures::default(),
        };
        let daemon = Daemon {
            flags,
            context: context.clone(),
            index: Arc::new(Mutex::new(index)),
        };
        #[cfg(feature = "can-listen")]
        let builder = builder.serve_at(OBJECT_PATH, can::Can::new(context.clone(), can_enabled));
        #[cfg(feature = "modbus")]
        let modbus = modbus::Modbus::new(context.clone(), modbus_enabled);
        #[cfg(feature = "modbus")]
        let builder = builder.serve_at(OBJECT_PATH, modbus);
        let connection = builder
            .serve_at(OBJECT_PATH, daemon)
            .serve_at(OBJECT_PATH, i2c::I2c(context.clone()))
            .serve_at(OBJECT_PATH, gpio::Gpio(context.clone()))
            .serve_at(OBJECT_PATH, adc::Adc(context.clone()))
            .serve_at(OBJECT_PATH, stream::Stream(context.clone()))
            .serve_at(OBJECT_PATH, uart::Uart::new(context.clone()))
            .build()
            .await?;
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

    /// Announces hardware changes until something essential fails.
    ///
    /// # Errors
    ///
    /// Always ends with the reason why the daemon cannot continue.
    pub async fn run(mut self) -> Result<(), String> {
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
                () = self.connection.closed() => {
                    return Err("lost the connection to the system bus".into());
                }
                notice = notice => if notice.is_none() {
                    return Err("device changes are no longer announced".into());
                },
            }
            let (changes, lost) = {
                let mut state = lock(&self.context.state);
                let changes = state.registry.refresh();
                let gone: Vec<_> = changes
                    .iter()
                    .filter(|change| change.kind == ChangeKind::Disconnected)
                    .flat_map(|change| &change.bridge.buses)
                    .map(|bus| bus.id.as_str())
                    .collect();
                let State { registry, access } = &mut *state;
                let lost = access.forget_missing(registry, &gone);
                (changes, lost)
            };
            for bus in &lost {
                self.context.captures.stop(bus).await;
            }
            for bus in lost.into_iter().filter(|bus| bus.ends_with("/gpio")) {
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

/// Leaves the hardware in its safe state.
pub struct Stopper(Context);

impl Stopper {
    /// Returns every output to input and takes back every bus.
    pub async fn stop(self) {
        let clients = lock(&self.0.state).access.clients();
        for client in clients {
            self.0.leave(&client).await;
        }
    }
}
