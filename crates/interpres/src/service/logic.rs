// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The `eco.interpres.Logic` interface. An analyzer only listens, so it needs no
//! permission to write.

use interpres_client::{
    ApiError, ErrorCode, LogicCapture, LogicCaptureRequest, LogicDevice, LogicLevel, LogicProgress,
};
use serde_json::json;
use zbus::{interface, message::Header};

use super::{Context, lock, sender};
use crate::{
    access::unknown,
    devices::Node,
    failures,
    jobs::Running,
    logic::{self, Source},
    sessions::format::Request,
};

pub struct Logic {
    pub context: Context,
    pub bus: String,
}

/// Keeps an analyzer in the list while it changes its identifier. The one of a board does
/// not change it.
struct Held<'a>(&'a Logic);

impl<'a> Held<'a> {
    fn new(logic: &'a Logic) -> Self {
        let registry = &mut lock(&logic.context.state).registry;
        if registry.node(&logic.bus).is_some_and(Node::is_usb_analyzer) {
            registry.hold(&logic.bus);
        }
        Self(logic)
    }
}

impl Drop for Held<'_> {
    fn drop(&mut self) {
        let Logic { context, bus } = self.0;
        lock(&context.state).registry.let_go(bus);
        // It may have been disconnected meanwhile.
        context.look.notify_one();
    }
}

impl Logic {
    fn owned(&self, header: &Header<'_>) -> Result<(), ApiError> {
        let client = sender(header)?.as_str();
        lock(&self.context.state)
            .access
            .check_owner(&self.bus, client)
    }

    fn source(&self) -> Result<Source, ApiError> {
        let node = lock(&self.context.state).registry.node(&self.bus).cloned();
        let node = node.ok_or_else(|| unknown(&self.bus))?;
        let source = (self.context.adapters.logic)(&node);
        source.map_err(|error| failures::from_kernel(&self.bus, node.bridge(), &error))
    }

    /// Runs something that waits for `sigrok-cli`.
    async fn wait<T: Send + 'static>(
        &self,
        action: impl FnOnce() -> T + Send + 'static,
    ) -> Result<T, ApiError> {
        let result = tokio::task::spawn_blocking(action).await;
        result.map_err(|error| {
            let action = "Restart the service and report it.";
            ApiError::new(ErrorCode::Internal, error.to_string(), action).on_bus(&self.bus)
        })
    }

    async fn device(&self) -> Result<LogicDevice, ApiError> {
        let source = self.source()?;
        let device = self.wait(move || logic::describe(&source)).await?;
        device.map_err(|error| error.on_bus(&self.bus))
    }
}

#[interface(name = "eco.interpres.Logic")]
impl Logic {
    /// Channels and rates of the analyzer of a bus that the caller acquired. The first
    /// time it receives its firmware, which takes some seconds.
    async fn describe(&self, #[zbus(header)] header: Header<'_>) -> Result<LogicDevice, ApiError> {
        self.owned(&header)?;
        let _running = self.context.signals.start(&self.bus)?;
        let _held = Held::new(self);
        self.device().await
    }

