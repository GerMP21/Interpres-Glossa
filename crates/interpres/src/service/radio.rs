// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The `eco.interpres.Radio` interface. It only receives, so it needs no permission
//! to write.

use interpres_client::{
    ApiError, ErrorCode, RadioReceiver, SpectrumCapture, SpectrumRequest, SpectrumStarted,
    StreamKind,
};
use serde_json::json;
use zbus::{OwnedFd, interface, message::Header};

use super::{Context, lock, sender};
use crate::{
    access::unknown,
    bridges::Protocol,
    failures, jobs,
    radio::{self, Last, Recording, Source},
    sessions::format::Request,
};

pub struct Radio {
    context: Context,
    bus: String,
    enabled: bool,
    last: Last,
}

impl Radio {
    pub fn new(context: Context, bus: String, enabled: bool) -> Self {
        Self {
            context,
            bus,
            enabled,
            last: Last::default(),
        }
    }

    fn owned(&self, header: &Header<'_>) -> Result<(), ApiError> {
        let bus = self.bus.as_str();
        if !self.enabled {
            let mut error = failures::unsupported(bus, "The radio spectrum is disabled");
            error.action = "Set `radio_spectrum = true` in `/etc/interpres/flags.toml` and \
                            restart the service."
                .into();
            return Err(error);
        }
        let client = sender(header)?.as_str();
        lock(&self.context.state).access.check_owner(bus, client)
    }

    /// The only connected receiver, since the programs cannot tell one from another.
    fn source(&self) -> Result<Source, ApiError> {
        let state = lock(&self.context.state);
        let receivers = state.registry.buses();
        let receivers = receivers.filter(|(_, protocol)| *protocol == Protocol::Radio);
        let count = receivers.count();
        if count > 1 {
            let message = format!("There are {count} receivers, and it can be any of them");
            let mut error = failures::unsupported(&self.bus, message);
            error.action = "Leave only one connected.".into();
            return Err(error);
        }
        let node = state.registry.node(&self.bus);
        let node = node.ok_or_else(|| unknown(&self.bus))?;
        Ok((self.context.adapters.radio)(node))
    }

    async fn receiver(&self, source: Source) -> Result<RadioReceiver, ApiError> {
        let described = tokio::task::spawn_blocking(move || radio::describe(&source)).await;
        let described = described.unwrap_or_else(|error| {
            let action = "Restart the service and report it.";
            Err(ApiError::new(
                ErrorCode::Internal,
                error.to_string(),
                action,
            ))
        });
        described.map_err(|error| error.on_bus(&self.bus))
    }

    /// Fails if it is measuring. A capture that just ended is waited for.
    async fn check_free(&self) -> Result<(), ApiError> {
        let ended = jobs::lock(&self.last).is_some();
        if ended {
            self.context.captures.stop(&self.bus).await;
        }
        if self.context.captures.is_active(&self.bus) {
            let message = "The receiver is already measuring";
            let action = "Wait until it ends, or stop it.";
            return Err(ApiError::new(ErrorCode::Busy, message, action).on_bus(&self.bus));
        }
        Ok(())
    }
}

#[interface(name = "eco.interpres.Radio")]
impl Radio {
    /// Tuner, range and gains of the receiver of a bus that the caller acquired.
    async fn describe(
        &self,
        #[zbus(header)] header: Header<'_>,
    ) -> Result<RadioReceiver, ApiError> {
        let _running = self.context.receivers.start(&self.bus)?;
        self.owned(&header)?;
        self.check_free().await?;
        self.receiver(self.source()?).await
    }

    /// Starts to measure a range of frequencies on a bus that the caller acquired, to a
    /// file of the session. Returns the receiver and a socket with every sweep, which
    /// ends with the capture. It only receives.
    async fn capture(
        &self,
        request: SpectrumRequest,
        #[zbus(header)] header: Header<'_>,
    ) -> Result<(SpectrumStarted, OwnedFd), ApiError> {
        let bus = self.bus.as_str();
        // Whoever takes the bus back waits for this, and then stops the capture.
        let _running = self.context.receivers.start(bus)?;
        self.owned(&header)?;
        self.check_free().await?;
        let source = self.source()?;
        let receiver = self.receiver(source.clone()).await?;
        let plan = radio::plan(request, receiver);
        let plan = plan.map_err(|error| failures::unsupported(bus, error))?;
        let record = Request {
            client: lock(&self.context.state).access.status(bus).client,
            bus: bus.into(),
            bridge: bus.split('/').next().unwrap_or_default().into(),
            operation: "radio.spectrum".into(),
            parameters: json!({
                "low_hz": request.low_hz,
                "high_hz": request.high_hz,
                "step_hz": request.step_hz,
                "gain_db": (!request.automatic_gain)
                    .then(|| f64::from(request.gain_tenths) / 10.0),
                "seconds": request.seconds,
            }),
            ..Request::default()
        };
        let sweeping = radio::start(&source, &plan).map_err(|error| error.on_bus(bus))?;
        *jobs::lock(&self.last) = None;
        let operator = &self.context.operator;
        let file = operator.start_capture(record, ("espectro", "csv"), plan.bytes());
        let file = file.await?;
        let started = SpectrumStarted {
            session: file.0.session.clone(),
            file: file.0.name.clone(),
            interval_s: plan.interval_s,
            receiver: plan.receiver.clone(),
        };
        let last = Last::clone(&self.last);
        let recording = Recording::new(operator.clone(), file, &plan, &sweeping, last);
        let recording = recording.map_err(|error| super::not_started(bus, &error))?;
        let captures = &self.context.captures;
        let socket = captures.start(bus, StreamKind::Spectrum, sweeping, recording);
        let socket = socket.map_err(|error| super::not_started(bus, &error))?;
        Ok((started, socket.into()))
    }

    /// How the last spectrum of a bus that the caller acquired ended.
    async fn get_result(
        &self,
        #[zbus(header)] header: Header<'_>,
    ) -> Result<SpectrumCapture, ApiError> {
        self.owned(&header)?;
        let last = jobs::lock(&self.last).clone();
        if let Some(last) = last {
            return Ok(last);
        }
        self.check_free().await?;
        let message = "Nothing was measured with this receiver yet";
        Err(failures::unsupported(&self.bus, message))
    }

    /// Ends the spectrum of a bus that the caller acquired, once it is recorded.
    async fn stop(&self, #[zbus(header)] header: Header<'_>) -> Result<(), ApiError> {
        self.owned(&header)?;
        self.context.captures.stop(&self.bus).await;
        Ok(())
    }
}
