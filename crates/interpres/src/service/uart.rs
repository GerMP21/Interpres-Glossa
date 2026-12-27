// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The `eco.interpres.Uart` interface.

use std::{
    collections::BTreeMap,
    io,
    sync::{Mutex, PoisonError},
    time::{Duration, Instant},
};

use interpres_client::{
    ApiError, ErrorCode, StreamKind, UartCandidate, UartDetection, UartPort, UartSettings,
};
use interpres_decoders::speed::{self, Candidate, Sample};
use serde_json::json;
use zbus::{Connection, OwnedFd, interface, message::Header};

use super::{Context, Device, already_open};
use crate::{
    bridges::Protocol,
    failures,
    live::Feed,
    sessions::format::{Request, hex},
    uart::{self, Port, Reception, Recording, Started},
};

/// Longest search for a speed, in seconds.
const MAX_DETECTION: u32 = 120;
/// Time at each speed in each round.
const LISTENING: Duration = Duration::from_millis(500);
/// Bytes of a candidate that the user sees.
const SAMPLE: usize = 64;

pub struct Uart {
    context: Context,
    bus: String,
    /// Speed of the open port.
    speed: Mutex<Option<u32>>,
}

impl Uart {
    pub fn new(context: Context, bus: String) -> Self {
        Self {
            context,
            bus,
            speed: Mutex::default(),
        }
    }

    fn speed(&self) -> std::sync::MutexGuard<'_, Option<u32>> {
        self.speed.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn device(&self, bus: &str, header: &Header<'_>) -> Result<Device<Port>, ApiError> {
        device(&self.context, bus, header)
    }
}

pub(super) fn device(
    context: &Context,
    bus: &str,
    header: &Header<'_>,
) -> Result<Device<Port>, ApiError> {
    let open = context.adapters.uart.clone();
    context.device(bus, header, Protocol::Uart, move |node| {
        let counts_errors = node.bridge().serial_errors == Some(true);
        Port::new(open(node), counts_errors)
    })
}

/// Opens a port with `open` and records what arrives until the caller releases it.
/// `feed` can look at what arrives.
pub(super) async fn capture<F: Feed + 'static>(
    context: &Context,
    bus: &str,
    header: &Header<'_>,
    operation: &str,
    settings: UartSettings,
    open: impl FnOnce(&mut Port, &UartSettings) -> io::Result<Started> + Send + 'static,
    feed: impl FnOnce(Reception) -> F,
) -> Result<(UartPort, OwnedFd), ApiError> {
    let device = device(context, bus, header)?;
    if context.captures.is_active(bus) {
        return Err(already_open(bus));
    }
    let request = Request {
        operation: operation.into(),
        parameters: json!({ "baud": settings.baud, "format": settings.format() }),
        ..device.request.clone()
    };
    let operator = &context.operator;
    let started = operator
        .read(
            &device.worker,
            device.bridge,
            uart::LIMIT,
            request.clone(),
            move |port| open(port, &settings),
        )
        .await?;
    let session = operator.session(bus).await?;
    let details = uart::details(&started.port);
    let recording = Recording::new(operator.clone(), request, details, session);
    let reception = feed(Reception::new(started.receiver));
    let socket = context
        .captures
        .start(bus, StreamKind::Bytes, reception, recording)
        .map_err(|error| super::not_started(bus, &error))?;
    Ok((started.port, socket.into()))
}

impl Uart {
    /// Listens briefly at one speed. The caller must still have the bus.
    async fn listen(&self, bus: &str, baud: u32, header: &Header<'_>) -> Result<Sample, ApiError> {
        let device = self.device(bus, header)?;
        let request = Request {
            operation: "uart.detect".into(),
            parameters: json!({ "baud": baud, "format": "8N1" }),
            ..device.request.clone()
        };
        let listen = move |port: &mut Port| port.listen(baud, LISTENING);
        let operator = &self.context.operator;
        operator
            .read(
                &device.worker,
                device.bridge,
                LISTENING + uart::LIMIT,
                request,
                listen,
            )
            .await
            .map(|heard| heard.0)
    }
}

fn candidate(candidate: Candidate) -> UartCandidate {
    let mut sample = candidate.bytes;
    sample.truncate(SAMPLE);
    UartCandidate {
        baud: candidate.baud,
        confidence: candidate.confidence,
        format: candidate.format.into(),
        evidence: candidate.evidence,
        sample,
    }
}

