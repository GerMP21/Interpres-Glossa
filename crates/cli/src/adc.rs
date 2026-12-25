// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The `adc` commands.

use clap::Subcommand;
use interpres_client::{ApiError, Client};
use interpres_common::commands::reference;

use crate::output::Report;

#[derive(Subcommand)]
pub enum Adc {
    /// Read the voltage of a channel.
    Read {
        /// Bus from `bridges`, such as `mcp2221-0001/adc`.
        bus: String,
        /// Number of the channel, from 0. It is not the number of the pin.
        channel: u32,
        /// Reference in volts that you measured, if the bridge does not report it.
        #[arg(long, value_name = "VOLTS", value_parser = reference)]
        reference: Option<u32>,
    },
}

pub async fn execute(client: &Client, command: &Adc) -> Result<Report, ApiError> {
    let Adc::Read {
        bus,
        channel,
        reference,
    } = command;
    client.acquire(bus).await?;
    let reading = client.adc_read(bus, *channel, *reference).await?;
    Ok(Report::Adc(reading))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn references_are_given_in_volts() {
        assert_eq!(reference("5.04"), Ok(5040));
        assert_eq!(reference("3.3"), Ok(3300));
        for text in ["0", "-5", "NaN", "inf", "5,04", "1e9"] {
            assert!(reference(text).is_err(), "{text}");
        }
    }
}
