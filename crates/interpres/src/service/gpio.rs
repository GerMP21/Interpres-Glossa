// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The `eco.interpres.Gpio` interface.

use interpres_client::{ApiError, GpioLine};
use serde_json::json;
use zbus::{Connection, interface, message::Header};

use super::{Context, Device};
use crate::{bridges::Protocol, failures, gpio, sessions::format::Request};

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

#[interface(name = "eco.interpres.Gpio")]
impl Gpio {
    /// Describes the lines of a bus that the caller acquired.
    async fn lines(&self, #[zbus(header)] header: Header<'_>) -> Result<Vec<GpioLine>, ApiError> {
        let bus = self.bus.as_str();
        let (device, request) = self.device(bus, &header, "gpio.lines")?;
        self.context
            .operator
            .read(&device.worker, device.bridge, gpio::LIMIT, request, |a| {
                a.lines()
            })
            .await
    }

    /// Reads a line without changing its direction.
    async fn get(&self, line: u32, #[zbus(header)] header: Header<'_>) -> Result<bool, ApiError> {
        let bus = self.bus.as_str();
        let (device, mut request) = self.device(bus, &header, "gpio.get")?;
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

    /// Asks for the edges of a line. No known bridge can announce them, and
    /// repeated readings are never presented as edges.
    fn watch_edges(&self, line: u32, #[zbus(header)] header: Header<'_>) -> Result<(), ApiError> {
        let bus = self.bus.as_str();
        let (device, _) = self.device(bus, &header, "gpio.edges")?;
        let reason = format!("Line {line}: {}", gpio::no_edges(device.bridge.slug));
        let mut error = failures::unsupported(bus, reason);
        error.action = "Read the line periodically with `--every`.".into();
        Err(error)
    }
}
