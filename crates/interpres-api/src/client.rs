// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: GPL-3.0-or-later

//! Connection to the daemon.

use std::time::Duration;

use futures_util::{
    StreamExt,
    future::{Either, select},
};
use zbus::{Connection, connection, proxy, proxy::OwnerChangedStream};

use crate::{
    API_VERSION, AdcReading, ApiError, Bridge, BridgeChange, BusStatus, CanPort, CanStatistics,
    Capabilities, ErrorCode, ExportedSession, GpioLine, I2cData, I2cReadRequest, I2cScan,
    I2cTransferRequest, LiveStream, ModbusData, ModbusRequest, RecordFilter, SessionFilter,
    SessionInfo, SessionNotes, SessionSummary, UartDetection, UartPort, UartSettings, Version,
    VoltageCheck, session::Line,
};

/// Longer than any operation, whose limits the daemon enforces.
const TIMEOUT: Duration = Duration::from_secs(40);
/// The same for calls that may ask the user to confirm something.
const CONFIRMATION_TIMEOUT: Duration = Duration::from_secs(170);
/// A session can have many hours of traffic.
const EXPORT_TIMEOUT: Duration = Duration::from_secs(60 * 60);

#[proxy(
    interface = "eco.interpres.Daemon",
    default_service = "eco.interpres",
    default_path = "/eco/interpres"
)]
trait Daemon {
    fn get_api_version(&self) -> zbus::Result<Version>;
    fn get_capabilities(&self) -> zbus::Result<Capabilities>;
    fn get_bridges(&self) -> zbus::Result<Vec<Bridge>>;
    fn acquire_bus(&self, bus: &str) -> zbus::Result<()>;
    fn release_bus(&self, bus: &str) -> zbus::Result<()>;
    fn declare_voltage(&self, bus: &str, millivolts: u32) -> zbus::Result<VoltageCheck>;
    fn get_bus_status(&self) -> zbus::Result<Vec<BusStatus>>;
    fn open_session(&self, name: &str) -> zbus::Result<SessionInfo>;
    fn close_session(&self) -> zbus::Result<Vec<SessionInfo>>;
    fn get_sessions(&self) -> zbus::Result<Vec<SessionInfo>>;
    fn find_sessions(&self, filter: &SessionFilter) -> zbus::Result<Vec<SessionSummary>>;
    fn get_session_records(
        &self,
        id: &str,
        after: u64,
        count: u32,
        filter: RecordFilter,
    ) -> zbus::Result<Vec<String>>;
    fn annotate_session(&self, id: &str, name: &str, text: &str) -> zbus::Result<SessionNotes>;
    fn export_session(&self, id: &str, file: zbus::OwnedFd) -> zbus::Result<ExportedSession>;
    #[zbus(signal)]
    fn bridge_changed(&self, change: BridgeChange) -> zbus::Result<()>;
}

#[proxy(
    interface = "eco.interpres.I2c",
    default_service = "eco.interpres",
    default_path = "/eco/interpres"
)]
trait I2c {
    fn scan(&self, bus: &str) -> zbus::Result<I2cScan>;
    fn read(&self, bus: &str, request: I2cReadRequest) -> zbus::Result<I2cData>;
    fn transfer(&self, bus: &str, request: &I2cTransferRequest) -> zbus::Result<I2cData>;
}

#[proxy(
    interface = "eco.interpres.Gpio",
    default_service = "eco.interpres",
    default_path = "/eco/interpres"
)]
trait Gpio {
    fn lines(&self, bus: &str) -> zbus::Result<Vec<GpioLine>>;
    fn get(&self, bus: &str, line: u32) -> zbus::Result<bool>;
    fn set(&self, bus: &str, line: u32, high: bool) -> zbus::Result<()>;
    fn watch_edges(&self, bus: &str, line: u32) -> zbus::Result<()>;
}

#[proxy(
    interface = "eco.interpres.Adc",
    default_service = "eco.interpres",
    default_path = "/eco/interpres"
)]
trait Adc {
    fn read(&self, bus: &str, channel: u32, reference_mv: u32) -> zbus::Result<AdcReading>;
}

#[proxy(
    interface = "eco.interpres.Uart",
    default_service = "eco.interpres",
    default_path = "/eco/interpres"
)]
trait Uart {
    fn monitor(
        &self,
        bus: &str,
        settings: &UartSettings,
    ) -> zbus::Result<(UartPort, zbus::OwnedFd)>;
    fn send(&self, bus: &str, data: &[u8]) -> zbus::Result<()>;
    fn detect(&self, bus: &str, speeds: &[u32], seconds: u32) -> zbus::Result<UartDetection>;
}

