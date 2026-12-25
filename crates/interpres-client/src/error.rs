// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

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
    /// The user may not do this.
    PermissionDenied,
    /// The bus does not exist.
    UnknownBus,
    /// The client operated a bus that it does not have.
    NotAcquired,
    /// Another client or program uses the bus.
    Busy,
    /// The bus still runs an operation that timed out.
    Degraded,
    /// The bridge cannot do what was requested. Nothing was sent.
    Unsupported,
    /// No device answered.
    NoResponse,
    /// There was no result in time. The outcome is unknown.
    Timeout,
    /// The bridge was disconnected.
    Disconnected,
    /// The operation could not be recorded in the session.
    NotRecorded,
    /// A session with a name is already open.
    SessionOpen,
    /// The voltage of the circuit was not declared. Nothing was sent.
    VoltageRequired,
    /// The write needs its own confirmation. Nothing was sent.
    ConfirmationRequired,
    /// The kernel reported another failure.
    BusFailure,
    /// Any failure without a more specific code.
    Internal,
}

impl ErrorCode {
    /// Every code.
    pub const ALL: [Self; 17] = [
        Self::DaemonUnavailable,
        Self::IncompatibleVersion,
        Self::PermissionDenied,
        Self::UnknownBus,
        Self::NotAcquired,
        Self::Busy,
        Self::Degraded,
        Self::Unsupported,
        Self::NoResponse,
        Self::Timeout,
        Self::Disconnected,
        Self::NotRecorded,
        Self::SessionOpen,
        Self::VoltageRequired,
        Self::ConfirmationRequired,
        Self::BusFailure,
        Self::Internal,
    ];

    /// Name used in JSON output and documentation.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::DaemonUnavailable => "daemon_unavailable",
            Self::IncompatibleVersion => "incompatible_version",
            Self::PermissionDenied => "permission_denied",
            Self::UnknownBus => "unknown_bus",
            Self::NotAcquired => "not_acquired",
            Self::Busy => "busy",
            Self::Degraded => "degraded",
            Self::Unsupported => "unsupported",
            Self::NoResponse => "no_response",
            Self::Timeout => "timeout",
            Self::Disconnected => "disconnected",
            Self::NotRecorded => "not_recorded",
            Self::SessionOpen => "session_open",
            Self::VoltageRequired => "voltage_required",
            Self::ConfirmationRequired => "confirmation_required",
            Self::BusFailure => "bus_failure",
            Self::Internal => "internal",
        }
    }

    /// Error name used on D-Bus.
    #[must_use]
    pub fn dbus_name(self) -> &'static str {
        match self {
            Self::DaemonUnavailable => "eco.interpres.Error.DaemonUnavailable",
            Self::IncompatibleVersion => "eco.interpres.Error.IncompatibleVersion",
            Self::PermissionDenied => "eco.interpres.Error.PermissionDenied",
            Self::UnknownBus => "eco.interpres.Error.UnknownBus",
            Self::NotAcquired => "eco.interpres.Error.NotAcquired",
            Self::Busy => "eco.interpres.Error.Busy",
            Self::Degraded => "eco.interpres.Error.Degraded",
            Self::Unsupported => "eco.interpres.Error.Unsupported",
            Self::NoResponse => "eco.interpres.Error.NoResponse",
            Self::Timeout => "eco.interpres.Error.Timeout",
            Self::Disconnected => "eco.interpres.Error.Disconnected",
            Self::NotRecorded => "eco.interpres.Error.NotRecorded",
            Self::SessionOpen => "eco.interpres.Error.SessionOpen",
            Self::VoltageRequired => "eco.interpres.Error.VoltageRequired",
            Self::ConfirmationRequired => "eco.interpres.Error.ConfirmationRequired",
            Self::BusFailure => "eco.interpres.Error.BusFailure",
            Self::Internal => "eco.interpres.Error.Internal",
        }
    }
}

/// An error that says what failed, on which bus and what to do about it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ApiError {
    /// Which kind of failure it is.
    pub code: ErrorCode,
    /// Bus where it happened, if any.
    pub bus: Option<String>,
    /// What happened, for a person.
    pub message: String,
    /// What the user can do about it.
    pub action: String,
    /// The kernel's error number, if it comes from the kernel.
    pub errno: Option<i32>,
}

impl ApiError {
    /// An error of no bus in particular, without a number of the kernel.
    pub fn new(code: ErrorCode, message: impl Into<String>, action: impl Into<String>) -> Self {
        Self {
            code,
            bus: None,
            message: message.into(),
            action: action.into(),
            errno: None,
        }
    }

    /// The same error, on a bus.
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

// The body is (message, bus, action, errno), with an empty bus or 0 for none.
// D-Bus tools show the first string as the error's description.
impl DBusError for ApiError {
    fn create_reply(&self, call: &Header<'_>) -> zbus::Result<Message> {
        Message::error(call, self.name()).build(&(
            &self.message,
            self.bus.as_deref().unwrap_or_default(),
            &self.action,
            self.errno.unwrap_or_default(),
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
                && let Ok((message, bus, action, errno)) =
                    reply.body().deserialize::<(String, String, String, i32)>()
            {
                let bus = (!bus.is_empty()).then_some(bus);
                return Self {
                    code,
                    bus,
                    message,
                    action,
                    errno: (errno != 0).then_some(errno),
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
                "Start it with `sudo systemctl start interpres`.",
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
            let mut error = error.on_bus("i2c0");
            error.errno = Some(121);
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
    fn the_document_lists_every_error() {
        let document = include_str!("../../../docs/errors.md");
        for code in ErrorCode::ALL {
            let row = format!("| `{}` | `{}` |", code.as_str(), code.dbus_name());
            assert!(
                document.contains(&row),
                "missing from docs/errors.md: {row}"
            );
        }
    }

    #[test]
    fn text_names_the_bus_and_the_action() {
        let error = ApiError::new(ErrorCode::Internal, "It failed", "Try this.").on_bus("i2c0");
        assert_eq!(error.to_string(), "i2c0: It failed. Try this.");
    }
}
