// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: GPL-3.0-or-later

//! API types, version and client library shared by every Interpres client.

mod client;
mod error;
mod types;

pub use client::Client;
pub use error::{ApiError, ErrorCode};
pub use types::{Bus, Capabilities, FlagState, FlagStatus, Version};

/// D-Bus name of the daemon.
///
/// Provisional until the project has a domain. The `zbus` macros and the files
/// in `packaging/` need their own copy, and the `names_agree` test fails if any
/// of them differs.
pub const BUS_NAME: &str = "eco.interpres";
/// Path of the daemon's main object.
pub const OBJECT_PATH: &str = "/eco/interpres";
/// Interface with the daemon's version and capabilities.
pub const DAEMON_INTERFACE: &str = "eco.interpres.Daemon";

/// Version of this API, independent from the program version.
///
/// The major part changes when existing clients would stop working, which
/// includes any change to the fields of a type sent over D-Bus.
pub const API_VERSION: Version = Version { major: 1, minor: 0 };
