// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What the daemon and another computer say to each other: JSON-RPC 2.0 over a
//! WebSocket with TLS, described in `docs/remote-access.md`. There is nothing to
//! operate the equipment.

use std::{
    fmt::{self, Write as _},
    net::SocketAddr,
    str::FromStr,
};

use serde::{Deserialize, Serialize};

use crate::{
    ApiError, Bridge, BusStatus, ErrorCode, RecordFilter, SessionInfo, StreamKind, Version,
};

/// Version of these messages.
/// Reason in the last message of a connection that the other computer ended on
/// purpose: a code that is not valid any more, or nothing shared. It is not tried again.
pub const REMOTE_ENDED: u16 = 4001;
/// Version of the remote protocol.
pub const REMOTE_VERSION: Version = Version { major: 1, minor: 0 };
/// Port where the daemon listens, unless another one is chosen.
pub const REMOTE_PORT: u16 = 47_373;

const SCHEME: &str = "interpres://";

/// Everything that another computer needs to connect. Whoever has it can look, so it
/// is never written to a log.
#[derive(Clone, Eq, PartialEq)]
pub struct Invitation {
    /// Where the other computer listens.
    pub address: SocketAddr,
    /// The secret that allows looking at it.
    pub token: [u8; 32],
    /// SHA-256 of the certificate.
    pub fingerprint: [u8; 32],
}

impl fmt::Debug for Invitation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Invitation({}, ..)", self.address)
    }
}

impl fmt::Display for Invitation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (token, fingerprint) = (hex(&self.token), hex(&self.fingerprint));
        write!(f, "{SCHEME}{token}@{}/{fingerprint}", self.address)
    }
}

impl FromStr for Invitation {
    type Err = ApiError;

    fn from_str(text: &str) -> Result<Self, ApiError> {
        let parse = || {
            let rest = text.trim().strip_prefix(SCHEME)?;
            let (token, rest) = rest.split_once('@')?;
            let (address, fingerprint) = rest.split_once('/')?;
            Some(Self {
                address: address.parse().ok()?,
                token: unhex(token)?,
                fingerprint: unhex(fingerprint)?,
            })
        };
        parse().ok_or_else(|| {
            ApiError::new(
                ErrorCode::Unsupported,
                "That is not a complete code of Interpres",
                "Copy all of it, from `interpres://` to the end.",
            )
        })
    }
}

/// Bytes as hexadecimal digits.
#[must_use]
pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut text, byte| {
        // Writing to a `String` cannot fail.
        let _ = write!(text, "{byte:02x}");
        text
    })
}

fn unhex(text: &str) -> Option<[u8; 32]> {
    if text.len() != 64 || !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let mut bytes = [0; 32];
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[index * 2..][..2], 16).ok()?;
    }
    Some(bytes)
}

/// A bus that is being listened to.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct RemoteCapture {
    /// Its identifier.
    pub bus: String,
    /// What its records are.
    pub kind: StreamKind,
    /// Different for each capture, even of the same bus.
    pub capture: u64,
}

/// What another computer knows about this one. It is sent again when it changes.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct RemoteState {
    /// Version of the remote protocol of that computer.
    pub version: Version,
    /// Version of its program.
    pub program_version: String,
    /// Name of the computer that is being looked at.
    pub computer: String,
    /// The bridges that are connected to it.
    pub bridges: Vec<Bridge>,
    /// State of every bus.
    pub status: Vec<BusStatus>,
    /// The session that is shown, if there is one.
    pub session: Option<SessionInfo>,
    /// What is being listened to now.
    pub captures: Vec<RemoteCapture>,
}

/// What `get_records` needs.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RecordsRequest {
    /// Its identifier.
    pub session: String,
    /// Number of the last record that is not needed, or 0 from the start.
    pub after: u64,
    /// How many at most.
    pub count: u32,
    /// Which ones.
    pub filter: RecordFilter,
}

/// What `subscribe` needs.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SubscribeRequest {
    /// Its identifier.
    pub bus: String,
}

/// The answer of `subscribe`. Each binary message starts with the number of the
/// subscription, of 32 bits, and continues as a packet of `docs/stream.md`.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Subscribed {
    /// Number that starts each of its messages.
    pub subscription: u32,
    /// Which capture it is, as in [`RemoteCapture`].
    pub capture: u64,
    /// Number of the next record, so that a client that returns knows what it lost.
    pub sequence: u64,
}

/// Messages of JSON-RPC 2.0.
pub mod rpc {
    use serde_json::{Value, json};

    use crate::{ApiError, ErrorCode};

    /// It is not JSON.
    pub const PARSE_ERROR: i64 = -32_700;
    /// It is JSON, but not a request.
    pub const INVALID_REQUEST: i64 = -32_600;
    /// There is no such method.
    pub const METHOD_NOT_FOUND: i64 = -32_601;
    /// The method does not accept those parameters.
    pub const INVALID_PARAMS: i64 = -32_602;
    /// An error of Interpres, whose `data` has every field of [`ApiError`].
    pub const FAILED: i64 = -32_000;

    /// The `error` of an answer.
    #[must_use]
    pub fn error(code: i64, message: &str) -> Value {
        json!({ "code": code, "message": message })
    }

    /// The `error` of an answer that carries one of Interpres.
    #[must_use]
    pub fn failure(error: &ApiError) -> Value {
        json!({
            "code": FAILED,
            "message": error.message,
            "data": {
                "code": error.code.as_str(),
                "bus": error.bus,
                "action": error.action,
                "errno": error.errno,
            },
        })
    }

    /// The error of an answer.
    #[must_use]
    pub fn read_failure(error: &Value) -> ApiError {
        let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
        let data = &error["data"];
        let code = ErrorCode::ALL
            .into_iter()
            .find(|code| data["code"] == code.as_str());
        let mut read = ApiError::new(
            code.unwrap_or(ErrorCode::Unsupported),
            text(&error["message"]),
            text(&data["action"]),
        );
        read.bus = data["bus"].as_str().map(Into::into);
        read.errno = data["errno"].as_i64().and_then(|n| i32::try_from(n).ok());
        read
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_is_read_as_it_was_written_and_never_partially() {
        let code = Invitation {
            address: "192.168.1.5:47373".parse().expect("valid"),
            token: [0xa5; 32],
            fingerprint: [7; 32],
        };
        let text = code.to_string();
        assert_eq!(format!(" {text}\n").parse(), Ok(code.clone()));
        assert!(!format!("{code:?}").contains("a5a5"));
        for wrong in ["", "interpres://", &text[1..], &text[..text.len() - 1]] {
            assert!(wrong.parse::<Invitation>().is_err(), "{wrong}");
        }
        let v6 = Invitation {
            address: "[fd00::5]:47373".parse().expect("valid"),
            ..code
        };
        assert_eq!(v6.to_string().parse(), Ok(v6));
    }

    #[test]
    fn errors_arrive_complete() {
        for code in ErrorCode::ALL {
            let mut error = ApiError::new(code, "It failed", "Look at it.").on_bus("a/i2c");
            error.errno = Some(5);
            assert_eq!(rpc::read_failure(&rpc::failure(&error)), error);
        }
    }
}
