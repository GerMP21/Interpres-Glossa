// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The `eco.interpres.Adc` interface.

use std::collections::BTreeMap;

use interpres_client::{AdcReading, ApiError};
use serde_json::json;
use zbus::{interface, message::Header};

use super::{Context, declared};
use crate::{adc, bridges::Protocol, failures};

pub struct Adc {
    pub context: Context,
    pub bus: String,
}

#[interface(name = "eco.interpres.Adc")]
impl Adc {
    /// Records what the user knows about a loop of 4 to 20 mA that a channel measures.
    /// Nothing is read.
    async fn declare_loop(
        &self,
        channel: u32,
        settings: BTreeMap<String, String>,
        corrects: bool,
        #[zbus(header)] header: Header<'_>,
    ) -> Result<(), ApiError> {
        let bus = self.bus.as_str();
        let open = self.context.adapters.adc.clone();
        let device = self
            .context
            .device(bus, &header, Protocol::Adc, move |node| open(node))?;
        let mut request = device.request;
        request.parameters = json!({ "channel": channel });
        declared::declare_loop(&self.context, bus, request, settings, corrects).await
    }

    /// Lists the channels of a bus that the caller acquired. None is read.
    async fn channels(&self, #[zbus(header)] header: Header<'_>) -> Result<Vec<u32>, ApiError> {
        let bus = self.bus.as_str();
        let open = self.context.adapters.adc.clone();
        let device = self
            .context
            .device(bus, &header, Protocol::Adc, move |node| open(node))?;
        let mut request = device.request;
        request.operation = "adc.channels".into();
        let facts = device.bridge.adc.as_ref();
        self.context
            .operator
            .read(
                &device.worker,
                device.bridge,
                adc::LIMIT,
                request,
                move |a| {
                    let mut channels = a.channels()?;
                    channels.retain(|own| facts.is_none_or(|facts| facts.has_channel(*own)));
                    Ok(adc::Channels(channels))
                },
            )
            .await
            .map(|channels| channels.0)
    }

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
        let open = self.context.adapters.adc.clone();
        let device = self
            .context
            .device(bus, &header, Protocol::Adc, move |node| open(node))?;
        let Some(facts) = &device.bridge.adc else {
            let message = "Nothing is known about the converter of this bridge";
            return Err(failures::unsupported(bus, message));
        };
        if !facts.has_channel(channel) {
            let message = format!("Channel {channel} does not measure the circuit");
            let mut error = failures::unsupported(bus, message);
            error.action = "See its channels with `interpres-cli bridges`.".into();
            return Err(error);
        }
        if let Some(declared) = declared {
            let checked = facts.check_reference(declared);
            checked.map_err(|error| failures::unsupported(bus, error))?;
        }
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
                move |a| adc::convert(channel, a.sample(channel)?, declared, facts),
            )
            .await
    }
}
