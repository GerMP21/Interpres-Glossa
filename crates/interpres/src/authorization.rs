// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The only point that allows operations. Polkit decides; the daemon remembers
//! who may write until the client or the session ends.

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use interpres_client::{ApiError, ErrorCode};
use tokio::time::timeout;
use zbus::{Connection, message::Header};
use zbus_polkit::policykit1::{AuthorityProxy, CheckAuthorizationFlags, Subject};

/// Taking a bus to read from it, and controlling sessions.
pub const READ: &str = "eco.interpres.read";
/// Changing a circuit.
pub const WRITE: &str = "eco.interpres.write";

/// Sending Modbus requests that read.
pub const MODBUS_READ: &str = "eco.interpres.modbus-read";

/// The same over the network, where nobody can be listened to first.
pub const MODBUS_TCP_READ: &str = "eco.interpres.modbus-tcp-read";

/// How long the user has to answer.
const ANSWER_LIMIT: Duration = Duration::from_secs(120);

/// Proof that a write was authorized. Only this module can create one, and
/// whatever changes a circuit asks for it.
#[derive(Debug)]
pub struct WritePermit {
    bus: String,
    session: String,
    voltage_mv: Option<u32>,
}

impl WritePermit {
    #[must_use]
    pub fn bus(&self) -> &str {
        &self.bus
    }

    /// The permit is useless in any other session.
    #[must_use]
    pub fn session(&self) -> &str {
        &self.session
    }

    /// What the user declared about the circuit, if there is one.
    #[must_use]
    pub fn voltage_mv(&self) -> Option<u32> {
        self.voltage_mv
    }

    #[cfg(test)]
    pub(crate) fn for_tests(bus: &str, session: &str) -> Self {
        Self {
            bus: bus.into(),
            session: session.into(),
            voltage_mv: Some(3300),
        }
    }
}

/// The user allowed Modbus requests on one port or device, until it closes. It is separate
/// from the permission to write, so neither one gives the other.
#[derive(Debug)]
pub struct RequestPermission {
    bus: String,
    session: String,
    /// Nothing over the network, which has no voltage.
    voltage_mv: Option<u32>,
}

impl RequestPermission {
    /// The permit of one request.
    #[must_use]
    pub fn permit(&self) -> WritePermit {
        WritePermit {
            bus: self.bus.clone(),
            session: self.session.clone(),
            voltage_mv: self.voltage_mv,
        }
    }
}

/// Proof that the user may subscribe to a BLE characteristic, which writes one
/// descriptor of the device. It is not a permit to write anything else.
#[cfg(feature = "ble")]
#[derive(Debug)]
pub struct SubscriptionPermit(WritePermit);

#[cfg(feature = "ble")]
impl SubscriptionPermit {
    /// Only to record the intent.
    pub(crate) fn permit(&self) -> &WritePermit {
        &self.0
    }
}

/// The user may ask the LoRa board in one port for its state. It cannot be used for
/// anything else.
#[cfg(feature = "lora-sensors")]
#[derive(Debug)]
pub struct BoardPermission(WritePermit);

#[cfg(feature = "lora-sensors")]
impl BoardPermission {
    /// The permit to open the port.
    #[must_use]
    pub fn permit(self) -> WritePermit {
        self.0
    }
}

/// Asks polkit and remembers who may write.
#[derive(Clone, Default)]
pub struct Authorizer {
    /// Session in which each client was allowed to write.
    grants: Arc<Mutex<HashMap<String, String>>>,
    questions: Arc<AtomicU64>,
}

impl Authorizer {
    fn grants(&self) -> MutexGuard<'_, HashMap<String, String>> {
        self.grants.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Forgets a client that left.
    pub fn forget(&self, client: &str) {
        self.grants().remove(client);
    }

    /// Allows a write, asking the user the first time in each session. The voltage is
    /// needed if it drives a circuit.
    ///
    /// # Errors
    ///
    /// Fails if the user declines, does not answer or cannot be asked.
    pub async fn permit(
        &self,
        connection: &Connection,
        header: &Header<'_>,
        label: &str,
        bus: &str,
        voltage_mv: Option<u32>,
        session: String,
    ) -> Result<WritePermit, ApiError> {
        let client = header.sender().map(ToString::to_string).unwrap_or_default();
        let granted = self.grants().get(&client) == Some(&session);
        if !granted {
            let details = HashMap::from([("client", label), ("bus", bus)]);
            self.check(connection, header, WRITE, &details)
                .await
                .map_err(|error| error.on_bus(bus))?;
            self.grants().insert(client, session.clone());
        }
        Ok(WritePermit {
            bus: bus.into(),
            session,
            voltage_mv,
        })
    }

    /// Allows Modbus requests on a port. It always asks the user.
    ///
    /// # Errors
    ///
    /// Fails if the user declines, does not answer or cannot be asked.
    pub async fn permit_requests(
        &self,
        connection: &Connection,
        header: &Header<'_>,
        label: &str,
        bus: &str,
        voltage_mv: u32,
        session: String,
    ) -> Result<RequestPermission, ApiError> {
        let details = HashMap::from([("client", label), ("bus", bus)]);
        self.check(connection, header, MODBUS_READ, &details)
            .await
            .map_err(|error| error.on_bus(bus))?;
        Ok(RequestPermission {
            bus: bus.into(),
            session,
            voltage_mv: Some(voltage_mv),
        })
    }

