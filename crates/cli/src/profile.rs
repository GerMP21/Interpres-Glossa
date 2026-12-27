// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Reads a known chip and shows values with units.

use interpres_client::{ApiError, Client, ErrorCode};
use interpres_common::read_chip;
use interpres_decoders::profiles::Profile;

use crate::{agent::Agent, i2c::declare, notice, output::Report};

pub async fn read(
    client: &Client,
    bus: &str,
    address: u8,
    profile: &'static Profile,
    settings: &[(String, String)],
    voltage: Option<u32>,
) -> Result<Report, ApiError> {
    let given: Vec<_> = settings
        .iter()
        .map(|(own, text)| (&**own, &**text))
        .collect();
    let settings = profile.settings(&given).map_err(|message| {
        let action = "Nothing was read. Its settings are in the guide of the chips.";
        ApiError::new(ErrorCode::Unsupported, message, action).on_bus(bus)
    })?;
    notice::acquire(client, bus).await?;
    if let Some(warning) = profile.warning {
        eprintln!("{warning}.");
    }
    let values = read_chip(
        client,
        bus,
        address,
        profile,
        settings,
        |write| async move {
            let bytes: Vec<_> = write.bytes.iter().map(|b| format!("0x{b:02x}")).collect();
            let state = if write.only_if.is_some() {
                format!("The {} is asleep. ", profile.title)
            } else {
                String::new()
            };
            eprintln!(
                "{state}Writing [0x{address:02x} {}] {}.",
                bytes.join(" "),
                write.explanation
            );
            declare(client, bus, voltage).await?;
            Ok(Agent::start())
        },
    );
    values.await.map(Report::Chip)
}
