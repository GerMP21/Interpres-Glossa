// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The `spi` commands.

use clap::Subcommand;
use interpres_client::{ApiError, Client, SpiTransferRequest};
use interpres_common::SpiAnswer;

use crate::{
    agent::Agent,
    i2c::{declare, millivolts, number},
    notice,
    output::Report,
};

#[derive(Subcommand)]
pub enum Spi {
    /// Send bytes and show what arrives, after a confirmation.
    Transfer {
        /// Bus from `bridges`, such as `ch341a-usb1-3/spi`.
        bus: String,
        /// Bytes to send, such as 0x9f.
        #[arg(required_unless_present = "read", value_parser = number::<u8>)]
        data: Vec<u8>,
        /// Read this many bytes afterwards, and show only them. It sends 0xff meanwhile.
        #[arg(short, long, value_name = "BYTES", default_value = "0",
              value_parser = clap::value_parser!(u32).range(0..=65_536))]
        read: u32,
        /// SPI mode, from 0 to 3.
        #[arg(long, default_value = "0", value_parser = clap::value_parser!(u8).range(0..=3))]
        mode: u8,
        /// Highest clock in Hz. Without it, the one of the bridge.
        #[arg(long, value_name = "HZ", value_parser = clap::value_parser!(u32).range(1..))]
        clock: Option<u32>,
        /// Select the chip with a high level.
        #[arg(long)]
        cs_high: bool,
        /// Accept that you measured CS, CLK and MOSI and they are right for the chip.
        #[arg(long)]
        signals_checked: bool,
        /// Voltage of the circuit: 3.3 or 5.
        #[arg(long, value_parser = millivolts)]
        voltage: Option<u32>,
    },
}

pub async fn execute(client: &Client, command: &Spi) -> Result<Report, ApiError> {
    let Spi::Transfer {
        bus,
        data,
        read,
        mode,
        clock,
        cs_high,
        signals_checked,
        voltage,
    } = command;
    notice::acquire(client, bus).await?;
    declare(client, bus, *voltage).await?;
    let read_length = *read as usize;
    let mut data = data.clone();
    data.resize(data.len() + read_length, 0xff);
    let request = SpiTransferRequest {
        data,
        mode: *mode,
        clock_hz: clock.unwrap_or_default(),
        cs_high: *cs_high,
        signals_checked: *signals_checked,
    };
    let _agent = Agent::start(&client.name());
    let result = client.spi_transfer(bus, &request).await?;
    Ok(Report::Spi(SpiAnswer {
        result,
        read_length,
    }))
}