#[proxy(
    interface = "eco.interpres.Modbus",
    default_service = "eco.interpres",
    default_path = "/eco/interpres"
)]
trait Modbus {
    fn monitor(
        &self,
        bus: &str,
        settings: &UartSettings,
    ) -> zbus::Result<(UartPort, zbus::OwnedFd)>;
    fn start_reading(
        &self,
        bus: &str,
        settings: &UartSettings,
        listen_seconds: u32,
    ) -> zbus::Result<UartPort>;
    fn read(&self, bus: &str, request: &ModbusRequest) -> zbus::Result<ModbusData>;
}

#[proxy(
    interface = "eco.interpres.Can",
    default_service = "eco.interpres",
    default_path = "/eco/interpres"
)]
trait Can {
    fn monitor(&self, bus: &str, bitrate: u32) -> zbus::Result<(CanPort, zbus::OwnedFd)>;
    fn get_statistics(&self, bus: &str) -> zbus::Result<CanStatistics>;
}

#[proxy(
    interface = "eco.interpres.Stream",
    default_service = "eco.interpres",
    default_path = "/eco/interpres"
)]
trait Stream {
    fn subscribe(&self, bus: &str) -> zbus::Result<zbus::OwnedFd>;
}

/// A connection to a daemon whose API version is known to be compatible.
#[derive(Clone, Debug)]
pub struct Client {
    daemon: DaemonProxy<'static>,
    i2c: I2cProxy<'static>,
    gpio: GpioProxy<'static>,
    adc: AdcProxy<'static>,
    stream: StreamProxy<'static>,
    uart: UartProxy<'static>,
    modbus: ModbusProxy<'static>,
    can: CanProxy<'static>,
}

impl Client {
    /// Connects through the system bus and checks the daemon's API version.
    ///
    /// # Errors
    ///
    /// Fails if the bus or the daemon cannot be reached, or if the daemon uses
    /// another major API version. In that case nothing else is requested.
    pub async fn connect() -> Result<Self, ApiError> {
        let connection = connection::Builder::system()
            .build()
            .await
            .map_err(|error| {
                ApiError::new(
                    ErrorCode::DaemonUnavailable,
                    format!("Could not connect to the D-Bus system bus: {error}"),
                    "Check that D-Bus is running.",
                )
            })?;
        Self::with_connection(&connection).await
    }

    /// Like [`Client::connect`], over an existing connection.
    ///
    /// # Errors
    ///
    /// The same as [`Client::connect`].
    pub async fn with_connection(connection: &Connection) -> Result<Self, ApiError> {
        let daemon = DaemonProxy::new(connection).await?;
        // The version has its own method so it can always be decoded.
        let version = limited(TIMEOUT, daemon.get_api_version()).await?;
        if !API_VERSION.is_compatible_with(version) {
            return Err(ApiError::new(
                ErrorCode::IncompatibleVersion,
                format!("This client uses API {API_VERSION} but the daemon offers API {version}"),
                "Install the same version of the client and the daemon.",
            ));
        }
        let i2c = I2cProxy::new(connection).await?;
        Ok(Self {
            daemon,
            i2c,
            gpio: GpioProxy::new(connection).await?,
            adc: AdcProxy::new(connection).await?,
            stream: StreamProxy::new(connection).await?,
            uart: UartProxy::new(connection).await?,
            modbus: ModbusProxy::new(connection).await?,
            can: CanProxy::new(connection).await?,
        })
    }

    /// Asks for the daemon's versions, buses and flags.
    ///
    /// # Errors
    ///
    /// Fails if the daemon does not answer.
    pub async fn capabilities(&self) -> Result<Capabilities, ApiError> {
        limited(TIMEOUT, self.daemon.get_capabilities()).await
    }

    /// Asks for the connected bridges.
    ///
    /// # Errors
    ///
    /// Fails if the daemon does not answer.
    pub async fn bridges(&self) -> Result<Vec<Bridge>, ApiError> {
        limited(TIMEOUT, self.daemon.get_bridges()).await
    }

    /// Takes a bus, so that no other client can operate it. It is released when
    /// this client's connection closes.
    ///
    /// # Errors
    ///
    /// Fails if the bus does not exist, is in use or is stuck.
    pub async fn acquire(&self, bus: &str) -> Result<(), ApiError> {
        limited(CONFIRMATION_TIMEOUT, self.daemon.acquire_bus(bus)).await
    }

