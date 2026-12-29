// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Runs one line of the short syntax, for every client in the same way.

use std::time::Duration;

use crate::{ChipValues, commands::Command, edges::Totals, read_chip, syntax::I2cTransfer};

use interpres_client::{
    AdcReading, ApiError, Client, EdgeRecord, EdgesStarted, ErrorCode, GpioEdge, GpioLine, I2cData,
    I2cMessage, I2cReadRequest, I2cScan, I2cTransferRequest, OneWireSearch, OneWireTemperature,
    PwmSignal, SpiData, SpiTransferRequest, StreamRecord, VoltageCheck,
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
    OneWire(OneWireSearch),
    Temperature(OneWireTemperature),
    Voltage(VoltageCheck),
    /// The signal that a channel would make.
    Rounded(PwmSignal),
    /// The signal that a channel makes, as its driver says.
    Signal(PwmSignal),
    Edges(Watched),
    /// Every output is an input again, or low if it can only be an output, and every signal stopped.
    Released,
}

/// What some lines gave while they were watched.
#[derive(Clone, Debug)]
pub struct Watched {
    /// Where every edge is.
    pub started: EdgesStarted,
    pub totals: Totals,
    /// Edges that this program was too slow to receive. The session has them.
    pub not_received: u64,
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
        Command::Watch(lines, edge, time) => {
            Answer::Edges(watch(client, bus, lines, *edge, *time).await?)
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
        Command::Search => Answer::OneWire(client.onewire_search(bus).await?),
        Command::Measure(number) => {
            let number = number.to_string();
            Answer::Temperature(client.onewire_measure(bus, &number).await?)
        }
        Command::Round(channel, wanted) => {
            let (period, pulse) = (wanted.period_ns, wanted.pulse_ns);
            Answer::Rounded(client.pwm_round(bus, *channel, period, pulse).await?)
        }
        Command::Signal(channel, wanted) => {
            let (period, pulse) = (wanted.period_ns, wanted.pulse_ns);
            Answer::Signal(client.pwm_set(bus, *channel, period, pulse).await?)
        }
        Command::Voltage(voltage) => Answer::Voltage(client.declare_voltage(bus, *voltage).await?),
    })
}

/// Counts the edges of some lines during a time.
async fn watch(
    client: &Client,
    bus: &str,
    lines: &[u32],
    edge: GpioEdge,
    time: Duration,
) -> Result<Watched, ApiError> {
    let (started, mut stream) = client.gpio_watch_edges(bus, lines, edge).await?;
    let mut watched = Watched {
        started,
        totals: Totals::of(lines),
        not_received: 0,
    };
    let end = tokio::time::sleep(time);
    tokio::pin!(end);
    let mut stopped = false;
    loop {
        let record = tokio::select! {
            record = stream.next() => record?,
            () = &mut end, if !stopped => {
                stopped = true;
                client.gpio_stop_edges(bus).await?;
                continue;
            }
        };
        match record {
            Some(StreamRecord::Data { data, .. }) => {
                if let Some(record) = EdgeRecord::decode(&data) {
                    watched.totals.add(&record);
                }
            }
            Some(StreamRecord::Loss(losses)) => watched.not_received = losses.client,
            Some(StreamRecord::End { reason }) if !stopped => {
                return Err(edges_ended(bus, &reason));
            }
            Some(_) => {}
            None => return Ok(watched),
        }
    }
}

/// The watching ended by itself.
#[must_use]
pub fn edges_ended(bus: &str, reason: &str) -> ApiError {
    ApiError::new(
        ErrorCode::Disconnected,
        format!("The watching ended: {reason}"),
        "Check the cable. What arrived is in the session.",
    )
    .on_bus(bus)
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
