// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Connection to the daemon.

use std::time::Duration;

use futures_util::{
    StreamExt,
    future::{Either, select},
};
use serde::de::DeserializeOwned;
use zbus::{
    Connection, DBusError as _, MatchRule, MessageStream, Proxy, connection, proxy,
    proxy::{CacheProperties, Defaults, OwnerChangedStream},
};

use crate::{
    API_VERSION, AdcReading, ApiError, BUS_NAME, Bridge, BridgeChange, BusStatus, CanPort,
    CanStatistics, Capabilities, ErrorCode, ExportedSession, FlashDump, FlashDumpRequest,
    FlashIdentity, FlashProgress, FlashSettings, GpioLine, I2cData, I2cReadRequest, I2cScan,
    I2cTransferRequest, LiveStream, LogicCapture, LogicCaptureRequest, LogicDevice, LogicProgress,
    ModbusData, ModbusRequest, PowerWarning, RecordFilter, SessionFilter, SessionInfo,
    SessionNotes, SessionSummary, SpiData, SpiTransferRequest, UartDetection, UartPort,
    UartSettings, Version, VoltageCheck, bus_path,
};

/// Longer than any operation, whose limits the daemon enforces.
const TIMEOUT: Duration = Duration::from_secs(40);
/// The same for calls that may ask the user to confirm something.
const CONFIRMATION_TIMEOUT: Duration = Duration::from_secs(170);
/// A large memory with a slow clock takes hours.
const DUMP_TIMEOUT: Duration = Duration::from_secs(24 * 60 * 60);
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
    fn get_bus_status(&self) -> zbus::Result<Vec<BusStatus>>;
    fn open_session(&self, name: &str) -> zbus::Result<SessionInfo>;
    fn close_session(&self) -> zbus::Result<Vec<SessionInfo>>;
    fn get_sessions(&self) -> zbus::Result<Vec<SessionInfo>>;
    fn find_sessions(&self, filter: &SessionFilter) -> zbus::Result<Vec<SessionSummary>>;
    fn get_session_metadata(&self, id: &str) -> zbus::Result<String>;
    fn get_session_records(
        &self,
        id: &str,
        after: u64,
        count: u32,
        filter: RecordFilter,
    ) -> zbus::Result<Vec<String>>;
    fn annotate_session(&self, id: &str, name: &str, text: &str) -> zbus::Result<SessionNotes>;
    fn export_session(&self, id: &str, file: zbus::OwnedFd) -> zbus::Result<ExportedSession>;
    fn open_capture(&self, id: &str, name: &str) -> zbus::Result<zbus::OwnedFd>;
    #[zbus(signal)]
    fn bridge_changed(&self, change: BridgeChange) -> zbus::Result<()>;
    #[zbus(signal)]
    fn power_warned(&self, warning: PowerWarning) -> zbus::Result<()>;
}

#[proxy(interface = "eco.interpres.Bus", default_service = "eco.interpres")]
trait Bus {
    fn acquire(&self) -> zbus::Result<()>;
    fn release(&self) -> zbus::Result<()>;
    fn declare_voltage(&self, millivolts: u32) -> zbus::Result<VoltageCheck>;
}

#[proxy(interface = "eco.interpres.I2c", default_service = "eco.interpres")]
trait I2c {
    fn scan(&self) -> zbus::Result<I2cScan>;
    fn read(&self, request: I2cReadRequest) -> zbus::Result<I2cData>;
    fn transfer(&self, request: &I2cTransferRequest) -> zbus::Result<I2cData>;
}

#[proxy(interface = "eco.interpres.Spi", default_service = "eco.interpres")]
trait Spi {
    fn transfer(&self, request: &SpiTransferRequest) -> zbus::Result<SpiData>;
}

#[proxy(interface = "eco.interpres.Flash", default_service = "eco.interpres")]
trait Flash {
    fn identify(&self, settings: &FlashSettings) -> zbus::Result<FlashIdentity>;
    fn dump(&self, request: &FlashDumpRequest) -> zbus::Result<FlashDump>;
    fn get_progress(&self) -> zbus::Result<FlashProgress>;
    fn stop(&self) -> zbus::Result<()>;
}

