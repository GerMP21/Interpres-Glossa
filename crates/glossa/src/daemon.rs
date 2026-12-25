// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The connection with the daemon, in its own thread. The thread of the interface
//! never waits for it.

use std::{io, sync::Arc, thread, time::Duration};

use gtk::{glib, prelude::*};
use interpres_client::{
    ApiError, Bridge, BusStatus, Capabilities, Client, ErrorCode, FlagState, SharingState,
};
use tokio::{
    runtime::{self, Handle},
    sync::{Notify, watch},
    task::AbortHandle,
};
use zbus::connection;

/// Time between attempts to connect.
const RETRY: Duration = Duration::from_secs(2);

/// Everything the daemon says about what is connected.
#[derive(Clone, Debug)]
pub struct Equipment {
    pub client: Client,
    /// Changes when the daemon restarts, which releases every bus.
    pub generation: u64,
    pub capabilities: Capabilities,
    pub bridges: Vec<Bridge>,
    pub statuses: Vec<BusStatus>,
    /// Who can look at this computer from another one.
    pub sharing: SharingState,
}

impl Equipment {
    #[must_use]
    pub fn bridge_of(&self, bus: &str) -> Option<&Bridge> {
        let has = |bridge: &&Bridge| bridge.buses.iter().any(|other| other.id == bus);
        self.bridges.iter().find(has)
    }

    #[must_use]
    pub fn status(&self, bus: &str) -> Option<&BusStatus> {
        self.statuses.iter().find(|status| status.bus == bus)
    }

    #[must_use]
    pub fn flag(&self, name: &str) -> Option<FlagState> {
        let flags = &self.capabilities.flags;
        flags.iter().find(|flag| flag.name == name).map(|f| f.state)
    }
}

#[derive(Clone, Debug, Default)]
pub enum State {
    #[default]
    Connecting,
    Connected(Arc<Equipment>),
    /// It cannot be used, and why. Glossa keeps trying.
    Unavailable(ApiError),
}

impl State {
    #[must_use]
    pub fn equipment(&self) -> Option<&Arc<Equipment>> {
        match self {
            Self::Connected(equipment) => Some(equipment),
            _ => None,
        }
    }
}

/// Access to the daemon for the whole interface.
#[derive(Clone)]
pub struct Daemon {
    handle: Handle,
    state: watch::Receiver<State>,
    refresh: Arc<Notify>,
}

impl Daemon {
    /// Starts the thread. Without an address, it uses the system bus.
    ///
    /// # Errors
    ///
    /// Fails if the system does not give a thread.
    pub fn start(address: Option<String>) -> io::Result<Self> {
        let runtime = runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let handle = runtime.handle().clone();
        let (sender, state) = watch::channel(State::default());
        let refresh = Arc::new(Notify::new());
        let refreshed = Arc::clone(&refresh);
        thread::Builder::new()
            .name("daemon".into())
            .spawn(move || runtime.block_on(follow(address, sender, refreshed)))?;
        Ok(Self {
            handle,
            state,
            refresh,
        })
    }

    #[must_use]
    pub fn state(&self) -> State {
        self.state.borrow().clone()
    }

    /// Asks for the whole state again.
    pub fn refresh(&self) {
        self.refresh.notify_one();
    }

    /// Runs `action` in the thread of the daemon.
    ///
    /// # Errors
    ///
    /// Fails if there is no connection or the action fails.
    pub async fn call<T, F, A>(&self, action: F) -> Result<T, ApiError>
    where
        T: Send + 'static,
        F: FnOnce(Client) -> A,
        A: Future<Output = Result<T, ApiError>> + Send + 'static,
    {
        let client = match self.state() {
            State::Connected(equipment) => equipment.client.clone(),
            State::Unavailable(error) => return Err(error),
            State::Connecting => {
                return Err(ApiError::new(
                    ErrorCode::DaemonUnavailable,
                    "There is no connection with the daemon yet",
                    "Try again in a moment.",
                ));
            }
        };
        self.run(action(client)).await
    }

    /// Runs something that does not need the daemon in its thread.
    ///
    /// # Errors
    ///
    /// Fails if the action fails.
    pub async fn run<T: Send + 'static>(
        &self,
        action: impl Future<Output = Result<T, ApiError>> + Send + 'static,
    ) -> Result<T, ApiError> {
        match self.handle.spawn(action).await {
            Ok(result) => result,
            Err(error) => Err(ApiError::new(
                ErrorCode::Internal,
                format!("The request ended by an internal error: {error}"),
                "Report it.",
            )),
        }
    }

    /// Runs something in the thread of the daemon until it ends or is aborted.
    pub fn spawn(&self, task: impl Future<Output = ()> + Send + 'static) -> AbortHandle {
        self.handle.spawn(task).abort_handle()
    }

    /// Like [`Daemon::call`], when nobody waits for the result.
    pub fn send<F, A>(&self, action: F)
    where
        F: FnOnce(Client) -> A,
        A: Future<Output = ()> + Send + 'static,
    {
        if let State::Connected(equipment) = self.state() {
            self.handle.spawn(action(equipment.client.clone()));
        }
    }

    /// Calls `update` now and after each change, while the widget exists.
    pub fn follow<W: IsA<glib::Object>>(&self, widget: &W, update: impl Fn(&W, &State) + 'static) {
        let mut state = self.state.clone();
        let widget = widget.downgrade();
        glib::spawn_future_local(async move {
            loop {
                let now = state.borrow_and_update().clone();
                match widget.upgrade() {
                    Some(widget) => update(&widget, &now),
                    None => return,
                }
                if state.changed().await.is_err() {
                    return;
                }
            }
        });
    }
}

async fn follow(address: Option<String>, sender: watch::Sender<State>, refresh: Arc<Notify>) {
    let mut generation = 0;
    while !sender.is_closed() {
        generation += 1;
        let error = match serve(address.as_deref(), generation, &sender, &refresh).await {
            Ok(never) => match never {},
            Err(error) => error,
        };
        sender.send_if_modified(|state| {
            let known = matches!(state, State::Unavailable(old) if old.code == error.code);
            *state = State::Unavailable(error);
            !known
        });
        tokio::time::sleep(RETRY).await;
    }
}

/// Keeps the state up to date until the connection fails.
async fn serve(
    address: Option<&str>,
    generation: u64,
    sender: &watch::Sender<State>,
    refresh: &Notify,
) -> Result<std::convert::Infallible, ApiError> {
    let client = match address {
        None => Client::connect().await?,
        Some(address) => {
            let connection = connection::Builder::address(address).build().await?;
            Client::with_connection(&connection).await?
        }
    };
    let mut changes = client.watch().await?;
    let mut states = client.watch_states().await?;
    let mut power = client.watch_power().await?;
    let mut sharing = client.watch_sharing().await?;
    loop {
        // Always the whole state, so that a lost change does not matter.
        let capabilities = client.capabilities().await?;
        let equipment = Equipment {
            generation,
            bridges: capabilities.bridges.clone(),
            statuses: capabilities.status.clone(),
            sharing: client.sharing_state().await?,
            capabilities,
            client: client.clone(),
        };
        sender.send_replace(State::Connected(Arc::new(equipment)));
        tokio::select! {
            change = changes.next() => { change?; }
            change = states.next() => { change?; }
            warning = power.next() => { warning?; }
            state = sharing.next() => { state?; }
            () = refresh.notified() => {}
        }
    }
}
