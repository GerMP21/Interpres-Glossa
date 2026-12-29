// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The `eco.interpres.Gpio` interface.

use interpres_client::{ApiError, EdgesStarted, GpioEdge, GpioLine, StreamKind};
use serde_json::json;
use zbus::{Connection, OwnedFd, interface, message::Header};

use super::{Context, Device};
use crate::{
    bridges::{Edges, Protocol},
    edges::{self, Counter, MAX_LINES, Recording, Watching},
    failures, gpio,
    operations::Recorded,
    sessions::format::Request,
};

pub struct Gpio {
    pub context: Context,
    pub bus: String,
}

impl Gpio {
    fn device(
        &self,
        bus: &str,
        header: &Header<'_>,
        operation: &str,
    ) -> Result<(Device<Box<dyn gpio::Adapter>>, Request), ApiError> {
        let open = self.context.adapters.gpio.clone();
        let device = self
            .context
            .device(bus, header, Protocol::Gpio, move |node| open(node))?;
        let request = Request {
            operation: operation.into(),
            ..device.request.clone()
        };
        Ok((device, request))
    }
}

/// Refuses a line that the bridge needs, before the kernel hears about it.
fn check_line(device: &Device<Box<dyn gpio::Adapter>>, line: u32) -> Result<(), ApiError> {
    let Some(keeper) = device.bridge.keeper(line) else {
        return Ok(());
    };
    let reason = format!("Line {line} is not free: it belongs to {keeper}");
    let mut error = failures::unsupported(&device.request.bus, reason);
    error.action = "Use another line of `gpio lines`.".into();
    Err(error)
}

/// Where to read the losses of a bridge, or why its edges cannot be watched.
fn counter(context: &Context, bus: &str) -> Result<Counter, ApiError> {
    let state = super::lock(&context.state);
    let node = state
        .registry
        .node(bus)
        .ok_or_else(|| super::unknown(bus))?;
    if let Edges::Missing(reason) = node.bridge().edges {
        let mut error = failures::unsupported(bus, reason);
        error.action = "Read the line periodically with `--every`.".into();
        return Err(error);
    }
    Counter::of(node).ok_or_else(|| {
        let message = "This driver does not say when the board loses edges, so they cannot be \
                       watched";
        let mut error = failures::unsupported(bus, message);
        let module = node.bridge().experiment.as_ref().map(|own| own.module);
        error.action = format!(
            "Install a newer version of its kernel module: {}",
            module.unwrap_or("see `docs/bridges.md`")
        );
        error
    })
}

/// Lines that can be watched together.
fn check_lines(bus: &str, lines: &[u32], outputs: &[u32]) -> Result<(), ApiError> {
    let refuse = |reason: String| Err(failures::unsupported(bus, reason));
    if lines.is_empty() || lines.len() > MAX_LINES {
        return refuse(format!("From 1 to {MAX_LINES} lines can be watched"));
    }
    for (index, line) in lines.iter().enumerate() {
        if lines[..index].contains(line) {
            return refuse(format!("Line {line} is twice"));
        }
        if outputs.contains(line) {
            return refuse(format!(
                "Line {line} is your output, and watching it would release it"
            ));
        }
    }
    Ok(())
}

impl Recorded for Watching {}

#[interface(name = "eco.interpres.Gpio")]
impl Gpio {
    /// Describes the lines of a bus that the caller acquired.
    async fn lines(&self, #[zbus(header)] header: Header<'_>) -> Result<Vec<GpioLine>, ApiError> {
        let bus = self.bus.as_str();
        let (device, request) = self.device(bus, &header, "gpio.lines")?;
        let bridge = device.bridge;
        let describe = move |a: &mut Box<dyn gpio::Adapter>| {
            let mut lines = a.lines()?;
            for line in &mut lines {
                if let Some(keeper) = bridge.keeper(line.line) {
                    line.used_by = keeper.into();
                }
            }
            Ok(lines)
        };
        self.context
            .operator
            .read(&device.worker, bridge, gpio::LIMIT, request, describe)
            .await
    }

