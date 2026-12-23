// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: GPL-3.0-or-later

//! D-Bus objects of the daemon.

use interpres_api::{API_VERSION, BUS_NAME, Capabilities, FlagStatus, OBJECT_PATH, Version};
use zbus::{Connection, connection, fdo::RequestNameFlags, interface};

struct Daemon {
    flags: Vec<FlagStatus>,
}

#[interface(name = "eco.interpres.Daemon")]
impl Daemon {
    /// Version of the API. Clients call this before anything else.
    fn get_api_version(&self) -> Version {
        API_VERSION
    }

    /// Versions, available buses and the state of every flag.
    fn get_capabilities(&self) -> Capabilities {
        Capabilities {
            api_version: API_VERSION,
            program_version: env!("CARGO_PKG_VERSION").into(),
            buses: Vec::new(),
            flags: self.flags.clone(),
        }
    }
}

/// Publishes the daemon on the system bus.
pub async fn serve(flags: Vec<FlagStatus>) -> zbus::Result<Connection> {
    let connection = connection::Builder::system()
        .serve_at(OBJECT_PATH, Daemon { flags })
        .build()
        .await?;
    // By default a second daemon would wait in a queue for the name.
    connection
        .request_name_with_flags(BUS_NAME, RequestNameFlags::DO_NOT_QUEUE)
        .await?;
    Ok(connection)
}
