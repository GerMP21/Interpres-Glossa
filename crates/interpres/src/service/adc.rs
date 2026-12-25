// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The `eco.interpres.Adc` interface.

use interpres_client::{AdcReading, ApiError};
use serde_json::json;
use zbus::{interface, message::Header};

use super::Context;
use crate::{adc, bridges::Protocol, failures};

pub struct Adc {
    pub context: Context,
    pub bus: String,
}

#[interface(name = "eco.interpres.Adc")]
impl Adc {
    /// Reads a channel of a bus that the caller acquired. `reference_mv` is the
    /// reference that the user declares, or 0 for the one the kernel reports.
    async fn read(
        &self,
        channel: u32,
        reference_mv: u32,
        #[zbus(header)] header: Header<'_>,
    ) -> Result<AdcReading, ApiError> {
        let bus = self.bus.as_str();
        let declared = (reference_mv != 0).then_some(reference_mv);
        if declared.is_some_and(|value| !adc::REFERENCES_MV.contains(&value)) {
            let message = "The reference must be between 1 V and 5.5 V";
            return Err(failures::unsupported(bus, message));
        }
        let open = self.context.adapters.adc.clone();
        let device = self
            .context
            .device(bus, &header, Protocol::Adc, move |node| open(node))?;
        let mut request = device.request;
        request.operation = "adc.read".into();
        request.parameters = json!({ "channel": channel });
        self.context
            .operator
            .read(
                &device.worker,
                device.bridge,
                adc::LIMIT,
                request,
                move |a| Ok(adc::convert(channel, a.sample(channel)?, declared)),
            )
            .await
    }
}
