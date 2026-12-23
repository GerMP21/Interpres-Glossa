// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: GPL-3.0-or-later

//! The `eco.interpres.Gpio` interface.

use interpres_api::{ApiError, GpioLine};
use serde_json::json;
use zbus::{Connection, interface, message::Header};

use super::{Context, Device};
use crate::{bridges::Protocol, failures, gpio, sessions::format::Request};

pub struct Gpio(pub Context);

impl Gpio {
    fn device(
        &self,
        bus: &str,
        header: &Header<'_>,
        operation: &str,
    ) -> Result<(Device<Box<dyn gpio::Adapter>>, Request), ApiError> {
        let open = self.0.adapters.gpio.clone();
        let device = self
            .0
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
    async fn lines(
        &self,
        bus: &str,
        #[zbus(header)] header: Header<'_>,
    ) -> Result<Vec<GpioLine>, ApiError> {
        let (device, request) = self.device(bus, &header, "gpio.lines")?;
        self.0
            .operator
            .read(&device.worker, device.bridge, gpio::LIMIT, request, |a| {
                a.lines()
            })
            .await
    }

    /// Reads a line without changing its direction.
    async fn get(
        &self,
        bus: &str,
        line: u32,
        #[zbus(header)] header: Header<'_>,
    ) -> Result<bool, ApiError> {
        let (device, mut request) = self.device(bus, &header, "gpio.get")?;
        request.parameters = json!({ "line": line });
        let level = self
            .0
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
        bus: &str,
        line: u32,
        high: bool,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
    ) -> Result<(), ApiError> {
        let (device, mut request) = self.device(bus, &header, "gpio.set")?;
        request.parameters = json!({ "line": line, "high": high });
        let permit = self.0.permit(connection, &header, bus).await?;
        self.0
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
    fn watch_edges(
        &self,
        bus: &str,
        line: u32,
        #[zbus(header)] header: Header<'_>,
    ) -> Result<(), ApiError> {
        let (device, _) = self.device(bus, &header, "gpio.edges")?;
        let reason = format!("Line {line}: {}", gpio::no_edges(device.bridge.slug));
        let mut error = failures::unsupported(bus, reason);
        error.action = "Read the line periodically with `--every`.".into();
        Err(error)
    }
}
