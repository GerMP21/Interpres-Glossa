// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Warnings about a bridge before it is used.

use interpres_client::{ApiError, Client};

/// Takes a bus. If its bridge is experimental, it says so first.
pub async fn acquire(client: &Client, bus: &str) -> Result<(), ApiError> {
    client.acquire(bus).await?;
    let bridges = client.bridges().await?;
    let bridge = bridges.iter().find(|b| b.buses.iter().any(|b| b.id == bus));
    let limits = bridge.map(|bridge| bridge.limits.as_slice());
    let mut limits = limits.unwrap_or_default().iter();
    if let Some(limit) = limits.find(|limit| limit.name == "experimental") {
        eprintln!("warning: this bridge is experimental: {}", limit.value);
    }
    Ok(())
}