    /// Releases a bus of this client.
    ///
    /// # Errors
    ///
    /// Fails if this client does not have the bus.
    pub async fn release(&self, bus: &str) -> Result<(), ApiError> {
        limited(TIMEOUT, self.daemon.release_bus(bus)).await
    }

    /// Declares the voltage of the circuit connected to a bus of this client,
    /// which writes need: 3300 or 5000 millivolts.
    ///
    /// # Errors
    ///
    /// Fails if this client does not have the bus or the value is another one.
    pub async fn declare_voltage(
        &self,
        bus: &str,
        millivolts: u32,
    ) -> Result<VoltageCheck, ApiError> {
        limited(TIMEOUT, self.daemon.declare_voltage(bus, millivolts)).await
    }

    /// This client's name on D-Bus, which identifies it for polkit.
    #[must_use]
    pub fn name(&self) -> String {
        let connection = self.daemon.inner().connection();
        connection
            .unique_name()
            .map(ToString::to_string)
            .unwrap_or_default()
    }

    /// Asks for the state of every connected bus.
    ///
    /// # Errors
    ///
    /// Fails if the daemon does not answer.
    pub async fn bus_status(&self) -> Result<Vec<BusStatus>, ApiError> {
        limited(TIMEOUT, self.daemon.get_bus_status()).await
    }

    /// Looks for devices on an I2C bus of this client.
    ///
    /// # Errors
    ///
    /// Fails if the bus does not work.
    pub async fn i2c_scan(&self, bus: &str) -> Result<I2cScan, ApiError> {
        limited(TIMEOUT, self.i2c.scan(bus)).await
    }

    /// Reads from a device on an I2C bus of this client.
    ///
    /// # Errors
    ///
    /// Fails if the bridge cannot do it or the device does not answer.
    pub async fn i2c_read(&self, bus: &str, request: I2cReadRequest) -> Result<I2cData, ApiError> {
        limited(TIMEOUT, self.i2c.read(bus, request)).await
    }

    /// Sends messages to a device on an I2C bus of this client. If any of them
    /// writes, the voltage must be declared and the user may have to confirm it.
    ///
    /// # Errors
    ///
    /// Fails if it is not allowed, the bridge cannot do it or the device does not
    /// answer. The error says if the outcome is unknown.
    pub async fn i2c_transfer(
        &self,
        bus: &str,
        request: &I2cTransferRequest,
    ) -> Result<I2cData, ApiError> {
        limited(CONFIRMATION_TIMEOUT, self.i2c.transfer(bus, request)).await
    }

    /// Describes the lines of a GPIO bus of this client.
    ///
    /// # Errors
    ///
    /// Fails if the bridge does not answer.
    pub async fn gpio_lines(&self, bus: &str) -> Result<Vec<GpioLine>, ApiError> {
        limited(TIMEOUT, self.gpio.lines(bus)).await
    }

    /// Reads a line without changing it. True means high.
    ///
    /// # Errors
    ///
    /// Fails if the pin has another function or the bridge does not answer.
    pub async fn gpio_get(&self, bus: &str, line: u32) -> Result<bool, ApiError> {
        limited(TIMEOUT, self.gpio.get(bus, line)).await
    }

    /// Makes a line an output. It returns to input when this client releases the
    /// bus or leaves. The user may have to confirm it.
    ///
    /// # Errors
    ///
    /// Fails if it is not allowed or the line does not take the value.
    pub async fn gpio_set(&self, bus: &str, line: u32, high: bool) -> Result<(), ApiError> {
        limited(CONFIRMATION_TIMEOUT, self.gpio.set(bus, line, high)).await
    }

    /// Asks for the edges of a line.
    ///
    /// # Errors
    ///
    /// Fails if the bridge cannot announce them, which is the case of all the
    /// known ones.
    pub async fn gpio_watch_edges(&self, bus: &str, line: u32) -> Result<(), ApiError> {
        limited(TIMEOUT, self.gpio.watch_edges(bus, line)).await
    }

    /// Reads an analog channel. `reference_mv` is what the user declares, if the
    /// bridge does not report it.
    ///
    /// # Errors
    ///
    /// Fails if there is no such channel or the bridge does not answer.
    pub async fn adc_read(
        &self,
        bus: &str,
        channel: u32,
        reference_mv: Option<u32>,
    ) -> Result<AdcReading, ApiError> {
        let reference = reference_mv.unwrap_or_default();
        limited(TIMEOUT, self.adc.read(bus, channel, reference)).await
    }

