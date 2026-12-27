// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The `eco.interpres.Modbus` interface. Listening opens the port without
//! permission to write. Reading sends requests, and nothing here can write.

use std::{
    io,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use interpres_client::{ApiError, ErrorCode, ModbusData, ModbusRequest, UartPort, UartSettings};
use interpres_decoders::modbus::{Data, ReadFunction, ReadRequest};
use serde_json::json;
use zbus::{Connection, OwnedFd, interface, message::Header};

use super::{Context, uart};
use crate::{
    authorization::RequestPermission,
    failures,
    modbus::{self, MAX_LISTENING, MIN_LISTENING, Watch, Watched},
    sessions::format::{Request, hex},
    uart::{self as engine, Port, Started},
};

/// A port that is ready to ask.
struct Reading {
    watch: Arc<Watch>,
    permission: RequestPermission,
    baud: u32,
}

pub struct Modbus {
    context: Context,
    bus: String,
    enabled: bool,
    /// An old one is useless, since its watch ended with its port.
    reading: Mutex<Option<Arc<Reading>>>,
}

fn internal(error: &impl std::fmt::Display) -> ApiError {
    let action = "Report it with the daemon's log.";
    ApiError::new(
        ErrorCode::Internal,
        format!("Listening failed: {error}"),
        action,
    )
}

impl Modbus {
    pub fn new(context: Context, bus: String, enabled: bool) -> Self {
        Self {
            context,
            bus,
            enabled,
            reading: Mutex::default(),
        }
    }

    fn check(&self, bus: &str) -> Result<(), ApiError> {
        check(self.enabled, bus)
    }

    fn reading(&self) -> MutexGuard<'_, Option<Arc<Reading>>> {
        self.reading.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Opens a port and watches everything that arrives.
    async fn watched(
        &self,
        bus: &str,
        header: &Header<'_>,
        operation: &str,
        settings: UartSettings,
        open: impl FnOnce(&mut Port, &UartSettings) -> io::Result<Started> + Send + 'static,
    ) -> Result<(UartPort, Arc<Watch>), ApiError> {
        let watch = Arc::new(Watch::default());
        let feed = |reception| Watched::new(reception, Arc::clone(&watch));
        // Clients can ask for the live data with `Subscribe`.
        let (port, _) =
            uart::capture(&self.context, bus, header, operation, settings, open, feed).await?;
        Ok((port, watch))
    }
}

/// Refuses everything while the flag is off.
pub fn check(enabled: bool, bus: &str) -> Result<(), ApiError> {
    if enabled {
        return Ok(());
    }
    let mut error = failures::unsupported(bus, "Modbus is disabled");
    error.action =
        "Set `modbus_read = true` in `/etc/interpres/flags.toml` and restart the service.".into();
    Err(error)
}

#[interface(name = "eco.interpres.Modbus")]
impl Modbus {
    /// Listens to a serial port that the caller acquired, until it releases it. The
    /// port cannot send. Returns the same as the method of `eco.interpres.Uart`.
    async fn monitor(
        &self,
        settings: UartSettings,
        #[zbus(header)] header: Header<'_>,
    ) -> Result<(UartPort, OwnedFd), ApiError> {
        let bus = self.bus.as_str();
        self.check(bus)?;
        let open = |port: &mut Port, settings: &UartSettings| port.open_to_listen(settings);
        uart::capture(
            &self.context,
            bus,
            &header,
            "modbus.monitor",
            settings,
            open,
            |all| all,
        )
        .await
    }

    /// Prepares a serial port that the caller acquired to read from devices, which
    /// sends requests. First it listens for `listen_seconds`, at least 10, without
    /// permission to write. It fails if anything arrives, since only one master may
    /// speak. Then it asks the user for confirmation. Everything that arrives is
    /// recorded until the caller releases the port.
    async fn start_reading(
        &self,
        settings: UartSettings,
        listen_seconds: u32,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
    ) -> Result<UartPort, ApiError> {
        let bus = self.bus.as_str();
        self.check(bus)?;
        if !(MIN_LISTENING..=MAX_LISTENING).contains(&listen_seconds) {
            let message = format!("Listen first from {MIN_LISTENING} to {MAX_LISTENING} seconds");
            return Err(failures::unsupported(bus, message));
        }
        // Before the user waits for nothing.
        self.context.declared(bus, &header)?;
        let listening = self
            .watched(
                bus,
                &header,
                "modbus.monitor",
                settings,
                |port, settings| port.open_to_listen(settings),
            )
            .await?
            .1;
        let result: Result<RequestPermission, ApiError> = async {
            let watch = Arc::clone(&listening);
            let time = Duration::from_secs(listen_seconds.into());
            tokio::task::spawn_blocking(move || watch.listen(time))
                .await
                .unwrap_or_else(|error| Err(internal(&error)))
                .map_err(|error| error.on_bus(bus))?;
            let context = &self.context;
            let permission = context.permit_requests(connection, &header, bus).await?;
            // It kept listening while the user answered.
            listening
                .listen(Duration::ZERO)
                .map_err(|error| error.on_bus(bus))?;
            Ok(permission)
        }
        .await;
        // The caller can have released the bus, and then it was already stopped.
        uart::device(&self.context, bus, &header)?;
        self.context.captures.stop(bus).await;
        let permission = result?;
        let (port, watch) = self
            .watched(bus, &header, "modbus.open", settings, |port, settings| {
                port.open_to_ask(settings)
            })
            .await?;
        let reading = Reading {
            watch,
            permission,
            baud: port.baud,
        };
        *self.reading() = Some(Arc::new(reading));
        Ok(port)
    }

    /// Asks a device for coils or registers, with function 1, 2, 3 or 4. Any other
    /// is refused. The port must be ready from `StartReading`. The request is sent
    /// once. If something else spoke, nothing is sent and the port is closed.
    async fn read(
        &self,
        request: ModbusRequest,
        #[zbus(header)] header: Header<'_>,
    ) -> Result<ModbusData, ApiError> {
        let bus = self.bus.as_str();
        self.check(bus)?;
        let read = ReadFunction::try_from(request.function)
            .and_then(|function| {
                ReadRequest::new(request.device, function, request.start, request.count)
            })
            .map_err(|message| failures::unsupported(bus, message))?;
        if !modbus::WAITS_MS.contains(&request.wait_ms) {
            let message = "Wait from 0.05 to 30 seconds for the answer";
            return Err(failures::unsupported(bus, message));
        }
        let device = uart::device(&self.context, bus, &header)?;
        let reading = self.reading().clone();
        let Some(reading) = reading.filter(|r| !r.watch.has_ended() || r.watch.is_suspended())
        else {
            let mut error = failures::unsupported(bus, "The port is not ready to read");
            error.action = "Start to read first, which listens and asks for confirmation.".into();
            return Err(error);
        };
        let record = Request {
            operation: "modbus.read".into(),
            address: Some(request.device.into()),
            written: hex(&read.bytes()),
            parameters: json!({
                "function": request.function,
                "start": request.start,
                "count": request.count,
            }),
            ..device.request.clone()
        };
        let wait = Duration::from_millis(request.wait_ms.into());
        let sending = engine::sending_time(read.bytes().len(), reading.baud).unwrap_or_default();
        let watch = Arc::clone(&reading.watch);
        let answer = self
            .context
            .operator
            .write(
                reading.permission.permit(),
                &device.worker,
                device.bridge,
                modbus::limit(wait) + sending,
                record,
                move |port, permit| modbus::ask(port, &watch, &read, wait, sending, permit),
            )
            .await;
        if reading.watch.is_suspended() {
            // Reading again needs the whole process.
            *self.reading() = None;
            self.context.captures.stop(bus).await;
            let close = |port: &mut Port| {
                port.close();
                Ok(())
            };
            let _ = device.worker.run(engine::LIMIT, close).await;
        }
        Ok(match answer?.data {
            Data::Registers { values, .. } => ModbusData {
                registers: values,
                ..ModbusData::default()
            },
            Data::Bits { values, .. } => ModbusData {
                bits: values,
                ..ModbusData::default()
            },
            Data::Written { .. } | Data::Other => {
                return Err(failures::unsupported(
                    bus,
                    "The device answered without data",
                ));
            }
        })
    }
}
