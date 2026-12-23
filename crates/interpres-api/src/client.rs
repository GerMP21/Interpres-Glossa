// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: GPL-3.0-or-later

//! Connection to the daemon.

use std::time::Duration;

use zbus::{Connection, connection, proxy};

use crate::{API_VERSION, ApiError, Capabilities, ErrorCode, Version};

const TIMEOUT: Duration = Duration::from_secs(10);

#[proxy(
    interface = "eco.interpres.Daemon",
    default_service = "eco.interpres",
    default_path = "/eco/interpres"
)]
trait Daemon {
    fn get_api_version(&self) -> zbus::Result<Version>;
    fn get_capabilities(&self) -> zbus::Result<Capabilities>;
}

/// A connection to a daemon whose API version is known to be compatible.
#[derive(Clone, Debug)]
pub struct Client {
    daemon: DaemonProxy<'static>,
}

impl Client {
    /// Connects through the system bus and checks the daemon's API version.
    ///
    /// # Errors
    ///
    /// Fails if the bus or the daemon cannot be reached, or if the daemon uses
    /// another major API version. In that case nothing else is requested.
    pub async fn connect() -> Result<Self, ApiError> {
        let connection = connection::Builder::system()
            .method_timeout(TIMEOUT)
            .build()
            .await
            .map_err(|error| {
                ApiError::new(
                    ErrorCode::DaemonUnavailable,
                    format!("Could not connect to the D-Bus system bus: {error}"),
                    "Check that D-Bus is running.",
                )
            })?;
        Self::with_connection(&connection).await
    }

    /// Like [`Client::connect`], over an existing connection.
    ///
    /// # Errors
    ///
    /// The same as [`Client::connect`].
    pub async fn with_connection(connection: &Connection) -> Result<Self, ApiError> {
        let daemon = DaemonProxy::new(connection).await?;
        // The version has its own method so it can always be decoded.
        let version = daemon.get_api_version().await?;
        if !API_VERSION.is_compatible_with(version) {
            return Err(ApiError::new(
                ErrorCode::IncompatibleVersion,
                format!("This client uses API {API_VERSION} but the daemon offers API {version}"),
                "Install the same version of the client and the daemon.",
            ));
        }
        Ok(Self { daemon })
    }

    /// Asks for the daemon's versions, buses and flags.
    ///
    /// # Errors
    ///
    /// Fails if the daemon does not answer.
    pub async fn capabilities(&self) -> Result<Capabilities, ApiError> {
        Ok(self.daemon.get_capabilities().await?)
    }
}
