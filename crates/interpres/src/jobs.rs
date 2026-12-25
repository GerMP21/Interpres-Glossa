// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Work that takes a bus for a long time, such as the copy of a memory. It can be
//! watched and stopped from other requests.

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
};

use interpres_client::{ApiError, ErrorCode};
use tokio::sync::watch;

type Shared<P> = Arc<Mutex<HashMap<String, Arc<Control<P>>>>>;

/// Work in progress of one kind, one for each bus at most.
#[derive(Clone)]
pub struct Jobs<P> {
    /// What the user reads when a bus is taken.
    busy: &'static str,
    running: Shared<P>,
}

#[derive(Default)]
struct Control<P> {
    stopped: AtomicBool,
    progress: Mutex<P>,
    /// Its other side is closed when the work ends.
    alive: watch::Sender<()>,
}

/// A panic elsewhere does not make the content invalid.
pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl<P: Copy + Default> Jobs<P> {
    #[must_use]
    pub fn new(busy: &'static str) -> Self {
        Self {
            busy,
            running: Arc::default(),
        }
    }

    fn taken(&self, bus: &str) -> ApiError {
        let action = "Wait until it ends, or stop it.";
        ApiError::new(ErrorCode::Busy, self.busy, action).on_bus(bus)
    }

    /// Reserves a bus until the result is dropped.
    ///
    /// # Errors
    ///
    /// Fails if it is already reserved.
    pub fn start(&self, bus: &str) -> Result<Running<P>, ApiError> {
        let mut running = lock(&self.running);
        if running.contains_key(bus) {
            return Err(self.taken(bus));
        }
        let control = Arc::new(Control::default());
        running.insert(bus.into(), Arc::clone(&control));
        Ok(Running {
            all: Arc::clone(&self.running),
            bus: bus.into(),
            control,
        })
    }

    /// # Errors
    ///
    /// Fails if the bus is reserved.
    pub fn check_free(&self, bus: &str) -> Result<(), ApiError> {
        if lock(&self.running).contains_key(bus) {
            return Err(self.taken(bus));
        }
        Ok(())
    }

    /// The default if nothing is running.
    #[must_use]
    pub fn progress(&self, bus: &str) -> P {
        let running = lock(&self.running);
        let control = running.get(bus);
        control
            .map(|control| *lock(&control.progress))
            .unwrap_or_default()
    }

    /// Ends the work on a bus, if any, and waits until it is recorded.
    pub async fn stop(&self, bus: &str) {
        let mut ended = {
            let running = lock(&self.running);
            let Some(control) = running.get(bus) else {
                return;
            };
            control.stopped.store(true, Ordering::Release);
            control.alive.subscribe()
        };
        // It never sends anything: this ends when the work does.
        while ended.changed().await.is_ok() {}
    }
}

/// A reserved bus.
pub struct Running<P> {
    all: Shared<P>,
    bus: String,
    control: Arc<Control<P>>,
}

impl<P> Running<P> {
    /// Whether somebody asked to end it.
    #[must_use]
    pub fn is_stopped(&self) -> bool {
        self.control.stopped.load(Ordering::Acquire)
    }

    pub fn progress(&self) -> MutexGuard<'_, P> {
        lock(&self.control.progress)
    }
}

impl<P> Drop for Running<P> {
    fn drop(&mut self) {
        lock(&self.all).remove(&self.bus);
    }
}
