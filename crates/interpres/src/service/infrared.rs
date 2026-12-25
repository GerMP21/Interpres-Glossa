// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The `eco.interpres.Infrared` interface.

use std::time::Duration;

use interpres_client::{ApiError, IrCode, IrDevice};
use serde_json::json;
use zbus::{Connection, interface, message::Header};

use super::{Context, Device};
use crate::{
    bridges::Protocol,
    failures,
    infrared::{self, Adapter, SEND_LIMIT, WAIT_SECONDS},
    sessions::format::hex,
};

/// Time for the kernel to answer, besides the one of the operation.
const MARGIN: Duration = Duration::from_secs(2);

pub struct Infrared {
    pub context: Context,
    pub bus: String,
    pub enabled: bool,
}

impl Infrared {
    fn device(&self, header: &Header<'_>) -> Result<Device<Box<dyn Adapter>>, ApiError> {
        let bus = self.bus.as_str();
        if !self.enabled {
            let mut error = failures::unsupported(bus, "Infrared is disabled");
            error.action =
                "Set `ir = true` in `/etc/interpres/flags.toml` and restart the service.".into();
            return Err(error);
        }
        let open = self.context.adapters.infrared.clone();
        self.context
            .device(bus, header, Protocol::Infrared, move |node| open(node))
    }
}

#[interface(name = "eco.interpres.Infrared")]
impl Infrared {
    /// Whether the device of a bus that the caller acquired receives, sends or both.
    async fn describe(&self, #[zbus(header)] header: Header<'_>) -> Result<IrDevice, ApiError> {
        let device = self.device(&header)?;
        let mut request = device.request;
        request.operation = "ir.describe".into();
        self.context
            .operator
            .read(&device.worker, device.bridge, MARGIN, request, |a| {
                a.describe()
            })
            .await
    }

    /// Waits up to these seconds for one code and records it. An incomplete one is
    /// marked. It sends nothing.
    async fn record(
        &self,
        seconds: u32,
        #[zbus(header)] header: Header<'_>,
    ) -> Result<IrCode, ApiError> {
        let device = self.device(&header)?;
        if !WAIT_SECONDS.contains(&seconds) {
            let message = "The time to wait must be between 1 and 30 s";
            return Err(failures::unsupported(&self.bus, message));
        }
        let wait = Duration::from_secs(seconds.into());
        let mut request = device.request;
        request.operation = "ir.record".into();
        request.parameters = json!({ "seconds": seconds });
        self.context
            .operator
            .read(
                &device.worker,
                device.bridge,
                wait + MARGIN,
                request,
                move |a| a.record(wait),
            )
            .await
    }

    /// Sends a complete code once, after a confirmation. It drives no circuit, so it
    /// needs no voltage. Nobody can know whether a device obeyed.
    async fn send(
        &self,
        code: IrCode,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
    ) -> Result<(), ApiError> {
        let bus = self.bus.as_str();
        let device = self.device(&header)?;
        let carrier = infrared::check(&code).map_err(|error| failures::unsupported(bus, error))?;
        let mut request = device.request;
        request.operation = "ir.send".into();
        let bytes: Vec<_> = code.times_us.iter().flat_map(|t| t.to_le_bytes()).collect();
        request.written = hex(&bytes);
        request.parameters = json!({ "carrier_hz": carrier });
        let label = super::lock(&self.context.state).access.status(bus).client;
        let session = self.context.operator.session(bus).await?;
        let permit = self
            .context
            .authorizer
            .permit(connection, &header, &label, bus, None, session)
            .await?;
        self.context
            .operator
            .write(
                permit,
                &device.worker,
                device.bridge,
                SEND_LIMIT,
                request,
                move |a, permit| a.send(&code.times_us, carrier, permit),
            )
            .await
    }
}