#[interface(name = "eco.interpres.Uart")]
impl Uart {
    /// Opens a port that the caller acquired and records what arrives until the
    /// caller releases it. Returns what the driver applied, and a socket with the
    /// live data from the first byte. Nothing is sent.
    async fn monitor(
        &self,
        settings: UartSettings,
        #[zbus(header)] header: Header<'_>,
    ) -> Result<(UartPort, OwnedFd), ApiError> {
        let bus = self.bus.as_str();
        let open = |port: &mut Port, settings: &UartSettings| port.open(settings);
        let context = &self.context;
        let opened = capture(
            context,
            bus,
            &header,
            "uart.monitor",
            settings,
            open,
            |all| all,
        )
        .await?;
        *self.speed() = Some(opened.0.baud);
        Ok(opened)
    }

    /// Listens at several speeds, one after another and again until the time ends
    /// or the evidence is enough, and orders them. Nothing is sent.
    async fn detect(
        &self,
        speeds: Vec<u32>,
        seconds: u32,
        #[zbus(header)] header: Header<'_>,
    ) -> Result<UartDetection, ApiError> {
        let bus = self.bus.as_str();
        let mut speeds = if speeds.is_empty() {
            speed::SPEEDS.to_vec()
        } else {
            speeds
        };
        if !(1..=MAX_DETECTION).contains(&seconds) || speeds.len() > 32 {
            let message = format!("Use up to {MAX_DETECTION} seconds and 32 speeds");
            return Err(failures::unsupported(bus, message));
        }
        self.device(bus, &header)?;
        if self.context.captures.is_active(bus) {
            return Err(already_open(bus));
        }
        let end = Instant::now() + Duration::from_secs(seconds.into());
        let mut samples = BTreeMap::<u32, Sample>::new();
        let mut refused = Vec::new();
        let result = loop {
            let mut round = speeds.clone().into_iter();
            let failure = loop {
                let Some(baud) = round.next().filter(|_| Instant::now() < end) else {
                    break None;
                };
                match self.listen(bus, baud, &header).await {
                    Ok(heard) => {
                        let sample = samples.entry(baud).or_default();
                        sample.baud = baud;
                        sample.bytes.extend(heard.bytes);
                        sample.framing_errors = heard
                            .framing_errors
                            .map(|errors| errors + sample.framing_errors.unwrap_or_default());
                    }
                    Err(error) if error.code == ErrorCode::Unsupported => {
                        refused.push(baud);
                        speeds.retain(|speed| *speed != baud);
                    }
                    Err(error) => break Some(error),
                }
            };
            let heard: Vec<_> = samples.values().cloned().collect();
            let candidates = speed::rank(&heard);
            let chosen = speed::choose(&candidates).map(|chosen| chosen.baud);
            if let Some(error) = failure {
                break Err(error);
            }
            // Only after a whole round, so that every speed had its opportunity.
            if chosen.is_some() || speeds.is_empty() || Instant::now() >= end {
                break Ok(UartDetection {
                    baud: chosen.unwrap_or_default(),
                    candidates: candidates.into_iter().map(candidate).collect(),
                    refused,
                });
            }
        };
        // The bus may already belong to someone else, or to nobody.
        if let Ok(device) = self.device(bus, &header) {
            let close = |port: &mut Port| {
                port.close();
                Ok(())
            };
            let _ = device.worker.run(uart::LIMIT, close).await;
        }
        result
    }

    /// Sends bytes through a port that the caller has open.
    async fn send(
        &self,
        data: Vec<u8>,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
    ) -> Result<(), ApiError> {
        let bus = self.bus.as_str();
        let device = self.device(bus, &header)?;
        let speed = *self.speed();
        let Some(speed) = speed.filter(|_| self.context.captures.is_active(bus)) else {
            let mut error = failures::unsupported(bus, "The port is not open");
            error.action = "Start to monitor it first, with its speed and format.".into();
            return Err(error);
        };
        if data.is_empty() || data.len() > uart::MAX_SEND {
            let message = format!("Send between 1 and {} bytes at once", uart::MAX_SEND);
            return Err(failures::unsupported(bus, message));
        }
        let Some(time) = uart::sending_time(data.len(), speed) else {
            let message = format!("{} bytes take too long at {speed} baud", data.len());
            return Err(failures::unsupported(bus, message));
        };
        let request = Request {
            operation: "uart.send".into(),
            written: hex(&data),
            ..device.request.clone()
        };
        let permit = self.context.permit(connection, &header, bus).await?;
        let limit = time + uart::LIMIT;
        self.context
            .operator
            .write(
                permit,
                &device.worker,
                device.bridge,
                // The port gives up first, and discards what was not sent.
                limit + uart::LIMIT,
                request,
                move |port, permit| port.send(&data, limit, permit),
            )
            .await
    }
}
