// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The `eco.interpres.Sharing` interface, and what another computer can look at.

use std::{
    collections::BTreeSet,
    io,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use futures_util::future::BoxFuture;
use interpres_client::{
    ApiError, ErrorCode, REMOTE_VERSION, RecordsRequest, RemoteCapture, RemoteState, SharingPlace,
    SharingState,
};
use serde_json::Value;
use tokio::sync::Notify;
use zbus::{
    Connection, fdo::DBusProxy, interface, message::Header, names::BusName,
    object_server::SignalEmitter,
};

use super::{Context, SharedState, blocking, lock, lookup_error, sender};
use crate::{
    live::{Captures, Followed},
    operations::Operator,
    remote::{Place, Server, View},
    sessions,
};

/// Who shares, and with whom.
#[derive(Clone, Default)]
pub struct Sharing {
    active: Arc<Mutex<Option<(String, Server)>>>,
    /// The state is different from the last one that was announced.
    pub changed: Arc<Notify>,
}

impl Sharing {
    fn active(&self) -> MutexGuard<'_, Option<(String, Server)>> {
        self.active.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn state(&self) -> SharingState {
        let active = self.active();
        let state = active.as_ref().map(|(_, server)| server.state());
        state.unwrap_or_default()
    }

    /// Closes every connection.
    pub async fn stop(&self) {
        let ended = self.active().take();
        if let Some((_, server)) = ended {
            eprintln!("interpres: this computer is not shared any more");
            self.changed.notify_one();
            server.end().await;
        }
    }

    /// Stops if a client that left was who shared.
    pub async fn leave(&self, client: &str) {
        let shares = matches!(&*self.active(), Some((owner, _)) if owner == client);
        if shares {
            self.stop().await;
        }
    }
}

/// Only what can be looked at. The server that has it cannot reach the rest.
struct Shown {
    state: SharedState,
    operator: Operator,
    captures: Captures,
    /// The only session, or empty for the ones that are active meanwhile.
    session: String,
    /// The sessions that were shown.
    seen: Mutex<BTreeSet<String>>,
    computer: String,
}

impl Shown {
    fn seen(&self) -> MutexGuard<'_, BTreeSet<String>> {
        self.seen.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl View for Shown {
    fn state(&self) -> BoxFuture<'_, Result<RemoteState, ApiError>> {
        Box::pin(async {
            let chosen = self.session.clone();
            let session = self.operator.recorder(move |recorder| {
                let id = match (chosen.as_str(), recorder.current()) {
                    ("", current) => current,
                    (chosen, _) => Some(chosen),
                };
                id.map(|id| recorder.describe(id)).transpose()
            });
            let session = session.await.map_err(|error| lookup_error(&error))?;
            if let Some(session) = &session {
                self.seen().insert(session.id.clone());
            }
            let captures = self.captures.active().into_iter();
            let captures =
                captures.map(|(bus, kind, capture)| RemoteCapture { bus, kind, capture });
            let state = lock(&self.state);
            let buses = state.registry.buses();
            Ok(RemoteState {
                version: REMOTE_VERSION,
                program_version: env!("CARGO_PKG_VERSION").into(),
                computer: self.computer.clone(),
                bridges: state.registry.bridges(),
                status: buses.map(|(bus, _)| state.access.status(bus)).collect(),
                session,
                captures: captures.collect(),
            })
        })
    }

    fn records(&self, request: RecordsRequest) -> BoxFuture<'_, Result<Vec<Value>, ApiError>> {
        Box::pin(async move {
            if !self.seen().contains(&request.session) {
                return Err(ApiError::new(
                    ErrorCode::PermissionDenied,
                    "That session is not shown",
                    "Ask the technician to share it.",
                ));
            }
            let root = self.operator.recorder(|r| Ok(r.root().to_owned()));
            let root = root.await.map_err(|error| lookup_error(&error))?;
            let read = move || {
                let RecordsRequest {
                    session,
                    after,
                    count,
                    filter,
                } = request;
                let lines = sessions::index::records(&root, &session, after, count, filter)?;
                let lines = lines.iter().map(|line| serde_json::from_str(line));
                Ok(lines.collect::<Result<_, _>>()?)
            };
            blocking(read).await.map_err(|error| lookup_error(&error))
        })
    }

    fn follow(&self, bus: &str) -> io::Result<Option<Followed>> {
        self.captures.follow(bus)
    }
}

