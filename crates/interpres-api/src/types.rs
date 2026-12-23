// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: GPL-3.0-or-later

//! Types sent over D-Bus.

use std::fmt;

use serde::{Deserialize, Serialize};
use zbus::Type;

/// Semantic version of the API.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct Version {
    pub major: u16,
    pub minor: u16,
}

impl Version {
    /// Whether a client built for `self` can talk to a daemon that offers `daemon`.
    #[must_use]
    pub fn is_compatible_with(self, daemon: Version) -> bool {
        self.major == daemon.major
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.major, self.minor)
    }
}

/// What the daemon can do right now.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct Capabilities {
    pub api_version: Version,
    pub program_version: String,
    pub buses: Vec<Bus>,
    pub flags: Vec<FlagStatus>,
}

/// A bus the daemon offers.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct Bus {
    pub id: String,
    pub protocol: String,
}

/// A feature flag and its effective state.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct FlagStatus {
    pub name: String,
    pub state: FlagState,
}

/// Effective state of a flag. Configuration cannot enable absent code.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
#[zbus(signature = "s")]
pub enum FlagState {
    On,
    Off,
    NotCompiled,
}

#[cfg(test)]
mod tests {
    use zbus::Message;

    use super::*;

    fn sample() -> Capabilities {
        Capabilities {
            api_version: Version { major: 1, minor: 2 },
            program_version: "0.1.0".into(),
            buses: vec![Bus {
                id: "i2c0".into(),
                protocol: "i2c".into(),
            }],
            flags: vec![FlagStatus {
                name: "ch347".into(),
                state: FlagState::NotCompiled,
            }],
        }
    }

    #[test]
    fn capabilities_survive_dbus() {
        let message = Message::method_call("/", "Test")
            .build(&sample())
            .expect("the message builds");
        let decoded: Capabilities = message.body().deserialize().expect("the body decodes");
        assert_eq!(decoded, sample());
    }

    #[test]
    fn capabilities_have_a_stable_json_form() {
        let json = serde_json::to_value(sample()).expect("it serializes");
        assert_eq!(
            json,
            serde_json::json!({
                "api_version": { "major": 1, "minor": 2 },
                "program_version": "0.1.0",
                "buses": [{ "id": "i2c0", "protocol": "i2c" }],
                "flags": [{ "name": "ch347", "state": "not_compiled" }],
            })
        );
    }

    #[test]
    fn only_the_major_version_decides_compatibility() {
        let client = Version { major: 1, minor: 2 };
        assert!(client.is_compatible_with(Version { major: 1, minor: 0 }));
        assert!(client.is_compatible_with(Version { major: 1, minor: 9 }));
        assert!(!client.is_compatible_with(Version { major: 2, minor: 2 }));
        assert!(!client.is_compatible_with(Version { major: 0, minor: 2 }));
    }
}
