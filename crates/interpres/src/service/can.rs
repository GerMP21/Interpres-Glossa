// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The `eco.interpres.Can` interface. It only listens.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use interpres_client::{ApiError, CanPort, CanStatistics, ErrorCode, StreamKind};
use serde_json::json;
use zbus::{Connection, OwnedFd, interface, message::Header};

use super::{Context, Device};
use crate::{
    bridges::Protocol,
    can::{self, Interface, Reception, Recording, Totals},
    failures,
    sessions::format::Request,
};

/// PRD rule SEG-13.
const REMINDER: &str = "On machinery with 12 V or 24 V, use only an adapter with galvanic \
                        isolation. See the accepted ones in `docs/protocols/can.md`.";

/// Last session that showed the reminder, on any bus.
pub type Reminded = Arc<Mutex<String>>;

pub struct Can {
    context: Context,
    bus: String,
    enabled: bool,
    totals: Mutex<Option<Totals>>,
    reminded: Reminded,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Can {
    pub fn new(context: Context, bus: String, enabled: bool, reminded: Reminded) -> Self {
        Self {
            context,
            bus,
            enabled,
            totals: Mutex::default(),
            reminded,
        }
    }

    fn device(
        &self,
        bus: &str,
        header: &Header<'_>,
    ) -> Result<Device<Arc<dyn Interface>>, ApiError> {
        if !self.enabled {
            let mut error = failures::unsupported(bus, "Listening to CAN is disabled");
            error.action = "Set `can_listen = true` in `/etc/interpres/flags.toml` and restart \
                            the service."
                .into();
            return Err(error);
        }
        let open = self.context.adapters.can.clone();
        self.context
            .device(bus, header, Protocol::Can, move |node| {
                Arc::from(open(node))
            })
    }

    fn reminder(&self, session: &str) -> &'static str {
        let mut reminded = lock(&self.reminded);
        if *reminded == session {
            return "";
        }
        session.clone_into(&mut reminded);
        REMINDER
    }
}

#[interface(name = "eco.interpres.Can")]
impl Can {
    /// Listens to a bus that the caller acquired, until it releases it. Returns the
    /// speed that the adapter uses, and a socket with every frame.
    async fn monitor(
        &self,
        bitrate: u32,
        #[zbus(header)] header: Header<'_>,
    ) -> Result<(CanPort, OwnedFd), ApiError> {
        let bus = self.bus.as_str();
        let device = self.device(bus, &header)?;
        if self.context.captures.is_active(bus) {
            return Err(super::already_open(bus));
        }
        let request = Request {
            operation: "can.monitor".into(),
            parameters: json!({ "bitrate": bitrate }),
            ..device.request.clone()
        };
        let name = lock(&self.context.state)
            .registry
            .node(bus)
            .map(|node| node.name().to_owned())
            .ok_or_else(|| super::unknown(bus))?;
        let operator = &self.context.operator;
        let listening = operator
            .read(
                &device.worker,
                device.bridge,
                can::LIMIT,
                request.clone(),
                move |interface| can::open(Arc::clone(interface), &name, bitrate),
            )
            .await?;
        let session = operator.session(bus).await?;
        let mut port = listening.port.clone();
        let totals = Totals::new(port.time_source);
        let recording = Recording::new(
            operator.clone(),
            request,
            port.clone(),
            session.clone(),
            totals.clone(),
        );
        let reception = Reception::new(listening, totals.clone());
        let socket = self
            .context
            .captures
            .start(bus, StreamKind::CanFrames, reception, recording)
            .map_err(|error| super::not_started(bus, &error))?;
        *lock(&self.totals) = Some(totals);
        port.reminder = self.reminder(&session).into();
        Ok((port, socket.into()))
    }

    /// Activity of each identifier since the last capture of a bus started.
    async fn get_statistics(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
    ) -> Result<CanStatistics, ApiError> {
        let bus = self.bus.as_str();
        self.context.may_read(connection, &header).await?;
        let totals = lock(&self.totals).clone();
        totals.map(|totals| totals.summary()).ok_or_else(|| {
            ApiError::new(
                ErrorCode::Unsupported,
                "Nobody has listened to this bus yet",
                "Start to listen to it, with its speed.",
            )
            .on_bus(bus)
        })
    }
}
