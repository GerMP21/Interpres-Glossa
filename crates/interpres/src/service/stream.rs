// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The `eco.interpres.Stream` interface.

use interpres_client::{ApiError, ErrorCode};
use zbus::{Connection, OwnedFd, interface, message::Header};

use super::{Context, lock, sender};

pub struct Stream {
    pub context: Context,
    pub bus: String,
}

#[interface(name = "eco.interpres.Stream")]
impl Stream {
    /// Gives a socket with what arrives on a bus that some client captures. Any
    /// number of clients can look at it, and none can alter it. Of radio sensors
    /// and LoRa nodes, only the client that has the bus sees the ones that nobody chose to
    /// save.
    async fn subscribe(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
    ) -> Result<OwnedFd, ApiError> {
        let bus = self.bus.as_str();
        self.context.may_read(connection, &header).await?;
        let client = sender(&header)?.as_str();
        let whole = lock(&self.context.state)
            .access
            .check_owner(bus, client)
            .is_ok();
        let socket = self
            .context
            .captures
            .subscribe(bus, whole)
            .map_err(|error| {
                let message = format!("The live data could not be opened: {error}");
                let action = "Close another program that shows this bus.";
                ApiError::new(ErrorCode::Busy, message, action).on_bus(bus)
            })?;
        socket.map(Into::into).ok_or_else(|| {
            let message = "Nothing is being captured on this bus";
            let action = "Start a capture first.";
            ApiError::new(ErrorCode::NotAcquired, message, action).on_bus(bus)
        })
    }
}