    /// Opens an acquired serial port and gives what arrives from the first byte,
    /// until the bus is released. Nothing is sent.
    ///
    /// # Errors
    ///
    /// Fails if the driver does not accept the settings.
    pub async fn uart_monitor(
        &self,
        bus: &str,
        settings: &UartSettings,
    ) -> Result<(UartPort, LiveStream), ApiError> {
        let (port, socket) = limited(TIMEOUT, self.uart.monitor(bus, settings)).await?;
        Ok((port, LiveStream::open(socket.into()).await?))
    }

    /// Listens to an acquired serial port until it is released, for Modbus. The
    /// port cannot send.
    ///
    /// # Errors
    ///
    /// Fails if Modbus is disabled or the driver does not accept the settings.
    pub async fn modbus_monitor(
        &self,
        bus: &str,
        settings: &UartSettings,
    ) -> Result<(UartPort, LiveStream), ApiError> {
        let (port, socket) = limited(TIMEOUT, self.modbus.monitor(bus, settings)).await?;
        Ok((port, LiveStream::open(socket.into()).await?))
    }

    /// Prepares an acquired serial port to read from Modbus devices, which sends
    /// requests. It listens for some seconds first, and then the user must confirm.
    ///
    /// # Errors
    ///
    /// Fails if something else speaks on the network or the user does not confirm.
    pub async fn modbus_start_reading(
        &self,
        bus: &str,
        settings: &UartSettings,
        listen_seconds: u32,
    ) -> Result<UartPort, ApiError> {
        let limit = CONFIRMATION_TIMEOUT + Duration::from_secs(listen_seconds.into());
        limited(
            limit,
            self.modbus.start_reading(bus, settings, listen_seconds),
        )
        .await
    }

    /// Reads coils or registers from a Modbus device. The request is sent once.
    ///
    /// # Errors
    ///
    /// Fails if the port is not ready, if something else spoke, or without a valid
    /// answer.
    pub async fn modbus_read(
        &self,
        bus: &str,
        request: &ModbusRequest,
    ) -> Result<ModbusData, ApiError> {
        let limit = TIMEOUT + Duration::from_millis(request.wait_ms.into()) * 2;
        limited(limit, self.modbus.read(bus, request)).await
    }

    /// Listens to an acquired CAN bus until it is released. Nothing can be sent.
    ///
    /// # Errors
    ///
    /// Fails if it is disabled, or if the adapter does not confirm its listen-only
    /// mode or does not have the speed.
    pub async fn can_monitor(
        &self,
        bus: &str,
        bitrate: u32,
    ) -> Result<(CanPort, LiveStream), ApiError> {
        let (port, socket) = limited(TIMEOUT, self.can.monitor(bus, bitrate)).await?;
        Ok((port, LiveStream::open(socket.into()).await?))
    }

    /// Activity of each identifier since the last capture of a CAN bus started.
    ///
    /// # Errors
    ///
    /// Fails if nobody listened to it.
    pub async fn can_statistics(&self, bus: &str) -> Result<CanStatistics, ApiError> {
        limited(TIMEOUT, self.can.get_statistics(bus)).await
    }

    /// Listens on an acquired serial port at several speeds, or at the usual ones
    /// if there are none. Nothing is sent.
    ///
    /// # Errors
    ///
    /// Fails if the port is already monitored or cannot be used.
    pub async fn uart_detect(
        &self,
        bus: &str,
        speeds: &[u32],
        seconds: u32,
    ) -> Result<UartDetection, ApiError> {
        let limit = TIMEOUT + Duration::from_secs(seconds.into());
        limited(limit, self.uart.detect(bus, speeds, seconds)).await
    }

    /// Sends bytes through a serial port that this client monitors, which may ask
    /// the user to confirm it.
    ///
    /// # Errors
    ///
    /// Fails without a declared voltage or permission, or if the driver does. A
    /// part may have been sent.
    pub async fn uart_send(&self, bus: &str, data: &[u8]) -> Result<(), ApiError> {
        limited(CONFIRMATION_TIMEOUT, self.uart.send(bus, data)).await
    }

    /// Shows what arrives on a bus that some client captures.
    ///
    /// # Errors
    ///
    /// Fails if nothing is being captured or the format is not compatible.
    pub async fn subscribe(&self, bus: &str) -> Result<LiveStream, ApiError> {
        let socket = limited(CONFIRMATION_TIMEOUT, self.stream.subscribe(bus)).await?;
        LiveStream::open(socket.into()).await
    }

    /// Opens a session with a name, which records everything from now on.
    ///
    /// # Errors
    ///
    /// Fails if another one with a name is open.
    pub async fn open_session(&self, name: &str) -> Result<SessionInfo, ApiError> {
        limited(CONFIRMATION_TIMEOUT, self.daemon.open_session(name)).await
    }

