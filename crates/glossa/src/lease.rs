// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Exclusive use of a bus while a page needs it.

use std::cell::{Cell, RefCell};

use interpres_client::{ApiError, VoltageCheck};
use tokio::sync::Mutex;

use crate::daemon::Daemon;

/// The bus is taken when it is first needed, and released when this is dropped.
pub struct Lease {
    daemon: Daemon,
    bus: String,
    /// Only one request at a time.
    asking: Mutex<()>,
    /// Connection in which the bus was taken.
    holds: Cell<Option<u64>>,
    voltage: RefCell<Option<VoltageCheck>>,
}

impl Lease {
    #[must_use]
    pub fn new(daemon: &Daemon, bus: &str) -> Self {
        Self {
            daemon: daemon.clone(),
            bus: bus.into(),
            asking: Mutex::default(),
            holds: Cell::default(),
            voltage: RefCell::default(),
        }
    }

    #[must_use]
    pub fn daemon(&self) -> &Daemon {
        &self.daemon
    }

    #[must_use]
    pub fn bus(&self) -> &str {
        &self.bus
    }

    fn generation(&self) -> Option<u64> {
        self.daemon.state().equipment().map(|e| e.generation)
    }

    /// Whether this page has the bus.
    #[must_use]
    pub fn is_held(&self) -> bool {
        self.holds.get().is_some() && self.holds.get() == self.generation()
    }

    /// What was declared about the circuit, which ends with the lease.
    #[must_use]
    pub fn voltage(&self) -> Option<VoltageCheck> {
        self.voltage.borrow().clone().filter(|_| self.is_held())
    }

    /// Takes the bus, unless this page already has it.
    ///
    /// # Errors
    ///
    /// Fails if another program has it or it does not exist.
    pub async fn take(&self) -> Result<(), ApiError> {
        // Two buttons at once must not ask twice.
        let _alone = self.asking.lock().await;
        let generation = self.generation();
        if self.is_held() {
            return Ok(());
        }
        let bus = self.bus.clone();
        self.daemon
            .call(|client| async move { client.acquire(&bus).await })
            .await?;
        self.holds.set(generation);
        self.voltage.take();
        self.daemon.refresh();
        Ok(())
    }

    /// The daemon does not consider the bus ours any more, for example because the
    /// bridge was disconnected. What was declared about the circuit ends too.
    pub fn forget(&self) {
        self.holds.set(None);
    }

    /// Gives the bus back. The next use takes it again.
    ///
    /// # Errors
    ///
    /// Fails if an output could not return to input.
    pub async fn release(&self) -> Result<(), ApiError> {
        let _alone = self.asking.lock().await;
        if !self.is_held() {
            return Ok(());
        }
        self.holds.set(None);
        let bus = self.bus.clone();
        let done = self
            .daemon
            .call(|client| async move { client.release(&bus).await })
            .await;
        self.daemon.refresh();
        done
    }

    /// Declares the voltage of the circuit.
    ///
    /// # Errors
    ///
    /// Fails if the bus cannot be taken or the value is not valid.
    pub async fn declare(&self, millivolts: u32) -> Result<VoltageCheck, ApiError> {
        self.take().await?;
        let bus = self.bus.clone();
        let check = self
            .daemon
            .call(|client| async move { client.declare_voltage(&bus, millivolts).await })
            .await?;
        self.voltage.replace(Some(check.clone()));
        Ok(check)
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        if self.is_held() {
            let (bus, daemon) = (self.bus.clone(), self.daemon.clone());
            self.daemon.send(|client| async move {
                let _ = client.release(&bus).await;
                daemon.refresh();
            });
        }
    }
}
