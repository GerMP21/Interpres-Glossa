// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: GPL-3.0-or-later

//! The `adc` commands.

use clap::Subcommand;
use interpres_api::{ApiError, Client};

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

/// Volts as whole millivolts. The daemon checks the range.
pub fn reference(text: &str) -> Result<u32, String> {
    let volts: f64 = text.parse().map_err(|_| "it is not a number")?;
    let millivolts = (volts * 1000.0).round();
    if !(1.0..=100_000.0).contains(&millivolts) {
        return Err("it is not a possible reference".into());
    }
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the range was just checked"
    )]
    Ok(millivolts as u32)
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