#[proxy(interface = "eco.interpres.Logic", default_service = "eco.interpres")]
trait Logic {
    fn describe(&self) -> zbus::Result<LogicDevice>;
    fn capture(&self, request: &LogicCaptureRequest) -> zbus::Result<LogicCapture>;
    fn get_progress(&self) -> zbus::Result<LogicProgress>;
    fn stop(&self) -> zbus::Result<()>;
}

#[proxy(interface = "eco.interpres.Gpio", default_service = "eco.interpres")]
trait Gpio {
    fn lines(&self) -> zbus::Result<Vec<GpioLine>>;
    fn get(&self, line: u32) -> zbus::Result<bool>;
    fn set(&self, line: u32, high: bool) -> zbus::Result<()>;
    fn watch_edges(&self, line: u32) -> zbus::Result<()>;
}

#[proxy(interface = "eco.interpres.Adc", default_service = "eco.interpres")]
trait Adc {
    fn read(&self, channel: u32, reference_mv: u32) -> zbus::Result<AdcReading>;
}

#[proxy(interface = "eco.interpres.Uart", default_service = "eco.interpres")]
trait Uart {
    fn monitor(&self, settings: &UartSettings) -> zbus::Result<(UartPort, zbus::OwnedFd)>;
    fn send(&self, data: &[u8]) -> zbus::Result<()>;
    fn detect(&self, speeds: &[u32], seconds: u32) -> zbus::Result<UartDetection>;
}

#[proxy(interface = "eco.interpres.Modbus", default_service = "eco.interpres")]
trait Modbus {
    fn monitor(&self, settings: &UartSettings) -> zbus::Result<(UartPort, zbus::OwnedFd)>;
    fn start_reading(&self, settings: &UartSettings, listen_seconds: u32)
    -> zbus::Result<UartPort>;
    fn read(&self, request: &ModbusRequest) -> zbus::Result<ModbusData>;
}

#[proxy(interface = "eco.interpres.Can", default_service = "eco.interpres")]
trait Can {
    fn monitor(&self, bitrate: u32) -> zbus::Result<(CanPort, zbus::OwnedFd)>;
    fn get_statistics(&self) -> zbus::Result<CanStatistics>;
}

#[proxy(interface = "eco.interpres.Stream", default_service = "eco.interpres")]
trait Stream {
    fn subscribe(&self) -> zbus::Result<zbus::OwnedFd>;
}

