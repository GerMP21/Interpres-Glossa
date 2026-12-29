// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The `eco.interpres.OneWire` interface.

use interpres_client::{ApiError, OneWireSearch, OneWireStatus, OneWireTemperature};
use interpres_decoders::onewire::SEARCH;
use serde_json::json;
use zbus::{Connection, interface, message::Header};

use super::{Context, Device};
use crate::{
    bridges::Protocol,
    failures,
    onewire::{self, Adapter, MEASURE_LIMIT, SEARCH_LIMIT, STATUS_LIMIT},
    sessions::format::hex,
};

pub struct OneWire {
    pub context: Context,
    pub bus: String,
}

impl OneWire {
    fn device(&self, header: &Header<'_>) -> Result<Device<Box<dyn Adapter>>, ApiError> {
        let open = self.context.adapters.onewire.clone();
        self.context
            .device(&self.bus, header, Protocol::OneWire, move |node| open(node))
    }
}

#[interface(name = "eco.interpres.OneWire")]
impl OneWire {
    /// Whether a bus that the caller acquired is on, and how to turn it on. Nothing is
    /// sent.
    async fn describe(
        &self,
        #[zbus(header)] header: Header<'_>,
    ) -> Result<OneWireStatus, ApiError> {
        let device = self.device(&header)?;
        let mut request = device.request;
        request.operation = "onewire.describe".into();
        self.context
            .operator
            .read(&device.worker, device.bridge, STATUS_LIMIT, request, |a| {
                a.status()
            })
            .await
    }

    /// Asks every device for its number. It sends commands, so the caller must have
    /// declared the voltage, and the user confirms the first one of the session.
    async fn search(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
    ) -> Result<OneWireSearch, ApiError> {
        let device = self.device(&header)?;
        let mut request = device.request;
        request.operation = "onewire.search".into();
        request.written = hex(&[SEARCH]);
        let permit = self.context.permit(connection, &header, &self.bus).await?;
        self.context
            .operator
            .write(
                permit,
                &device.worker,
                device.bridge,
                SEARCH_LIMIT,
                request,
                |a, permit| onewire::search(&mut **a, permit),
            )
            .await
    }

    /// Measures once with a DS18B20, which takes almost a second. It sends commands, with
    /// the same conditions as a search.
    async fn measure(
        &self,
        number: &str,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
    ) -> Result<OneWireTemperature, ApiError> {
        let device = self.device(&header)?;
        let number = onewire::check(number)
            .map_err(|error| failures::unsupported(self.bus.as_str(), error))?;
        let mut request = device.request;
        request.operation = "onewire.measure".into();
        request.written = hex(&onewire::commands(number));
        request.parameters = json!({ "number": number.to_string() });
        let permit = self.context.permit(connection, &header, &self.bus).await?;
        self.context
            .operator
            .write(
                permit,
                &device.worker,
                device.bridge,
                MEASURE_LIMIT,
                request,
                move |a, permit| onewire::measure(&mut **a, number, permit),
            )
            .await
    }
}
