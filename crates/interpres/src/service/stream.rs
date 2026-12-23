// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: GPL-3.0-or-later

//! The `eco.interpres.Stream` interface.

use interpres_api::{ApiError, ErrorCode};
use zbus::{Connection, OwnedFd, interface, message::Header};

use super::{Context, lock};
use crate::access;

pub struct Stream(pub Context);

#[interface(name = "eco.interpres.Stream")]
impl Stream {
    /// Gives a socket with what arrives on a bus that some client captures. Any
    /// number of clients can look at it, and none can alter it.
    async fn subscribe(
        &self,
        bus: &str,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
    ) -> Result<OwnedFd, ApiError> {
        self.0.may_read(connection, &header).await?;
        if lock(&self.0.state).registry.node(bus).is_none() {
            return Err(access::unknown(bus));
        }
        let socket = self.0.captures.subscribe(bus).map_err(|error| {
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
