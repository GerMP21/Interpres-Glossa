// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The `eco.interpres.Radio` interface. It only receives, so it needs no permission
//! to write.

use std::path::PathBuf;
#[cfg(feature = "radio-sensors")]
use std::sync::Arc;

use interpres_client::{
    ApiError, ErrorCode, RadioReceiver, SpectrumCapture, SpectrumRequest, SpectrumStarted,
    StreamKind,
};
#[cfg(feature = "radio-sensors")]
use interpres_client::{SensorKey, SensorsCapture, SensorsRequest, SensorsStarted};
use serde_json::{Value, json};
use zbus::{OwnedFd, interface, message::Header};

use super::{Context, bus::Enabled, lock, sender};
#[cfg(feature = "radio-sensors")]
use crate::radio::sensors;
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
    enabled: Enabled,
    last: Last,
    #[cfg(feature = "radio-sensors")]
    reception: Reception,
}

/// The last reception of sensors, or the one in progress.
#[cfg(feature = "radio-sensors")]
#[derive(Default)]
struct Reception {
    last: sensors::Last,
    chosen: sensors::Chosen,
}

/// What a request is for.
#[derive(Clone, Copy)]
enum Use {
    Any,
    Spectrum,
    #[cfg(feature = "radio-sensors")]
    Sensors,
}

impl Radio {
    pub fn new(context: Context, bus: String, enabled: Enabled) -> Self {
        Self {
            context,
            bus,
            enabled,
            last: Last::default(),
            #[cfg(feature = "radio-sensors")]
            reception: Reception::default(),
        }
    }