    /// Closes the current session, if any.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be completed on the disk.
    pub async fn close_session(&self) -> Result<Option<SessionInfo>, ApiError> {
        limited(CONFIRMATION_TIMEOUT, self.daemon.close_session())
            .await
            .map(|mut closed| closed.pop())
    }

    /// Asks for every session, from the newest.
    ///
    /// # Errors
    ///
    /// Fails if the daemon does not answer.
    pub async fn sessions(&self) -> Result<Vec<SessionInfo>, ApiError> {
        limited(TIMEOUT, self.daemon.get_sessions()).await
    }

    /// Looks for sessions, from the newest.
    ///
    /// # Errors
    ///
    /// Fails if a day is not valid or the daemon does.
    pub async fn find_sessions(
        &self,
        filter: &SessionFilter,
    ) -> Result<Vec<SessionSummary>, ApiError> {
        limited(EXPORT_TIMEOUT, self.daemon.find_sessions(filter)).await
    }

    /// Reads up to `count` records of a session that follow the number `after`.
    ///
    /// # Errors
    ///
    /// Fails if there is no such session or it is damaged.
    pub async fn session_records(
        &self,
        id: &str,
        after: u64,
        count: u32,
        filter: RecordFilter,
    ) -> Result<Vec<Line>, ApiError> {
        let records = self.daemon.get_session_records(id, after, count, filter);
        let records = limited(EXPORT_TIMEOUT, records).await?;
        let read = |text: &String| serde_json::from_str(text);
        let lines: Result<_, _> = records.iter().map(read).collect();
        lines.map_err(|error| {
            let message = format!("A record cannot be understood: {error}");
            let action = "Use the same version of both programs.";
            ApiError::new(ErrorCode::Internal, message, action)
        })
    }

    /// Changes the name and the notes that the user adds to a session. What was
    /// recorded stays as it is.
    ///
    /// # Errors
    ///
    /// Fails if there is no such session or it cannot be stored.
    pub async fn annotate_session(
        &self,
        id: &str,
        name: &str,
        text: &str,
    ) -> Result<SessionNotes, ApiError> {
        let annotated = self.daemon.annotate_session(id, name, text);
        limited(CONFIRMATION_TIMEOUT, annotated).await
    }

    /// Writes a finished session to an empty file, as a `tar.zst` package.
    ///
    /// # Errors
    ///
    /// Fails if the session is open or does not exist, or if the file cannot be
    /// written. In that case the file is not complete.
    pub async fn export_session(
        &self,
        id: &str,
        file: std::os::fd::OwnedFd,
    ) -> Result<ExportedSession, ApiError> {
        limited(EXPORT_TIMEOUT, self.daemon.export_session(id, file.into())).await
    }

    /// Follows the changes in the connected bridges. Call it before
    /// [`Client::bridges`] so that no change is missed in between.
    ///
    /// # Errors
    ///
    /// Fails if the subscription is not possible.
    pub async fn watch(&self) -> Result<Watch, ApiError> {
        Ok(Watch {
            owner: self.daemon.inner().receive_owner_changed().await?,
            changes: self.daemon.receive_bridge_changed().await?,
        })
    }
}

/// Waits for an answer, but not forever.
async fn limited<T>(
    limit: Duration,
    call: impl Future<Output = zbus::Result<T>>,
) -> Result<T, ApiError> {
    match tokio::time::timeout(limit, call).await {
        Ok(answer) => Ok(answer?),
        Err(_) => Err(ApiError::new(
            ErrorCode::DaemonUnavailable,
            format!(
                "The daemon did not answer in {} s, so the outcome is unknown",
                limit.as_secs()
            ),
            "Check its state with `systemctl status interpres`.",
        )),
    }
}

/// A subscription to the changes in the connected bridges.
pub struct Watch {
    owner: OwnerChangedStream<'static>,
    changes: BridgeChangedStream,
}

impl Watch {
    /// Waits for the next change.
    ///
    /// # Errors
    ///
    /// Fails if the daemon stops or restarts, because changes may have been missed.
    pub async fn next(&mut self) -> Result<BridgeChange, ApiError> {
        if let Either::Left((Some(signal), _)) =
            select(self.changes.next(), self.owner.next()).await
        {
            return Ok(signal.args()?.change);
        }
        Err(ApiError::new(
            ErrorCode::DaemonUnavailable,
            "The Interpres daemon stopped",
            "Start it with `sudo systemctl start interpres` and try again.",
        ))
    }
}
