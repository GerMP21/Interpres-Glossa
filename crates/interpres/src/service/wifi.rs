// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The `eco.interpres.Wifi` interface. It observes, and cannot change a connection.

use interpres_client::{ApiError, WifiNetwork, WifiScan, WifiStatus};
use zbus::{Connection, fdo::DBusProxy, interface, message::Header};

use super::{Context, sender};

pub struct Wifi {
    pub context: Context,
    pub wifi: crate::wifi::Wifi,
}

impl Wifi {
    async fn label(
        &self,
        connection: &Connection,
        header: &Header<'_>,
    ) -> Result<String, ApiError> {
        self.context.may_read(connection, header).await?;
        let dbus = DBusProxy::new(connection).await?;
        Ok(super::describe(&dbus, sender(header)?).await)
    }
}

#[interface(name = "eco.interpres.Wifi")]
impl Wifi {
    /// Each `WiFi` interface with its connection. Without any, one says why.
    async fn get_status(&self) -> Result<Vec<WifiStatus>, ApiError> {
        self.wifi.status().await
    }

    /// Looks for networks. An empty interface means the first one.
    async fn scan(
        &self,
        interface: String,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
    ) -> Result<WifiScan, ApiError> {
        let label = self.label(connection, &header).await?;
        self.wifi.scan(&label, &interface).await
    }

    /// Reads the signal of an access point once. Without an address, of the one in use.
    async fn read_signal(
        &self,
        interface: String,
        bssid: String,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
    ) -> Result<WifiNetwork, ApiError> {
        let label = self.label(connection, &header).await?;
        self.wifi.signal(&label, &interface, &bssid).await
    }
}