    /// Reads a line without changing its direction.
    async fn get(&self, line: u32, #[zbus(header)] header: Header<'_>) -> Result<bool, ApiError> {
        let bus = self.bus.as_str();
        let (device, mut request) = self.device(bus, &header, "gpio.get")?;
        check_line(&device, line)?;
        request.parameters = json!({ "line": line });
        let level = self
            .context
            .operator
            .read(
                &device.worker,
                device.bridge,
                gpio::LIMIT,
                request,
                move |a| a.get(line).map(|high| gpio::Level { line, high }),
            )
            .await?;
        Ok(level.high)
    }

    /// Makes a line an output until the caller releases the bus or leaves.
    async fn set(
        &self,
        line: u32,
        high: bool,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
    ) -> Result<(), ApiError> {
        let bus = self.bus.as_str();
        let (device, mut request) = self.device(bus, &header, "gpio.set")?;
        check_line(&device, line)?;
        request.parameters = json!({ "line": line, "high": high });
        let permit = self.context.permit(connection, &header, bus).await?;
        self.context
            .operator
            .write(
                permit,
                &device.worker,
                device.bridge,
                gpio::LIMIT,
                request,
                move |a, permit| gpio::set(&mut **a, line, high, permit),
            )
            .await
            .map(|_| ())
    }

    /// Watches the edges of some lines of a bus that the caller acquired, which are
    /// inputs meanwhile, to a file of the session. Returns a socket with every edge. It
    /// ends when the caller stops it, releases the bus or leaves. Repeated readings are
    /// never presented as edges.
    async fn watch_edges(
        &self,
        lines: Vec<u32>,
        edge: GpioEdge,
        #[zbus(header)] header: Header<'_>,
    ) -> Result<(EdgesStarted, OwnedFd), ApiError> {
        let (context, bus) = (&self.context, self.bus.as_str());
        let (device, mut request) = self.device(bus, &header, "gpio.watch")?;
        let bridge = device.bridge;
        for line in &lines {
            check_line(&device, *line)?;
        }
        let counter = counter(context, bus)?;
        if context.captures.is_active(bus) {
            return Err(super::already_open(bus));
        }
        let outputs = device.worker.run(gpio::LIMIT, |a| Ok(a.outputs())).await;
        let outputs =
            outputs.map_err(|failure| failures::explain(bus, bridge, gpio::LIMIT, &failure))?;
        check_lines(bus, &lines, &outputs)?;
        let only_outputs = bridge.only_outputs;
        if let Some(line) = lines.iter().find(|own| only_outputs.contains(own)) {
            let reason = format!("Line {line} can only be an output, so it has nothing to watch");
            return Err(failures::unsupported(bus, reason));
        }
        request.parameters = json!({ "lines": lines, "edge": edge });
        let file = Request {
            operation: "gpio.edges".into(),
            ..request.clone()
        };
        let asked = lines.clone();
        let operator = &context.operator;
        let watching = operator
            .read(&device.worker, bridge, gpio::LIMIT, request, move |a| {
                // Before the lines, so that no loss is missed.
                let counted = counter.read()?;
                let source = a.watch(&asked, edge)?;
                Ok(Watching::new(source, counter, counted))
            })
            .await?;
        let file = operator.start_capture(file, ("flancos", "csv"), edges::STEP);
        let file = file.await?;
        let started = EdgesStarted {
            session: file.0.session.clone(),
            file: file.0.name.clone(),
        };
        let recording = Recording::new(operator.clone(), bridge, file, &lines, &watching);
        let recording = recording.map_err(|error| super::not_started(bus, &error))?;
        let socket = context
            .captures
            .start(bus, StreamKind::Edges, watching, recording)
            .map_err(|error| super::not_started(bus, &error))?;
        Ok((started, socket.into()))
    }

    /// Fails with the reason if the edges of this bus cannot be watched.
    async fn check_edges(&self) -> Result<(), ApiError> {
        counter(&self.context, &self.bus).map(|_| ())
    }

    /// Stops watching, once everything is recorded. The outputs of the caller stay.
    async fn stop_edges(&self, #[zbus(header)] header: Header<'_>) -> Result<(), ApiError> {
        let bus = self.bus.as_str();
        self.device(bus, &header, "gpio.watch")?;
        self.context.captures.stop(bus).await;
        Ok(())
    }
}
