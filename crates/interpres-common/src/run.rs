// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: GPL-3.0-or-later

//! Runs one line of the short syntax, for every client in the same way.

use crate::{commands::Command, syntax::I2cTransfer};

use interpres_client::{
    AdcReading, ApiError, Client, GpioLine, I2cData, I2cMessage, I2cReadRequest, I2cScan,
    I2cTransferRequest, VoltageCheck,
};

/// What a line gives.
#[derive(Clone, Debug)]
pub enum Answer {
    Data(I2cData),
    Written {
        address: u8,
        data: Vec<u8>,
    },
    Scan(I2cScan),
    Lines(Vec<GpioLine>),
    Level {
        line: u32,
        high: bool,
    },
    Adc(AdcReading),
    Voltage(VoltageCheck),
    /// Every output is an input again.
    Released,
}

/// Runs a command on a bus of this client. `voltage` is what was declared about the
/// circuit, which must be declared again after releasing the lines.
///
/// # Errors
///
/// Fails as the operation does. Nothing is tried twice.
pub async fn run_command(
    client: &Client,
    bus: &str,
    command: &Command,
    voltage: Option<u32>,
) -> Result<Answer, ApiError> {
    Ok(match command {
        Command::Transfer { transfer, memory } => {
            run_transfer(client, bus, transfer, *memory).await?
        }
        Command::Scan => Answer::Scan(client.i2c_scan(bus).await?),
        Command::List => Answer::Lines(client.gpio_lines(bus).await?),
        Command::Get(line) => Answer::Level {
            line: *line,
            high: client.gpio_get(bus, *line).await?,
        },
        Command::Set(line, high) => {
            client.gpio_set(bus, *line, *high).await?;
            Answer::Level {
                line: *line,
                high: *high,
            }
        }
        Command::Release => {
            client.release(bus).await?;
            client.acquire(bus).await?;
            if let Some(voltage) = voltage {
                client.declare_voltage(bus, voltage).await?;
            }
            Answer::Released
        }
        Command::Read(channel, reference) => {
            Answer::Adc(client.adc_read(bus, *channel, *reference).await?)
        }
        Command::Voltage(voltage) => Answer::Voltage(client.declare_voltage(bus, *voltage).await?),
    })
}

async fn run_transfer(
    client: &Client,
    bus: &str,
    transfer: &I2cTransfer,
    memory: bool,
) -> Result<Answer, ApiError> {
    let I2cTransfer {
        address,
        ref written,
        read_length,
        ..
    } = *transfer;
    if transfer.only_reads() {
        let register = written
            .iter()
            .fold(0, |all, byte| all << 8 | u16::from(*byte));
        let request = I2cReadRequest {
            address,
            register,
            register_bytes: u8::try_from(written.len()).unwrap_or(u8::MAX),
            length: read_length,
            clock_hz: 0,
        };
        return Ok(Answer::Data(client.i2c_read(bus, request).await?));
    }
    let mut messages = vec![I2cMessage::write(written.clone())];
    if read_length > 0 {
        messages.push(I2cMessage::read(read_length));
    }
    let request = I2cTransferRequest {
        address,
        messages,
        clock_hz: 0,
        memory_confirmed: memory,
    };
    let result = client.i2c_transfer(bus, &request).await?;
    Ok(if read_length > 0 {
        Answer::Data(result)
    } else {
        Answer::Written {
            address,
            data: written.clone(),
        }
    })
}
