// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The `eco.interpres.Spi` interface.

use interpres_client::{ApiError, ErrorCode, SpiData, SpiTransferRequest};
use serde_json::json;
use zbus::{Connection, interface, message::Header};

use super::Context;
use crate::{
    bridges::{Bridge, Protocol},
    failures,
    sessions::format::hex,
    spi,
};

pub struct Spi {
    pub context: Context,
    pub bus: String,
}

/// Some bridges can drive more than the declared voltage.
pub fn check_signals(bus: &str, bridge: &Bridge, checked: bool) -> Result<(), ApiError> {
    if checked || !bridge.unsafe_signals() {
        return Ok(());
    }
    Err(ApiError::new(
        ErrorCode::ConfirmationRequired,
        format!(
            "Some {} programmers drive their signals at 5 V, which can destroy a 3.3 V chip",
            bridge.name
        ),
        "Without a chip, measure CS, CLK and MOSI with a multimeter. If they are right for \
         your chip, repeat it with `--signals-checked`. Nothing was sent.",
    )
    .on_bus(bus))
}

#[interface(name = "eco.interpres.Spi")]
impl Spi {
    /// Sends bytes on a bus that the caller acquired and receives as many. The daemon
    /// cannot know what they mean for the chip, so it is always a write: the caller
    /// must have declared the voltage, and the user confirms the first one of the
    /// session.
    async fn transfer(
        &self,
        transfer: SpiTransferRequest,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
    ) -> Result<SpiData, ApiError> {
        let bus = self.bus.as_str();
        let open = self.context.adapters.spi.clone();
        let device = self
            .context
            .device(bus, &header, Protocol::Spi, move |node| open(node))?;
        let bridge = device.bridge;
        let settings =
            spi::plan(&transfer, bridge).map_err(|error| failures::unsupported(bus, error))?;
        check_signals(bus, bridge, transfer.signals_checked)?;
        self.context.copies.check_free(bus)?;
        let mut request = device.request;
        request.operation = "spi.transfer".into();
        request.written = hex(&transfer.data);
        request.parameters = json!({
            "mode": transfer.mode,
            "clock_hz": transfer.clock_hz,
            "cs_high": transfer.cs_high,
            "signals_checked": transfer.signals_checked,
        });
        let permit = self.context.permit(connection, &header, bus).await?;
        self.context
            .operator
            .write(
                permit,
                &device.worker,
                bridge,
                spi::LIMIT,
                request,
                move |a, permit| spi::send(&mut **a, &settings, bridge, &transfer.data, permit),
            )
            .await
    }
}
