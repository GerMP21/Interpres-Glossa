// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Runs one line of the short syntax, for every client in the same way.

use crate::{ChipValues, commands::Command, read_chip, syntax::I2cTransfer};

use interpres_client::{
    AdcReading, ApiError, Client, ErrorCode, GpioLine, I2cData, I2cMessage, I2cReadRequest,
    I2cScan, I2cTransferRequest, SpiData, SpiTransferRequest, VoltageCheck,
};

/// What a line gives.
#[derive(Clone, Debug)]
pub enum Answer {
    Data(I2cData),
    Written {
        address: u8,
        data: Vec<u8>,
    },
    Spi(SpiAnswer),
    Scan(I2cScan),
    Chip(Box<ChipValues>),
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

/// What an SPI transfer received, and which part of it was asked for.
#[derive(Clone, Debug)]
pub struct SpiAnswer {
    pub result: SpiData,
    /// Bytes at the end that were only for reading, or 0 to show everything.
    pub read_length: usize,
}

impl SpiAnswer {
    /// The bytes that matter: what arrived after the command, if it was a read.
    #[must_use]
    pub fn asked(&self) -> &[u8] {
        let data = &self.result.data;
        match self.read_length {
            0 => data,
            length => &data[data.len().saturating_sub(length)..],
        }
    }

    /// The only value in all of them, if it is what an unconnected line usually gives.
    #[must_use]
    pub fn silence(&self) -> Option<u8> {
        let asked = self.asked();
        let first = *asked.first().filter(|byte| [0x00, 0xff].contains(*byte))?;
        asked.iter().all(|byte| *byte == first).then_some(first)
    }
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
        Command::Spi {
            transfer,
            signals_checked,
        } => {
            let request = SpiTransferRequest {
                data: transfer.data(),
                signals_checked: *signals_checked,
                ..SpiTransferRequest::default()
            };
            Answer::Spi(SpiAnswer {
                result: client.spi_transfer(bus, &request).await?,
                read_length: transfer.read_length as usize,
            })
        }
        Command::Scan => Answer::Scan(client.i2c_scan(bus).await?),
        Command::Chip(chip) => {
            let (profile, settings) = chip.profile().map_err(|message| {
                ApiError::new(ErrorCode::Unsupported, message, "Nothing was read.")
            })?;
            // Whoever runs it announced the writes before.
            let allowed = |_| std::future::ready(Ok(()));
            let values = read_chip(client, bus, chip.address, profile, settings, allowed);
            Answer::Chip(Box::new(values.await?))
        }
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
