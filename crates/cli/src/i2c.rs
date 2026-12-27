// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The `i2c` commands.

use std::time::Duration;

use clap::Subcommand;
use interpres_client::{
    ApiError, Client, ErrorCode, I2cMessage, I2cReadRequest, I2cTransferRequest,
};
pub use interpres_common::commands::circuit_voltage as millivolts;
use interpres_common::commands::known_chip;
use interpres_decoders::profiles::Profile;

use crate::{agent::Agent, notice, output::Report, profile};

/// Longest time that common memories need to store what they received.
const MEMORY_WRITE_TIME: Duration = Duration::from_millis(10);

#[derive(Subcommand)]
pub enum I2c {
    /// Look for devices. This sends traffic to every address.
    Scan {
        /// Bus from `bridges`, such as `mcp2221-0001/i2c`.
        bus: String,
    },
    /// Read bytes from a device.
    Read {
        /// Bus from `bridges`, such as `mcp2221-0001/i2c`.
        bus: String,
        /// Address, such as 0x76.
        #[arg(value_parser = number::<u8>)]
        address: u8,
        /// Register to read from.
        #[arg(short, long, value_parser = number::<u16>)]
        register: Option<u16>,
        /// Send the register as 16 bits.
        #[arg(long, requires = "register")]
        wide: bool,
        /// Number of bytes.
        #[arg(short = 'n', long, default_value = "1", value_parser = number::<u32>)]
        length: u32,
    },
    /// Show the values of a known chip with their units.
    Profile {
        /// Bus from `bridges`, such as `mcp2221-0001/i2c`.
        bus: String,
        /// Address, such as 0x76.
        #[arg(value_parser = number::<u8>)]
        address: u8,
        /// Name of the chip, such as bme280.
        #[arg(value_parser = known_chip)]
        chip: &'static Profile,
        /// What the chip cannot say, such as `shunt=0.1`. It can be repeated.
        #[arg(long = "set", value_name = "NAME=VALUE", value_parser = setting)]
        settings: Vec<(String, String)>,
        /// Voltage of the circuit, 3.3 or 5, if the chip needs a write to measure.
        #[arg(long, value_parser = millivolts)]
        voltage: Option<u32>,
    },
    /// Write bytes to a device, after a confirmation.
    Write {
        /// Bus from `bridges`, such as `mcp2221-0001/i2c`.
        bus: String,
        /// Address, such as 0x76.
        #[arg(value_parser = number::<u8>)]
        address: u8,
        /// Bytes to write, such as 0x27.
        #[arg(required = true, value_parser = number::<u8>)]
        data: Vec<u8>,
        /// Register to write to.
        #[arg(short, long, value_parser = number::<u16>)]
        register: Option<u16>,
        /// Send the register as 16 bits.
        #[arg(long, requires = "register")]
        wide: bool,
        /// Voltage of the circuit: 3.3 or 5.
        #[arg(long, value_parser = millivolts)]
        voltage: Option<u32>,
        /// Read the register afterwards and compare it.
        #[arg(long, requires = "register")]
        verify: bool,
        /// Accept that the device may be a memory whose content will change.
        #[arg(long)]
        memory: bool,
    },
}

/// Accepts decimal and, with `0x`, hexadecimal.
pub fn number<T: TryFrom<u32>>(text: &str) -> Result<T, String> {
    let value = match text.strip_prefix("0x") {
        Some(digits) => u32::from_str_radix(digits, 16),
        None => text.parse(),
    };
    let value = value.map_err(|error| error.to_string())?;
    T::try_from(value).map_err(|_| "it is too large".into())
}

fn setting(text: &str) -> Result<(String, String), String> {
    let (name, value) = text.split_once('=').ok_or("write it as NAME=VALUE")?;
    Ok((name.into(), value.into()))
}

/// Size of a register's number, or 0 without one.
fn register_bytes(register: Option<u16>, wide: bool) -> u8 {
    register.map_or(0, |_| if wide { 2 } else { 1 })
}

pub async fn execute(client: &Client, command: &I2c) -> Result<Report, ApiError> {
    match command {
        I2c::Scan { bus } => {
            notice::acquire(client, bus).await?;
            Ok(Report::I2cScan(client.i2c_scan(bus).await?))
        }
        I2c::Read {
            bus,
            address,
            register,
            wide,
            length,
        } => {
            notice::acquire(client, bus).await?;
            let request = I2cReadRequest {
                address: *address,
                register: register.unwrap_or_default(),
                register_bytes: register_bytes(*register, *wide),
                length: *length,
                clock_hz: 0,
            };
            Ok(Report::I2cData(client.i2c_read(bus, request).await?))
        }
        I2c::Profile {
            bus,
            address,
            chip,
            settings,
            voltage,
        } => profile::read(client, bus, *address, chip, settings, *voltage).await,
        I2c::Write { .. } => write(client, command).await,
    }
}

/// Declares the voltage, if given. The daemon rejects writes without it.
pub async fn declare(client: &Client, bus: &str, voltage: Option<u32>) -> Result<(), ApiError> {
    if let Some(voltage) = voltage {
        let check = client.declare_voltage(bus, voltage).await?;
        if !check.warning.is_empty() {
            eprintln!("warning: {}", check.warning);
        }
    }
    Ok(())
}

async fn write(client: &Client, command: &I2c) -> Result<Report, ApiError> {
    let I2c::Write {
        bus,
        address,
        data,
        register,
        wide,
        voltage,
        verify,
        memory,
    } = command
    else {
        unreachable!("only called for writes");
    };
    notice::acquire(client, bus).await?;
    declare(client, bus, *voltage).await?;
    let register_bytes = register_bytes(*register, *wide);
    let mut message = register.unwrap_or_default().to_be_bytes().to_vec();
    message.drain(..2 - usize::from(register_bytes));
    message.extend(data);
    let request = I2cTransferRequest {
        address: *address,
        messages: vec![I2cMessage::write(message)],
        clock_hz: 0,
        memory_confirmed: *memory,
    };
    let agent = Agent::start();
    client.i2c_transfer(bus, &request).await?;
    drop(agent);

    if *verify {
        tokio::time::sleep(MEMORY_WRITE_TIME).await;
        let request = I2cReadRequest {
            address: *address,
            register: register.unwrap_or_default(),
            register_bytes,
            length: u32::try_from(data.len()).unwrap_or(u32::MAX),
            clock_hz: 0,
        };
        let stored = client.i2c_read(bus, request).await?.data;
        if stored != *data {
            return Err(ApiError::new(
                ErrorCode::BusFailure,
                format!("The device accepted {data:02x?} but returned {stored:02x?} when read"),
                "Some registers change by themselves or cannot be read. Check the datasheet.",
            )
            .on_bus(bus));
        }
    }
    Ok(Report::I2cWrite {
        address: *address,
        register: *register,
        data: data.clone(),
        verified: *verify,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_decimal_or_hexadecimal() {
        assert_eq!(number::<u8>("0x76"), Ok(0x76));
        assert_eq!(number::<u8>("76"), Ok(76));
        for text in ["256", "0x100", "-1", "0x", "f4", ""] {
            assert!(number::<u8>(text).is_err(), "{text}");
        }
    }

    #[test]
    fn only_known_voltages_are_accepted() {
        assert_eq!(millivolts("3.3"), Ok(3300));
        assert_eq!(millivolts("5"), Ok(5000));
        for text in ["12", "3,3", "33"] {
            assert!(millivolts(text).is_err());
        }
    }
}