pub struct Interface {
    pub context: Context,
    /// Whether the flag is on.
    pub enabled: bool,
}

impl Interface {
    fn check_enabled(&self) -> Result<(), ApiError> {
        if self.enabled {
            return Ok(());
        }
        Err(ApiError::new(
            ErrorCode::Unsupported,
            "Remote access is disabled in the configuration",
            "Set `net_api = true` in `/etc/interpres/flags.toml` and restart the service.",
        ))
    }
}

fn not_shared() -> ApiError {
    ApiError::new(
        ErrorCode::Unsupported,
        "This computer is not shared",
        "Start sharing first.",
    )
}

#[interface(name = "eco.interpres.Sharing")]
impl Interface {
    /// Lets one computer of the network of an interface look at this one, until the
    /// caller stops or leaves. Returns the only copy of its code.
    async fn start(
        &self,
        interface: String,
        port: u16,
        minutes: u32,
        session: String,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
    ) -> Result<(SharingState, String), ApiError> {
        self.check_enabled()?;
        let context = &self.context;
        context.may_read(connection, &header).await?;
        let sender = sender(&header)?;
        if !session.is_empty() {
            let id = session.clone();
            let found = context.operator.recorder(move |r| r.describe(&id)).await;
            found.map_err(|error| lookup_error(&error))?;
        }
        let place = Place::find(&interface)?;
        let name = rustix::system::uname();
        let shown = Shown {
            state: Arc::clone(&context.state),
            operator: context.operator.clone(),
            captures: context.captures.clone(),
            session: session.clone(),
            seen: Mutex::default(),
            computer: name.nodename().to_string_lossy().into_owned(),
        };
        let sharing = &context.sharing;
        let started = {
            let mut active = sharing.active();
            if active.is_some() {
                return Err(ApiError::new(
                    ErrorCode::Busy,
                    "This computer is already shared",
                    "Stop it first, or create another code.",
                ));
            }
            let changed = Arc::clone(&sharing.changed);
            let server = Server::start(Arc::new(shown), place, port, &session, changed)?;
            let code = server.invite(minutes)?;
            let state = server.state();
            *active = Some((sender.to_string(), server));
            (state, code)
        };
        eprintln!(
            "interpres: this computer can be looked at from the network of {}, at {}",
            started.0.interface, started.0.address
        );
        // It could leave meanwhile, and nothing can stay open.
        let dbus = DBusProxy::new(connection).await?;
        let owner = BusName::from(sender.to_owned());
        if !dbus.name_has_owner(owner).await.unwrap_or(false) {
            sharing.leave(sender.as_str()).await;
        }
        Ok(started)
    }

    /// Another code, for another computer.
    async fn invite(
        &self,
        minutes: u32,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
    ) -> Result<String, ApiError> {
        self.context.may_read(connection, &header).await?;
        let active = self.context.sharing.active();
        let (_, server) = active.as_ref().ok_or_else(not_shared)?;
        server.invite(minutes)
    }

    /// Makes a code useless and closes its connection. Any program of the user can.
    async fn revoke(
        &self,
        number: u32,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
    ) -> Result<(), ApiError> {
        self.context.may_read(connection, &header).await?;
        let active = self.context.sharing.active();
        let (_, server) = active.as_ref().ok_or_else(not_shared)?;
        if server.revoke(number) {
            return Ok(());
        }
        Err(ApiError::new(
            ErrorCode::Unsupported,
            format!("There is no code {number}. It may have expired"),
            "Look at the codes again.",
        ))
    }

    /// Closes the port and every connection. Any program of the user can.
    async fn stop(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
    ) -> Result<(), ApiError> {
        self.context.may_read(connection, &header).await?;
        self.context.sharing.stop().await;
        Ok(())
    }

    /// The interfaces that can be shared now.
    #[allow(clippy::unused_self, reason = "it is a method of the interface")]
    fn get_places(&self) -> Vec<SharingPlace> {
        let places = Place::choices().into_iter();
        let places = places.map(|place| SharingPlace {
            interface: place.interface,
            address: place.address.to_string(),
            tunnel: place.tunnel,
        });
        places.collect()
    }

    /// Whether this computer is shared, where, and who looks at it.
    fn get_state(&self) -> SharingState {
        self.context.sharing.state()
    }

    /// The state changed. It has no code.
    #[zbus(signal)]
    pub async fn state_changed(
        emitter: &SignalEmitter<'_>,
        state: SharingState,
    ) -> zbus::Result<()>;
}
