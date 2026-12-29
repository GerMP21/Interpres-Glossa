// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! A stand-in for polkit that answers what the test decides.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use zbus::{OwnedVariant, interface};

use crate::Bus;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Answer {
    Allow,
    Decline,
    /// Somebody should be asked, but no agent is running.
    NoAgent,
    /// Nobody answers until the test changes it.
    Waits,
}

struct State {
    write: Answer,
    questions: Vec<(String, HashMap<String, String>)>,
    agents: usize,
}

/// Allows everything until told otherwise. It lives as long as the test.
#[derive(Clone)]
pub struct Polkit(Arc<Mutex<State>>);

type Reply = (bool, bool, HashMap<String, String>);

#[interface(name = "org.freedesktop.PolicyKit1.Authority")]
impl Polkit {
    async fn check_authorization(
        &self,
        _subject: (String, HashMap<String, OwnedVariant>),
        action: String,
        details: HashMap<String, String>,
        _flags: u32,
        _cancellation: String,
    ) -> (Reply,) {
        while action != "eco.interpres.read" && self.state().write == Answer::Waits {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        let mut state = self.state();
        let answer = if action == "eco.interpres.read" {
            Answer::Allow
        } else {
            state.write
        };
        state.questions.push((action, details));
        let authorized = answer == Answer::Allow;
        ((authorized, answer == Answer::NoAgent, HashMap::new()),)
    }

    fn cancel_check_authorization(&self, _cancellation: String) {}

    fn register_authentication_agent_with_options(
        &self,
        subject: (String, HashMap<String, OwnedVariant>),
        _locale: String,
        _path: String,
        _options: HashMap<String, OwnedVariant>,
    ) -> zbus::fdo::Result<()> {
        // The real one, seen in version 128, takes no others.
        if !["unix-process", "unix-session"].contains(&subject.0.as_str()) {
            return Err(zbus::fdo::Error::Failed(format!("subject {}", subject.0)));
        }
        self.state().agents += 1;
        Ok(())
    }

    fn unregister_authentication_agent(
        &self,
        _subject: (String, HashMap<String, OwnedVariant>),
        _path: String,
    ) {
    }

    #[zbus(property)]
    fn backend_name(&self) -> &str {
        "test"
    }

    #[zbus(property)]
    fn backend_version(&self) -> &str {
        "1"
    }

    #[zbus(property)]
    fn backend_features(&self) -> u32 {
        1
    }
}

#[allow(clippy::missing_panics_doc, reason = "tests fail by panicking")]
impl Polkit {
    pub async fn start(bus: &Bus) -> Self {
        let polkit = Self(Arc::new(Mutex::new(State {
            write: Answer::Allow,
            questions: Vec::new(),
            agents: 0,
        })));
        let connection = zbus::connection::Builder::address(bus.address())
            .serve_at("/org/freedesktop/PolicyKit1/Authority", polkit.clone())
            .name("org.freedesktop.PolicyKit1")
            .build()
            .await
            .expect("the bus lets polkit have its name");
        // The object server keeps this copy, and the task keeps the connection.
        tokio::spawn(async move {
            connection.closed().await;
        });
        polkit
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Changes the answer to writes and to Modbus requests. Reads are always allowed.
    pub fn answer(&self, answer: Answer) {
        self.state().write = answer;
    }

    /// Details of each confirmation that was asked for, except those of reads.
    #[must_use]
    pub fn confirmations(&self) -> Vec<HashMap<String, String>> {
        let state = self.state();
        let writes = state.questions.iter();
        writes
            .filter(|(action, _)| action != "eco.interpres.read")
            .map(|(_, details)| details.clone())
            .collect()
    }

    /// How many agents were registered.
    #[must_use]
    pub fn agents(&self) -> usize {
        self.state().agents
    }
}
