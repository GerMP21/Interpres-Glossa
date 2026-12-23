// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: GPL-3.0-or-later

//! Errors with a stable code, shared by the daemon and its clients.

use std::fmt;

use zbus::{DBusError, Message, fdo, message::Header, names::ErrorName};

/// Stable identifier of an error. Clients may depend on it; the text may change.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ErrorCode {
    /// The daemon is not running or cannot be reached.
    DaemonUnavailable,
    /// The daemon uses another major API version.
    IncompatibleVersion,
    /// Any failure without a more specific code.
    Internal,
}

impl ErrorCode {
    const ALL: [Self; 3] = [
        Self::DaemonUnavailable,
        Self::IncompatibleVersion,
        Self::Internal,
    ];

    /// Name used in JSON output and documentation.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::DaemonUnavailable => "daemon_unavailable",
            Self::IncompatibleVersion => "incompatible_version",
            Self::Internal => "internal",
        }
    }

    /// Error name used on D-Bus.
    #[must_use]
    pub fn dbus_name(self) -> &'static str {
        match self {
            Self::DaemonUnavailable => "eco.interpres.Error.DaemonUnavailable",
            Self::IncompatibleVersion => "eco.interpres.Error.IncompatibleVersion",
            Self::Internal => "eco.interpres.Error.Internal",
        }
    }
}

/// An error that says what failed, on which bus and what to do about it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ApiError {
    pub code: ErrorCode,
    /// Bus where it happened, if any.
    pub bus: Option<String>,
    pub message: String,
    /// What the user can do about it.
    pub action: String,
}

impl ApiError {
    pub fn new(code: ErrorCode, message: impl Into<String>, action: impl Into<String>) -> Self {
        Self {
            code,
            bus: None,
            message: message.into(),
            action: action.into(),
        }
    }

    #[must_use]
    pub fn on_bus(mut self, bus: impl Into<String>) -> Self {
        self.bus = Some(bus.into());
        self
    }
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(bus) = &self.bus {
            write!(f, "{bus}: ")?;
        }
        write!(f, "{}. {}", self.message, self.action)
    }
}

impl std::error::Error for ApiError {}

// The body is (message, bus, action), with an empty bus when there is none.
// D-Bus tools show the first string as the error's description.
impl DBusError for ApiError {
    fn create_reply(&self, call: &Header<'_>) -> zbus::Result<Message> {
        Message::error(call, self.name()).build(&(
            &self.message,
            self.bus.as_deref().unwrap_or_default(),
            &self.action,
        ))
    }

    fn name(&self) -> ErrorName<'_> {
        ErrorName::from_static_str_unchecked(self.code.dbus_name())
    }

    fn description(&self) -> Option<&str> {
        Some(&self.message)
    }
}

impl From<zbus::Error> for ApiError {
    fn from(error: zbus::Error) -> Self {
        if let zbus::Error::MethodError(name, _, reply) = &error {
            let code = ErrorCode::ALL
                .into_iter()
                .find(|code| code.dbus_name() == name.as_str());
            if let Some(code) = code
                && let Ok((message, bus, action)) =
                    reply.body().deserialize::<(String, String, String)>()
            {
                let bus = (!bus.is_empty()).then_some(bus);
                return Self {
                    code,
                    bus,
                    message,
                    action,
                };
            }
        }
        let no_answer = match &error {
            zbus::Error::FDO(error) => matches!(
                **error,
                fdo::Error::ServiceUnknown(_)
                    | fdo::Error::NameHasNoOwner(_)
                    | fdo::Error::NoReply(_)
            ),
            // The connection failed or the time limit passed.
            zbus::Error::InputOutput(_) => true,
            _ => false,
        };
        if no_answer {
            return Self::new(
                ErrorCode::DaemonUnavailable,
                format!("The Interpres daemon did not answer: {error}"),
                "Check it with `systemctl status interpres`.",
            );
        }
        Self::new(
            ErrorCode::Internal,
            format!("D-Bus communication failed: {error}"),
            "Check the daemon's log with `journalctl -u interpres`.",
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn over_dbus(error: &ApiError) -> ApiError {
        let call = Message::method_call("/", "Test")
            .build(&())
            .expect("the call builds");
        let reply = error.create_reply(&call.header()).expect("it replies");
        ApiError::from(zbus::Error::from(reply))
    }

    #[test]
    fn every_error_survives_dbus() {
        for code in ErrorCode::ALL {
            let error = ApiError::new(code, "No answer from 0x76", "Check the wiring.");
            assert_eq!(over_dbus(&error), error);
            let error = error.on_bus("i2c0");
            assert_eq!(over_dbus(&error), error);
        }
    }

    #[test]
    fn dbus_names_are_valid_and_use_the_bus_name() {
        for code in ErrorCode::ALL {
            let name = code.dbus_name();
            assert!(ErrorName::try_from(name).is_ok(), "{name}");
            assert!(name.starts_with(&format!("{}.Error.", crate::BUS_NAME)));
        }
    }

    #[test]
    fn text_names_the_bus_and_the_action() {
        let error = ApiError::new(ErrorCode::Internal, "It failed", "Try this.").on_bus("i2c0");
        assert_eq!(error.to_string(), "i2c0: It failed. Try this.");
    }
}
