// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Reads a known chip and shows values with units.

use interpres_client::{ApiError, Client};
use interpres_common::read_chip;
use interpres_decoders::profiles::Profile;

use crate::{agent::Agent, i2c::declare, notice, output::Report};

pub async fn read(
    client: &Client,
    bus: &str,
    address: u8,
    profile: &'static Profile,
    voltage: Option<u32>,
) -> Result<Report, ApiError> {
    notice::acquire(client, bus).await?;
    let values = read_chip(client, bus, address, profile, |start| async move {
        let bytes: Vec<_> = start.write.iter().map(|b| format!("0x{b:02x}")).collect();
        eprintln!(
            "The {} is asleep. Writing [0x{address:02x} {}] {}.",
            profile.title,
            bytes.join(" "),
            start.explanation
        );
        declare(client, bus, voltage).await?;
        Ok(Agent::start(&client.name()))
    });
    values.await.map(Report::Chip)
}
