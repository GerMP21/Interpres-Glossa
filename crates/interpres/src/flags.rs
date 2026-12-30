// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Feature flags: what was compiled and what the configuration enables.

use std::{fs, io, path::Path};

use interpres_client::{FlagState, FlagStatus};

/// Where the installed daemon reads its flags.
pub const DEFAULT_PATH: &str = "/etc/interpres/flags.toml";

struct Definition {
    name: &'static str,
    /// State when the configuration does not mention the flag.
    default: bool,
    /// Whether this binary contains the feature.
    compiled: bool,
}

/// Every flag of the MVP. The change that implements a feature adds its Cargo
/// feature and replaces `compiled` with `cfg!(feature = "...")`.
const DEFINITIONS: [Definition; 13] = [
    Definition {
        name: "usb_bridges",
        default: true,
        compiled: true,
    },
    Definition {
        name: "logic_analyzer",
        default: true,
        compiled: cfg!(feature = "logic-analyzer"),
    },
    Definition {
        name: "ble",
        default: true,
        compiled: cfg!(feature = "ble"),
    },
    Definition {
        name: "ble_capture",
        default: false,
        compiled: cfg!(feature = "ble-capture"),
    },
    Definition {
        name: "ch347",
        default: false,
        compiled: cfg!(feature = "ch347"),
    },
    Definition {
        name: "pico",
        default: false,
        compiled: cfg!(feature = "pico"),
    },
    Definition {
        name: "net_api",
        default: false,
        compiled: cfg!(feature = "net-api"),
    },
    Definition {
        name: "can_listen",
        default: false,
        compiled: cfg!(feature = "can-listen"),
    },
    Definition {
        name: "modbus_read",
        default: false,
        compiled: cfg!(feature = "modbus"),
    },
    Definition {
        name: "ir",
        default: false,
        compiled: cfg!(feature = "infrared"),
    },
    Definition {
        name: "radio_spectrum",
        default: false,
        compiled: cfg!(feature = "radio-spectrum"),
    },
    Definition {
        name: "radio_sensors",
        default: false,
        compiled: cfg!(feature = "radio-sensors"),
    },
    Definition {
        name: "lora_sensors",
        default: false,
        compiled: cfg!(feature = "lora-sensors"),
    },
];

/// Reads the flags file. A missing file means every default.
///
/// # Errors
///
/// Fails if the file cannot be read or contains an unknown flag or value.
pub fn load(path: &Path) -> Result<Vec<FlagStatus>, String> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(format!("cannot read {}: {error}", path.display())),
    };
    parse(&DEFINITIONS, &text).map_err(|error| format!("{}: {error}", path.display()))
}

fn parse(definitions: &[Definition], text: &str) -> Result<Vec<FlagStatus>, String> {
    let table: toml::Table = text.parse().map_err(|error| format!("{error}"))?;
    for (name, value) in &table {
        if !definitions.iter().any(|flag| flag.name == name) {
            return Err(format!("unknown flag `{name}`"));
        }
        if !value.is_bool() {
            return Err(format!("flag `{name}` must be true or false"));
        }
    }
    let status = |flag: &Definition| {
        let configured = table.get(flag.name).and_then(toml::Value::as_bool);
        let state = match (flag.compiled, configured.unwrap_or(flag.default)) {
            (false, _) => FlagState::NotCompiled,
            (true, true) => FlagState::On,
            (true, false) => FlagState::Off,
        };
        FlagStatus {
            name: flag.name.into(),
            state,
        }
    };
    Ok(definitions.iter().map(status).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: [Definition; 3] = [
        Definition {
            name: "safe",
            default: true,
            compiled: true,
        },
        Definition {
            name: "risky",
            default: false,
            compiled: true,
        },
        Definition {
            name: "absent",
            default: true,
            compiled: false,
        },
    ];

    fn states(text: &str) -> Vec<FlagState> {
        let flags = parse(&SAMPLE, text).expect("the text is valid");
        flags.into_iter().map(|flag| flag.state).collect()
    }

    #[test]
    fn missing_flags_use_their_default() {
        use FlagState::{NotCompiled, Off, On};
        assert_eq!(states(""), [On, Off, NotCompiled]);
        assert_eq!(states("risky = true"), [On, On, NotCompiled]);
        assert_eq!(states("safe = false"), [Off, Off, NotCompiled]);
    }

    #[test]
    fn configuration_cannot_enable_absent_code() {
        assert_eq!(states("absent = true")[2], FlagState::NotCompiled);
    }

    #[test]
    fn invalid_text_is_rejected() {
        let error = |text| parse(&SAMPLE, text).expect_err("the text is invalid");
        assert_eq!(error("other = true"), "unknown flag `other`");
        assert_eq!(error("safe = 1"), "flag `safe` must be true or false");
        assert!(error("safe = ").contains("line 1"));
    }

    #[test]
    fn release_defaults_match_the_prd() {
        let off: Vec<_> = DEFINITIONS
            .iter()
            .filter(|flag| !flag.default)
            .map(|flag| flag.name)
            .collect();
        assert_eq!(
            off,
            [
                "ble_capture",
                "ch347",
                "pico",
                "net_api",
                "can_listen",
                "modbus_read",
                "ir",
                "radio_spectrum",
                "radio_sensors",
                "lora_sensors"
            ]
        );
    }

    #[test]
    fn forbidden_features_have_no_flag() {
        for name in ["machinery_tx", "internal_buses"] {
            assert!(parse(&DEFINITIONS, &format!("{name} = true")).is_err());
        }
    }
}