    /// Captures signals to a file of the session, and answers when it ends. One that
    /// ends early is an answer too, with the samples that arrived. The voltage of the
    /// circuit must be declared, since a high one destroys the analyzer.
    async fn capture(
        &self,
        request: LogicCaptureRequest,
        #[zbus(header)] header: Header<'_>,
    ) -> Result<LogicCapture, ApiError> {
        let bus = self.bus.as_str();
        self.owned(&header)?;
        let (voltage, client) = {
            let access = &mut lock(&self.context.state).access;
            let voltage = access.voltage(bus, sender(&header)?.as_str());
            (voltage?, access.status(bus).client)
        };
        let running: Running<LogicProgress> = self.context.signals.start(bus)?;
        let _held = Held::new(self);
        let device = self.device().await?;
        let plan = logic::plan(&request, &device);
        let board = self.source()?.board;
        let plan = plan.and_then(|plan| match &board {
            Some(board) => logic::check_board(&plan, board).map(|()| plan),
            None => Ok(plan),
        });
        let plan = plan.map_err(|error| failures::unsupported(bus, error))?;
        let channels: Vec<_> = plan.description.channels.iter().map(|c| &c.1).collect();
        let mut parameters = json!({
            "rate_hz": plan.description.rate_hz,
            "samples": plan.samples,
            "channels": channels,
        });
        if let Some(trigger) = &plan.trigger {
            let level = |own: &LogicLevel| {
                let level = if own.high { "high" } else { "low" };
                json!({ "channel": own.channel, "level": level })
            };
            let levels: Vec<_> = trigger.levels.iter().map(level).collect();
            parameters["trigger"] = json!(levels);
            parameters["before_percent"] = trigger.before_percent.into();
            parameters["wait_s"] = trigger.wait_seconds.into();
        }
        let record = Request {
            client,
            bus: bus.into(),
            bridge: bus.split('/').next().unwrap_or_default().into(),
            operation: "logic.capture".into(),
            voltage_mv: Some(voltage),
            parameters,
            ..Request::default()
        };
        let mut result = LogicCapture {
            session: String::new(),
            file: String::new(),
            rate_hz: plan.description.rate_hz,
            channels: channels.into_iter().cloned().collect(),
            requested: plan.samples,
            samples: 0,
            sha256: String::new(),
            problem: String::new(),
            action: String::new(),
        };
        let (signal, file) = self
            .context
            .operator
            .start_capture(record, ("captura", "sr"), plan.bytes())
            .await?;
        result.session.clone_from(&signal.session);
        result.file.clone_from(&signal.name);
        // Again, since the firmware changed its number.
        let source = self.source();
        let captured = match source {
            Ok(source) => {
                let work = move || {
                    let captured = logic::capture(&source, &plan, file, &running);
                    // The bus stays reserved until its result is stored.
                    (captured, running)
                };
                self.wait(work).await
            }
            Err(error) => Err(error),
        };
        let (captured, _running) = match captured {
            Ok((captured, running)) => (captured.map_err(|e| signal.not_stored(&e)), Some(running)),
            Err(error) => (Err(error), None),
        };
        let mut error = match captured {
            Ok(captured) => {
                result.samples = captured.samples;
                result.sha256 = captured.sha256;
                if captured.stopped {
                    result.problem = "It was stopped".into();
                    result.action = "Capture it again to have all of it.".into();
                }
                captured.problem
            }
            Err(problem) => Some(problem),
        };
        let stopped = error.is_none() && !result.problem.is_empty();
        if let Some(error) = &mut error {
            *error = error.clone().on_bus(bus);
            result.problem.clone_from(&error.message);
            result.action.clone_from(&error.action);
        }
        let details = json!({
            "complete": result.is_complete(),
            "samples": result.samples,
            "sha256": result.sha256,
            "stopped": stopped,
            "model": device.model,
            "program": device.program,
        });
        let empty = result.samples == 0;
        if empty {
            result.file.clear();
        }
        let operator = &self.context.operator;
        let ended = operator.end_capture(signal, details, error.as_ref(), empty);
        ended.await?;
        match error {
            // There is no file to talk about.
            Some(error) if empty => Err(error),
            _ => Ok(result),
        }
    }

    /// How far the capture of this bus is. Everything is 0 if there is none.
    fn get_progress(&self) -> LogicProgress {
        self.context.signals.progress(&self.bus)
    }

    /// Ends the capture of a bus that the caller acquired, once it is recorded.
    async fn stop(&self, #[zbus(header)] header: Header<'_>) -> Result<(), ApiError> {
        self.owned(&header)?;
        self.context.signals.stop(&self.bus).await;
        Ok(())
    }
}
