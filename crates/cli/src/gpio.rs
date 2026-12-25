// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The `gpio` commands.

use std::time::Duration;

use clap::{Subcommand, ValueEnum};
use interpres_client::{ApiError, Client};

use crate::{
    agent::Agent,
    i2c::{declare, millivolts},
    notice,
    output::{self, Report},
};

#[derive(Subcommand)]
pub enum Gpio {
    /// List the lines with their direction and use.
    List {
        /// Bus from `bridges`, such as `mcp2221-0001/gpio`.
        bus: String,
    },
    /// Read a line without changing it.
    Get {
        /// Bus from `bridges`, such as `mcp2221-0001/gpio`.
        bus: String,
        /// Number of the line, from 0.
        line: u32,
    },
    /// Make a line an output, after a confirmation, until this command ends.
    Set {
        /// Bus from `bridges`, such as `mcp2221-0001/gpio`.
        bus: String,
        /// Number of the line, from 0.
        line: u32,
        value: Level,
        /// Voltage of the circuit: 3.3 or 5.
        #[arg(long, value_parser = millivolts)]
        voltage: Option<u32>,
        /// Seconds to keep it. Without this, until Ctrl+C.
        #[arg(long, value_name = "SECONDS", value_parser = seconds)]
        hold: Option<Duration>,
    },
    /// Show the changes of a line.
    Watch {
        /// Bus from `bridges`, such as `mcp2221-0001/gpio`.
        bus: String,
        /// Number of the line, from 0.
        line: u32,
        /// Read it periodically, every this many milliseconds. Changes shorter
        /// than that are lost.
        #[arg(long, value_name = "MILLISECONDS",
              value_parser = clap::value_parser!(u64).range(20..=60_000))]
        every: Option<u64>,
    },
}

#[derive(Clone, Copy, Debug, ValueEnum)]
pub enum Level {
    High,
    Low,
}

fn seconds(text: &str) -> Result<Duration, String> {
    let seconds: f64 = text.parse().map_err(|_| "it is not a number")?;
    Duration::try_from_secs_f64(seconds).map_err(|error| error.to_string())
}

pub async fn execute(client: &Client, command: &Gpio, json: bool) -> Result<Report, ApiError> {
    match command {
        Gpio::List { bus } => {
            notice::acquire(client, bus).await?;
            Ok(Report::GpioLines(client.gpio_lines(bus).await?))
        }
        Gpio::Get { bus, line } => {
            notice::acquire(client, bus).await?;
            let high = client.gpio_get(bus, *line).await?;
            Ok(Report::GpioLevel { line: *line, high })
        }
        Gpio::Set {
            bus,
            line,
            value,
            voltage,
            hold,
        } => {
            notice::acquire(client, bus).await?;
            declare(client, bus, *voltage).await?;
            let agent = Agent::start(&client.name());
            let high = matches!(value, Level::High);
            client.gpio_set(bus, *line, high).await?;
            drop(agent);
            let report = Report::GpioHeld { line: *line, high };
            output::print_now(&report, json);
            let hold = async {
                match hold {
                    Some(time) => tokio::time::sleep(*time).await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                () = hold => {}
                _ = tokio::signal::ctrl_c() => {}
            }
            // The daemon would do it anyway, but this way a failure is shown.
            client.release(bus).await?;
            Ok(Report::GpioReleased { line: *line })
        }
        Gpio::Watch { bus, line, every } => {
            notice::acquire(client, bus).await?;
            let Some(every) = every else {
                client.gpio_watch_edges(bus, *line).await?;
                return Ok(Report::Nothing);
            };
            let mut last = None;
            let mut ticks = tokio::time::interval(Duration::from_millis(*every));
            loop {
                ticks.tick().await;
                let high = client.gpio_get(bus, *line).await?;
                if last.replace(high) != Some(high) {
                    let report = Report::GpioLevel { line: *line, high };
                    if !output::print_now(&report, json) {
                        return Ok(Report::Nothing);
                    }
                }
            }
        }
    }
}