    fn owned(&self, header: &Header<'_>, use_: Use) -> Result<(), ApiError> {
        let bus = self.bus.as_str();
        let (enabled, name, flag) = match use_ {
            Use::Any => (
                self.enabled.spectrum || self.enabled.sensors,
                "The radio receiver is",
                "radio_spectrum = true` or `radio_sensors",
            ),
            Use::Spectrum => (
                self.enabled.spectrum,
                "The radio spectrum is",
                "radio_spectrum",
            ),
            #[cfg(feature = "radio-sensors")]
            Use::Sensors => (
                self.enabled.sensors,
                "The radio sensors are",
                "radio_sensors",
            ),
        };
        if !enabled {
            let mut error = failures::unsupported(bus, format!("{name} disabled"));
            error.action = format!(
                "Set `{flag} = true` in `/etc/interpres/flags.toml` and restart the service."
            );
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

    /// The receiver, to use it with a program.
    async fn receiver(&self, source: Source, program: PathBuf) -> Result<RadioReceiver, ApiError> {
        let describe = move || radio::describe(&source, &program);
        let described = tokio::task::spawn_blocking(describe).await;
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

    /// The results of before, when another capture starts.
    fn forget(&self) {
        *jobs::lock(&self.last) = None;
        #[cfg(feature = "radio-sensors")]
        {
            *jobs::lock(&self.reception.last) = None;
        }
    }

    fn record(&self, operation: &str, parameters: Value) -> Request {
        let bus = self.bus.as_str();
        Request {
            client: lock(&self.context.state).access.status(bus).client,
            bus: bus.into(),
            bridge: bus.split('/').next().unwrap_or_default().into(),
            operation: operation.into(),
            parameters,
            ..Request::default()
        }
    }

    /// Fails if it is measuring. A capture that just ended is waited for.
    async fn check_free(&self) -> Result<(), ApiError> {
        let ended = jobs::lock(&self.last).is_some();
        #[cfg(feature = "radio-sensors")]
        let ended = ended || jobs::lock(&self.reception.last).is_some();
        if ended {
            self.context.captures.stop(&self.bus).await;
        }
        if self.context.captures.is_active(&self.bus) {
            let message = "The receiver is already in use";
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
        self.owned(&header, Use::Any)?;
        self.check_free().await?;
        let source = self.source()?;
        let program = source.power.clone();
        self.receiver(source, program).await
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
        self.owned(&header, Use::Spectrum)?;
        self.check_free().await?;
        let source = self.source()?;
        let program = source.power.clone();
        let receiver = self.receiver(source.clone(), program).await?;
        let plan = radio::plan(request, receiver);
        let plan = plan.map_err(|error| failures::unsupported(bus, error))?;
        let record = self.record(
            "radio.spectrum",
            json!({
                "low_hz": request.low_hz,
                "high_hz": request.high_hz,
                "step_hz": request.step_hz,
                "gain_db": (!request.automatic_gain)
                    .then(|| f64::from(request.gain_tenths) / 10.0),
                "seconds": request.seconds,
            }),
        );
        let sweeping = radio::start(&source, &plan).map_err(|error| error.on_bus(bus))?;
        self.forget();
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
        self.owned(&header, Use::Spectrum)?;
        let last = jobs::lock(&self.last).clone();
        if let Some(last) = last {
            return Ok(last);
        }
        self.check_free().await?;
        let message = "Nothing was measured with this receiver yet";
        Err(failures::unsupported(&self.bus, message))
    }

    /// Starts to receive radio sensors on a bus that the caller acquired. Returns the
    /// receiver and a socket with every message, which ends with the reception. Only
    /// the messages of the chosen sensors go to a file of the session. It only receives.
    #[cfg(feature = "radio-sensors")]
    async fn receive(
        &self,
        request: SensorsRequest,
        #[zbus(header)] header: Header<'_>,
    ) -> Result<(SensorsStarted, OwnedFd), ApiError> {
        let bus = self.bus.as_str();
        // Whoever takes the bus back waits for this, and then stops the capture.
        let _running = self.context.receivers.start(bus)?;
        self.owned(&header, Use::Sensors)?;
        self.check_free().await?;
        let source = self.source()?;
        let program = source.sensors.clone();
        let receiver = self.receiver(source.clone(), program).await?;
        let plan = sensors::plan(request, receiver);
        let plan = plan.map_err(|error| failures::unsupported(bus, error))?;
        let request = &plan.request;
        let saved: Vec<_> = request.saved.iter().map(sensors::key_json).collect();
        let record = self.record(
            "radio.sensors",
            json!({
                "frequency_hz": request.frequency_hz,
                "gain_db": (!request.automatic_gain)
                    .then(|| f64::from(request.gain_tenths) / 10.0),
                "seconds": request.seconds,
                "chosen": saved,
            }),
        );
        let chosen = &self.reception.chosen;
        *jobs::lock(chosen) = request.saved.iter().cloned().collect();
        let listening = sensors::start(&source, &plan, Arc::clone(chosen));
        let listening = listening.map_err(|error| error.on_bus(bus))?;
        self.forget();
        let operator = &self.context.operator;
        let kind = ("sensores-radio", "jsonl");
        let file = operator.start_capture(record, kind, plan.bytes()).await?;
        let started = SensorsStarted {
            session: file.0.session.clone(),
            file: file.0.name.clone(),
            receiver: plan.receiver.clone(),
        };
        let last = Arc::clone(&self.reception.last);
        let recording = sensors::Recording::new(operator.clone(), file, &plan, &listening, last);
        let captures = &self.context.captures;
        let socket = captures.start(bus, StreamKind::RadioSensors, listening, recording);
        let socket = socket.map_err(|error| super::not_started(bus, &error))?;
        Ok((started, socket.into()))
    }

    /// Starts or stops saving a sensor in the reception in progress of the caller.
    #[cfg(feature = "radio-sensors")]
    async fn choose(
        &self,
        sensor: SensorKey,
        saved: bool,
        #[zbus(header)] header: Header<'_>,
    ) -> Result<(), ApiError> {
        let bus = self.bus.as_str();
        self.owned(&header, Use::Sensors)?;
        let receiving = jobs::lock(&self.reception.last).is_none();
        if !receiving || !self.context.captures.is_active(bus) {
            let mut error = failures::unsupported(bus, "No sensors are being received");
            error.action = "Start a reception first.".into();
            return Err(error);
        }
        let mut all: Vec<_> = jobs::lock(&self.reception.chosen).iter().cloned().collect();
        if saved == all.contains(&sensor) {
            return Ok(());
        }
        if saved {
            all.push(sensor.clone());
            let checked = sensors::check_chosen(&all);
            checked.map_err(|error| failures::unsupported(bus, error))?;
        }
        // First, so that the session says why there is something of this sensor.
        let mut parameters = sensors::key_json(&sensor);
        parameters["saved"] = saved.into();
        let record = self.record("radio.choose", parameters);
        self.context.operator.ask(record, async { Ok(()) }).await?;
        let mut chosen = jobs::lock(&self.reception.chosen);
        if saved {
            chosen.insert(sensor);
        } else {
            chosen.remove(&sensor);
        }
        Ok(())
    }

    /// How the last reception of sensors of a bus that the caller acquired ended.
    #[cfg(feature = "radio-sensors")]
    async fn get_sensors(
        &self,
        #[zbus(header)] header: Header<'_>,
    ) -> Result<SensorsCapture, ApiError> {
        self.owned(&header, Use::Sensors)?;
        let last = jobs::lock(&self.reception.last).clone();
        if let Some(last) = last {
            return Ok(last);
        }
        self.check_free().await?;
        let message = "No sensors were received with this receiver yet";
        Err(failures::unsupported(&self.bus, message))
    }

    /// Ends the capture of a bus that the caller acquired, once it is recorded.
    async fn stop(&self, #[zbus(header)] header: Header<'_>) -> Result<(), ApiError> {
        self.owned(&header, Use::Any)?;
        self.context.captures.stop(&self.bus).await;
        Ok(())
    }
}