    /// Allows Modbus requests to one unit of a network device. It always asks the user.
    ///
    /// # Errors
    ///
    /// Fails if the user declines, does not answer or cannot be asked.
    pub async fn permit_network_requests(
        &self,
        connection: &Connection,
        header: &Header<'_>,
        label: &str,
        bus: &str,
        unit: u8,
        session: String,
    ) -> Result<RequestPermission, ApiError> {
        let unit = unit.to_string();
        let details = HashMap::from([("client", label), ("bus", bus), ("unit", &*unit)]);
        self.check(connection, header, MODBUS_TCP_READ, &details)
            .await
            .map_err(|error| error.on_bus(bus))?;
        Ok(RequestPermission {
            bus: bus.into(),
            session,
            voltage_mv: None,
        })
    }

    /// Allows a subscription to a characteristic. It changes no value of the device,
    /// so it needs the same permission as a read.
    ///
    /// # Errors
    ///
    /// Fails if the user may not read.
    #[cfg(feature = "ble")]
    pub async fn permit_subscription(
        &self,
        connection: &Connection,
        header: &Header<'_>,
        bus: &str,
        session: String,
    ) -> Result<SubscriptionPermit, ApiError> {
        self.check(connection, header, READ, &HashMap::new())
            .await
            .map_err(|error| error.on_bus(bus))?;
        Ok(SubscriptionPermit(WritePermit {
            bus: bus.into(),
            session,
            voltage_mv: None,
        }))
    }

    /// Allows asking a LoRa board for its state. It changes nothing of the board and
    /// drives no circuit, so it needs the same permission as a read.
    ///
    /// # Errors
    ///
    /// Fails if the user may not read.
    #[cfg(feature = "lora-sensors")]
    pub async fn permit_board(
        &self,
        connection: &Connection,
        header: &Header<'_>,
        bus: &str,
        session: String,
    ) -> Result<BoardPermission, ApiError> {
        self.check(connection, header, READ, &HashMap::new())
            .await
            .map_err(|error| error.on_bus(bus))?;
        Ok(BoardPermission(WritePermit {
            bus: bus.into(),
            session,
            voltage_mv: None,
        }))
    }

    /// Asks polkit whether the sender of a message may do something.
    ///
    /// # Errors
    ///
    /// Fails unless polkit answers that it may.
    pub async fn check(
        &self,
        connection: &Connection,
        header: &Header<'_>,
        action: &str,
        details: &HashMap<&str, &str>,
    ) -> Result<(), ApiError> {
        let unavailable = |error: &dyn std::fmt::Display| {
            denied(
                format!("The system could not be asked for permission: {error}"),
                "Check that polkit is installed and running.",
            )
        };
        // The D-Bus name identifies the client. A process number can be reused.
        let subject =
            Subject::new_for_message_header(header).map_err(|error| unavailable(&error))?;
        let polkit = AuthorityProxy::new(connection)
            .await
            .map_err(|error| unavailable(&error))?;
        let question = self.questions.fetch_add(1, Ordering::Relaxed);
        let question = format!("interpres-{question}");
        let answer = polkit.check_authorization(
            &subject,
            action,
            details,
            CheckAuthorizationFlags::ALLOW_USER_INTERACTION,
            &question,
        );
        let Ok(answer) = timeout(ANSWER_LIMIT, answer).await else {
            // Closes the dialog. If this fails, its answer is ignored anyway.
            let _ = polkit.cancel_check_authorization(&question).await;
            return Err(denied(
                format!(
                    "Nobody answered the confirmation in {} s",
                    ANSWER_LIMIT.as_secs()
                ),
                "Try again and answer it.",
            ));
        };
        let answer = answer.map_err(|error| unavailable(&error))?;
        if answer.is_authorized {
            return Ok(());
        }
        if answer.is_challenge {
            return Err(denied(
                "This needs a confirmation, but there is no program to ask for it".into(),
                "Run it in a terminal, or start a polkit agent. See `docs/security.md`.",
            ));
        }
        Err(denied(
            "The confirmation was declined, or this user is not allowed".into(),
            "Try again and accept it, or ask the administrator.",
        ))
    }
}

fn denied(message: String, action: &str) -> ApiError {
    ApiError::new(ErrorCode::PermissionDenied, message, action)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_policy_defines_what_the_daemon_asks_for() {
        let policy = include_str!("../../../packaging/polkit/eco.interpres.policy");
        for action in [READ, WRITE, MODBUS_READ, MODBUS_TCP_READ] {
            assert!(policy.contains(&format!("<action id=\"{action}\">")));
        }
        assert_eq!(policy.matches("<action ").count(), 4);
        // Without an owner, polkit rejects questions with details from the daemon.
        let owner = "policykit.owner\">unix-user:interpres<";
        assert_eq!(policy.matches(owner).count(), 4);
        // The message shows who writes and where.
        assert!(policy.contains("$(client)") && policy.contains("$(bus)"));
    }
}