/// A connection to a daemon whose API version is known to be compatible.
#[derive(Clone, Debug)]
pub struct Client {
    daemon: DaemonProxy<'static>,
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
        Ok(Self { daemon })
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
        self.on(
            bus,
            CONFIRMATION_TIMEOUT,
            |device: BusProxy<'static>| async move { device.acquire().await },
        )
        .await
    }

    /// Releases a bus of this client.
    ///
    /// # Errors
    ///
    /// Fails if this client does not have the bus.
    pub async fn release(&self, bus: &str) -> Result<(), ApiError> {
        self.on(bus, TIMEOUT, |device: BusProxy<'static>| async move {
            device.release().await
        })
        .await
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
        self.on(bus, TIMEOUT, |device: BusProxy<'static>| async move {
            device.declare_voltage(millivolts).await
        })
        .await
    }

    /// Calls the object of a bus.
    async fn on<P, T, F>(
        &self,
        bus: &str,
        limit: Duration,
        call: impl FnOnce(P) -> F,
    ) -> Result<T, ApiError>
    where
        P: From<Proxy<'static>> + Defaults,
        F: Future<Output = zbus::Result<T>>,
    {
        let connection = self.daemon.inner().connection();
        let answer = async {
            // Creating it asks the daemon nothing.
            let proxy = proxy::Builder::<P>::new(connection)
                .path(bus_path(bus))
                .cache_properties(CacheProperties::No)
                .build()
                .await?;
            Ok(call(proxy).await.map_err(|error| explain(bus, error)))
        };
        limited(limit, answer).await?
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
        self.on(bus, TIMEOUT, |device: I2cProxy<'static>| async move {
            device.scan().await
        })
        .await
    }

    /// Reads from a device on an I2C bus of this client.
    ///
    /// # Errors
    ///
    /// Fails if the bridge cannot do it or the device does not answer.
    pub async fn i2c_read(&self, bus: &str, request: I2cReadRequest) -> Result<I2cData, ApiError> {
        self.on(bus, TIMEOUT, |device: I2cProxy<'static>| async move {
            device.read(request).await
        })
        .await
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
        self.on(
            bus,
            CONFIRMATION_TIMEOUT,
            |device: I2cProxy<'static>| async move { device.transfer(request).await },
        )
        .await
    }

    /// Sends bytes on an SPI bus of this client and receives as many. Any of them may
    /// be a write for the chip, so the voltage must be declared and the user may have
    /// to confirm it.
    ///
    /// # Errors
    ///
    /// Fails if it is not allowed or the bridge cannot do it. It cannot tell if a
    /// chip answered.
    pub async fn spi_transfer(
        &self,
        bus: &str,
        request: &SpiTransferRequest,
    ) -> Result<SpiData, ApiError> {
        self.on(
            bus,
            CONFIRMATION_TIMEOUT,
            |device: SpiProxy<'static>| async move { device.transfer(request).await },
        )
        .await
    }

    /// Asks a flash memory which one it is. It only reads, but it sends signals to the
    /// circuit, so the voltage must be declared and the user may have to confirm it.
    ///
    /// # Errors
    ///
    /// Fails if it is not allowed or no memory answers.
    pub async fn flash_identify(
        &self,
        bus: &str,
        settings: &FlashSettings,
    ) -> Result<FlashIdentity, ApiError> {
        self.on(
            bus,
            CONFIRMATION_TIMEOUT,
            |device: FlashProxy<'static>| async move { device.identify(settings).await },
        )
        .await
    }

    /// Copies a flash memory to the session, and returns when it ends. Meanwhile,
    /// [`Client::flash_progress`] and [`Client::flash_stop`] work.
    ///
    /// # Errors
    ///
    /// Fails if nothing was copied. A copy that ended early is not an error: the result
    /// says how much of it is valid.
    pub async fn flash_dump(
        &self,
        bus: &str,
        request: &FlashDumpRequest,
    ) -> Result<FlashDump, ApiError> {
        self.on(
            bus,
            DUMP_TIMEOUT,
            |device: FlashProxy<'static>| async move { device.dump(request).await },
        )
        .await
    }

    /// How far the copy of a bus is. Everything is 0 if there is none.
    ///
    /// # Errors
    ///
    /// Fails if the bus does not exist.
    pub async fn flash_progress(&self, bus: &str) -> Result<FlashProgress, ApiError> {
        self.on(bus, TIMEOUT, |device: FlashProxy<'static>| async move {
            device.get_progress().await
        })
        .await
    }

    /// Ends the copy of a bus of this client. What was read stays in the session,
    /// marked as partial.
    ///
    /// # Errors
    ///
    /// Fails if this client does not have the bus.
    pub async fn flash_stop(&self, bus: &str) -> Result<(), ApiError> {
        self.on(bus, TIMEOUT, |device: FlashProxy<'static>| async move {
            device.stop().await
        })
        .await
    }

    /// Asks the logic analyzer of a bus of this client what it has. The first time it
    /// receives its firmware, which takes some seconds.
    ///
    /// # Errors
    ///
    /// Fails if it does not answer or the programs that it needs are not installed.
    pub async fn logic_describe(&self, bus: &str) -> Result<LogicDevice, ApiError> {
        self.on(
            bus,
            CONFIRMATION_TIMEOUT,
            |device: LogicProxy<'static>| async move { device.describe().await },
        )
        .await
    }

    /// Captures signals to the session, and returns when it ends. The voltage of the
    /// circuit must be declared. Meanwhile, [`Client::logic_progress`] and
    /// [`Client::logic_stop`] work.
    ///
    /// # Errors
    ///
    /// Fails if nothing was captured. A capture that ended early is not an error: the
    /// result says how many samples it has.
    pub async fn logic_capture(
        &self,
        bus: &str,
        request: &LogicCaptureRequest,
    ) -> Result<LogicCapture, ApiError> {
        self.on(
            bus,
            DUMP_TIMEOUT,
            |device: LogicProxy<'static>| async move { device.capture(request).await },
        )
        .await
    }

    /// How far the capture of a bus is. Everything is 0 if there is none.
    ///
    /// # Errors
    ///
    /// Fails if the bus does not exist.
    pub async fn logic_progress(&self, bus: &str) -> Result<LogicProgress, ApiError> {
        self.on(bus, TIMEOUT, |device: LogicProxy<'static>| async move {
            device.get_progress().await
        })
        .await
    }

    /// Ends the capture of a bus of this client. What was captured stays in the
    /// session, marked as incomplete.
    ///
    /// # Errors
    ///
    /// Fails if this client does not have the bus.
    pub async fn logic_stop(&self, bus: &str) -> Result<(), ApiError> {
        self.on(bus, TIMEOUT, |device: LogicProxy<'static>| async move {
            device.stop().await
        })
        .await
    }

    /// Describes the lines of a GPIO bus of this client.
    ///
    /// # Errors
    ///
    /// Fails if the bridge does not answer.
    pub async fn gpio_lines(&self, bus: &str) -> Result<Vec<GpioLine>, ApiError> {
        self.on(bus, TIMEOUT, |device: GpioProxy<'static>| async move {
            device.lines().await
        })
        .await
    }

    /// Reads a line without changing it. True means high.
    ///
    /// # Errors
    ///
    /// Fails if the pin has another function or the bridge does not answer.
    pub async fn gpio_get(&self, bus: &str, line: u32) -> Result<bool, ApiError> {
        self.on(bus, TIMEOUT, |device: GpioProxy<'static>| async move {
            device.get(line).await
        })
        .await
    }

    /// Makes a line an output. It returns to input when this client releases the
    /// bus or leaves. The user may have to confirm it.
    ///
    /// # Errors
    ///
    /// Fails if it is not allowed or the line does not take the value.
    pub async fn gpio_set(&self, bus: &str, line: u32, high: bool) -> Result<(), ApiError> {
        self.on(
            bus,
            CONFIRMATION_TIMEOUT,
            |device: GpioProxy<'static>| async move { device.set(line, high).await },
        )
        .await
    }

    /// Asks for the edges of a line.
    ///
    /// # Errors
    ///
    /// Fails if the bridge cannot announce them, which is the case of all the
    /// known ones.
    pub async fn gpio_watch_edges(&self, bus: &str, line: u32) -> Result<(), ApiError> {
        self.on(bus, TIMEOUT, |device: GpioProxy<'static>| async move {
            device.watch_edges(line).await
        })
        .await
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
        self.on(bus, TIMEOUT, |device: AdcProxy<'static>| async move {
            device.read(channel, reference).await
        })
        .await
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
        let (port, socket) = self
            .on(bus, TIMEOUT, |device: UartProxy<'static>| async move {
                device.monitor(settings).await
            })
            .await?;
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
        let (port, socket) = self
            .on(bus, TIMEOUT, |device: ModbusProxy<'static>| async move {
                device.monitor(settings).await
            })
            .await?;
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
        self.on(bus, limit, |device: ModbusProxy<'static>| async move {
            device.start_reading(settings, listen_seconds).await
        })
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
        self.on(bus, limit, |device: ModbusProxy<'static>| async move {
            device.read(request).await
        })
        .await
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
        let (port, socket) = self
            .on(bus, TIMEOUT, |device: CanProxy<'static>| async move {
                device.monitor(bitrate).await
            })
            .await?;
        Ok((port, LiveStream::open(socket.into()).await?))
    }

    /// Activity of each identifier since the last capture of a CAN bus started.
    ///
    /// # Errors
    ///
    /// Fails if nobody listened to it.
    pub async fn can_statistics(&self, bus: &str) -> Result<CanStatistics, ApiError> {
        self.on(bus, TIMEOUT, |device: CanProxy<'static>| async move {
            device.get_statistics().await
        })
        .await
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
        self.on(bus, limit, |device: UartProxy<'static>| async move {
            device.detect(speeds, seconds).await
        })
        .await
    }

    /// Sends bytes through a serial port that this client monitors, which may ask
    /// the user to confirm it.
    ///
    /// # Errors
    ///
    /// Fails without a declared voltage or permission, or if the driver does. A
    /// part may have been sent.
    pub async fn uart_send(&self, bus: &str, data: &[u8]) -> Result<(), ApiError> {
        self.on(
            bus,
            CONFIRMATION_TIMEOUT,
            |device: UartProxy<'static>| async move { device.send(data).await },
        )
        .await
    }

    /// Shows what arrives on a bus that some client captures.
    ///
    /// # Errors
    ///
    /// Fails if nothing is being captured or the format is not compatible.
    pub async fn subscribe(&self, bus: &str) -> Result<LiveStream, ApiError> {
        let socket = self
            .on(
                bus,
                CONFIRMATION_TIMEOUT,
                |device: StreamProxy<'static>| async move { device.subscribe().await },
            )
            .await?;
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

    /// Reads `sesion.toml`, which says with what a session was recorded.
    ///
    /// # Errors
    ///
    /// Fails if there is no such session or it is damaged.
    pub async fn session_metadata(&self, id: &str) -> Result<String, ApiError> {
        limited(TIMEOUT, self.daemon.get_session_metadata(id)).await
    }

    /// Reads up to `count` records of a session that follow the number `after`. The
    /// caller chooses the type of a record, which is one JSON object.
    ///
    /// # Errors
    ///
    /// Fails if there is no such session or it is damaged.
    pub async fn session_records<T: DeserializeOwned>(
        &self,
        id: &str,
        after: u64,
        count: u32,
        filter: RecordFilter,
    ) -> Result<Vec<T>, ApiError> {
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

    /// Opens a `.sr` file of a session, only to read it.
    ///
    /// # Errors
    ///
    /// Fails if there is no such session or capture, or if it cannot be read.
    pub async fn open_capture(
        &self,
        id: &str,
        name: &str,
    ) -> Result<std::os::fd::OwnedFd, ApiError> {
        Ok(self.daemon.open_capture(id, name).await?.into())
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

    /// Follows the USB power problems that the kernel reports. The last ones are also
    /// in [`Client::capabilities`].
    ///
    /// # Errors
    ///
    /// Fails if the subscription is not possible.
    pub async fn watch_power(&self) -> Result<PowerWatch, ApiError> {
        Ok(PowerWatch {
            warnings: self.daemon.receive_power_warned().await?,
        })
    }

    /// Follows the state of every bus: who has it, its declared voltage and whether
    /// it is stuck. Call it before [`Client::bus_status`] so that no change is
    /// missed in between.
    ///
    /// # Errors
    ///
    /// Fails if the subscription is not possible.
    pub async fn watch_states(&self) -> Result<StateWatch, ApiError> {
        let connection = self.daemon.inner().connection();
        let rule = MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .sender(BUS_NAME)
            .interface("eco.interpres.Bus")
            .member("StateChanged")
            .build()?;
        let signals = MessageStream::for_match_rule(rule, connection, None).await?;
        Ok(StateWatch { signals })
    }
}

/// USB power problems, as they are reported.
pub struct PowerWatch {
    warnings: PowerWarnedStream,
}

impl PowerWatch {
    /// Waits for the next one.
    ///
    /// # Errors
    ///
    /// Fails if the connection is lost.
    pub async fn next(&mut self) -> Result<PowerWarning, ApiError> {
        let Some(signal) = self.warnings.next().await else {
            return Err(ApiError::new(
                ErrorCode::DaemonUnavailable,
                "The connection with the system bus was lost",
                "Try again.",
            ));
        };
        Ok(signal.args()?.warning)
    }
}

/// Says what a missing object or interface means.
fn explain(bus: &str, error: zbus::Error) -> ApiError {
    let name = match &error {
        zbus::Error::MethodError(name, ..) => name.to_string(),
        zbus::Error::FDO(error) => error.name().to_string(),
        _ => String::new(),
    };
    match name.rsplit('.').next() {
        Some("UnknownObject") => ApiError::new(
            ErrorCode::UnknownBus,
            "There is no such bus",
            "Check the connection, and list the buses with `interpres-cli bridges`.",
        )
        .on_bus(bus),
        Some("UnknownInterface") => ApiError::new(
            ErrorCode::Unsupported,
            "This bus does not have that operation",
            "Use a bus of the right protocol.",
        )
        .on_bus(bus),
        _ => error.into(),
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

/// A subscription to the state of every bus.
pub struct StateWatch {
    signals: MessageStream,
}

impl StateWatch {
    /// Waits for the next change of any bus.
    ///
    /// # Errors
    ///
    /// Fails if the connection to D-Bus is lost.
    pub async fn next(&mut self) -> Result<BusStatus, ApiError> {
        match self.signals.next().await {
            Some(signal) => Ok(signal?.body().deserialize()?),
            None => Err(ApiError::new(
                ErrorCode::DaemonUnavailable,
                "The connection to D-Bus was lost",
                "Check that D-Bus is running.",
            )),
        }
    }
}
