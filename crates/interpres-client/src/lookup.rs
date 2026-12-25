// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Names of devices in the network.

use std::net::SocketAddr;

use crate::{ApiError, ErrorCode};

/// Finds the address of a name with its port, such as `esp32.local:80`. The daemon only
/// takes addresses, so that what is recorded is where it went.
///
/// # Errors
///
/// Fails if there is no port or the name is not known.
pub async fn lookup(name: &str) -> Result<SocketAddr, ApiError> {
    if let Ok(address) = name.parse() {
        return Ok(address);
    }
    let wrong = |error: String| {
        ApiError::new(
            ErrorCode::Unsupported,
            format!("`{name}` could not be found: {error}"),
            "Write the address with its port, such as `192.168.1.50:5005`.",
        )
    };
    let found = tokio::net::lookup_host(name).await;
    let mut found = found.map_err(|error| wrong(error.to_string()))?;
    found
        .next()
        .ok_or_else(|| wrong("it has no address".into()))
}
