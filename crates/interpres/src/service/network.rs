// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The `eco.interpres.Network` interface.

use interpres_client::{ApiError, NetworkPort, StreamKind};
use zbus::{Connection, OwnedFd, fdo::DBusProxy, interface, message::Header, names::BusName};

use super::{Context, sender};
use crate::network::Kind;

pub struct Network {
    pub context: Context,
}

impl Network {
    async fn open(
        &self,
        kind: Kind,
        address: &str,
        port: u16,
        header: &Header<'_>,
        connection: &Connection,
    ) -> Result<(NetworkPort, OwnedFd), ApiError> {
        let context = &self.context;
        context.may_read(connection, header).await?;
        let sender = sender(header)?;
        let client = sender.as_str();
        let dbus = DBusProxy::new(connection).await?;
        let label = super::describe(&dbus, sender).await;
        let network = &context.network;
        let opened = network.open(client, &label, kind, address, port).await?;
        let (port, source, recording) = opened;
        let captures = &context.captures;
        let socket = captures.start(&port.bus, StreamKind::Network, source, recording);
        let socket = match socket {
            Ok(socket) => socket,
            Err(error) => {
                let _ = network.close(client, &port.bus);
                return Err(super::not_started(&port.bus, &error));
            }
        };
        // It could leave meanwhile, and nothing can stay open.
        let name = BusName::from(sender.to_owned());
        if !dbus.name_has_owner(name).await.unwrap_or(false) {
            context.leave(client).await;
        }
        Ok((port, socket.into()))
    }
}

#[interface(name = "eco.interpres.Network")]
impl Network {
    /// Receives datagrams on a port, until the caller closes it or leaves. The address
    /// is one of this computer, an interface, or empty for all of them.
    async fn listen_udp(
        &self,
        address: String,
        port: u16,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
    ) -> Result<(NetworkPort, OwnedFd), ApiError> {
        self.open(Kind::UdpListener, &address, port, &header, connection)
            .await
    }

    /// Accepts connections on a port and receives from them.
    async fn listen_tcp(
        &self,
        address: String,
        port: u16,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
    ) -> Result<(NetworkPort, OwnedFd), ApiError> {
        self.open(Kind::TcpListener, &address, port, &header, connection)
            .await
    }

    /// Connects to an address with its port, such as `192.168.1.50:23`.
    async fn connect_tcp(
        &self,
        address: String,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
    ) -> Result<(NetworkPort, OwnedFd), ApiError> {
        self.open(Kind::TcpClient, &address, 0, &header, connection)
            .await
    }

    /// Sends once, after a confirmation. UDP needs the destination, and a connection
    /// has its own. Returns how many bytes the system took.
    async fn send(
        &self,
        bus: String,
        to: String,
        data: Vec<u8>,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
    ) -> Result<u64, ApiError> {
        let context = &self.context;
        let client = sender(&header)?.as_str();
        let label = context.network.check_send(client, &bus, &to, data.len())?;
        let session = context.operator.session(&bus).await?;
        let permit = context
            .authorizer
            .permit(connection, &header, &label, &bus, None, session)
            .await?;
        let sent = context.network.send(permit, client, &bus, &to, data);
        Ok(sent.await? as u64)
    }

    /// Closes a port or a connection, once everything is recorded.
    async fn close(&self, bus: String, #[zbus(header)] header: Header<'_>) -> Result<(), ApiError> {
        self.context
            .network
            .close(sender(&header)?.as_str(), &bus)?;
        self.context.captures.stop(&bus).await;
        Ok(())
    }
}
