// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The `logic` commands.

use std::{
    fmt::Write as _,
    io::{self, IsTerminal as _},
    time::{Duration, Instant},
};

use clap::{Args, Subcommand};
use interpres_client::{
    ApiError, Client, LogicCapture, LogicCaptureRequest, LogicDevice, LogicLevel,
};
use interpres_common::capture::{rate_text, rates_text};

use crate::{
    decode,
    i2c::{declare, millivolts},
    notice,
    output::{self, Exit, Report},
};

#[derive(Subcommand)]
pub enum Logic {
    /// Show the channels and rates of a logic analyzer.
    Show {
        /// Bus from `bridges`, such as `fx2-usb1-3/logic`.
        bus: String,
    },
    /// Capture signals to the session, in a `.sr` file that PulseView opens.
    Capture {
        /// Bus from `bridges`, such as `fx2-usb1-3/logic`.
        bus: String,
        /// Voltage of the circuit: 3.3 or 5. A higher one destroys the analyzer.
        #[arg(long, value_parser = millivolts)]
        voltage: Option<u32>,
        /// Samples per second, such as 1M or 500k. At least four times the clock.
        #[arg(long, value_parser = rate)]
        rate: u64,
        /// Channels from `logic show`, such as D0,D1. Without them, all of them.
        #[arg(long, value_delimiter = ',')]
        channels: Vec<String>,
        #[command(flatten)]
        length: Length,
        /// Levels that start the capture, all at once, such as 4=low,5=high. They are not
        /// edges: if they are already there, it starts now. An FX2 cannot do it.
        #[arg(long, value_delimiter = ',', value_parser = level)]
        trigger: Vec<LogicLevel>,
        /// How much of the capture is from before the trigger, in percent.
        #[arg(long, value_name = "PERCENT", requires = "trigger", default_value_t = 0,
              value_parser = clap::value_parser!(u8).range(..=99))]
        before: u8,
        /// How many seconds to wait for the trigger.
        #[arg(long, value_name = "SECONDS", requires = "trigger", default_value_t = 30,
              value_parser = clap::value_parser!(u32).range(1..=3600))]
        wait: u32,
    },
    /// Decode I2C, SPI or UART in a `.sr` file. It needs neither an analyzer nor sigrok.
    Decode(decode::Arguments),
}

#[derive(Args)]
#[group(required = true, multiple = false)]
pub struct Length {
    /// How long, such as 2s, 100ms or 50us.
    #[arg(long, value_parser = micros)]
    time: Option<u64>,
    /// How many samples of each channel.
    #[arg(long, value_parser = clap::value_parser!(u64).range(1..))]
    samples: Option<u64>,
}

/// Reads digits and a unit from a list.
pub fn with_unit(text: &str, units: &[(&str, u64)], help: &str) -> Result<u64, String> {
    let end = text.find(|c: char| !c.is_ascii_digit());
    let (digits, unit) = text.split_at(end.unwrap_or(text.len()));
    let size = units.iter().find(|(name, _)| *name == unit);
    let size = size.ok_or(help)?.1;
    let number: u64 = digits.parse().map_err(|_| help)?;
    let value = number.checked_mul(size).filter(|value| *value > 0);
    value.ok_or_else(|| "it is out of range".into())
}

fn rate(text: &str) -> Result<u64, String> {
    let units = [("", 1), ("k", 1000), ("M", 1_000_000)];
    with_unit(
        text,
        &units,
        "write samples per second, or use k or M, such as 1M",
    )
}

fn level(text: &str) -> Result<LogicLevel, String> {
    let (channel, level) = text.split_once('=').unwrap_or_default();
    let high = match level {
        "low" | "0" => false,
        "high" | "1" => true,
        _ => return Err("write a channel and its level, such as 4=low".into()),
    };
    Ok(LogicLevel {
        channel: channel.into(),
        high,
    })
}

fn micros(text: &str) -> Result<u64, String> {
    let units = [("s", 1_000_000), ("ms", 1000), ("us", 1)];
    with_unit(
        text,
        &units,
        "write a number with s, ms or us, such as 100ms",
    )
}

pub async fn execute(client: &Client, command: &Logic, json: bool) -> Result<Report, ApiError> {
    let (bus, voltage, request) = match command {
        Logic::Show { bus } => {
            notice::acquire(client, bus).await?;
            return Ok(Report::Logic(client.logic_describe(bus).await?));
        }
        Logic::Decode(arguments) => return decode::session(client, arguments).await,
        Logic::Capture {
            bus,
            voltage,
            rate,
            channels,
            length,
            trigger,
            before,
            wait,
        } => {
            let time = length.time.unwrap_or_default();
            let samples = u128::from(time) * u128::from(*rate) / 1_000_000;
            // The daemon says how many it accepts.
            let samples = u64::try_from(samples).unwrap_or(u64::MAX);
            let request = LogicCaptureRequest {
                channels: channels.clone(),
                rate_hz: *rate,
                samples: length.samples.unwrap_or(samples),
                trigger: trigger.clone(),
                before_percent: *before,
                wait_seconds: if trigger.is_empty() { 0 } else { *wait },
            };
            (bus, voltage, request)
        }
    };
    notice::acquire(client, bus).await?;
    declare(client, bus, *voltage).await?;
    let capture = capture(client, bus, &request).await?;
    let good = capture.is_complete();
    output::print_now(&Report::LogicCapture(capture), json);
    Ok(Report::Ended(if good { Exit::Success } else { Exit::Bus }))
}

/// Waits for a capture and shows how far it is. Ctrl+C stops it, and what was captured
/// stays.
async fn capture(
    client: &Client,
    bus: &str,
    request: &LogicCaptureRequest,
) -> Result<LogicCapture, ApiError> {
    let shown = io::stderr().is_terminal();
    let capture = client.logic_capture(bus, request);
    tokio::pin!(capture);
    let mut ticks = tokio::time::interval(Duration::from_millis(500));
    let mut started = None;
    let result = loop {
        tokio::select! {
            result = &mut capture => break result,
            _ = tokio::signal::ctrl_c() => client.logic_stop(bus).await?,
            _ = ticks.tick(), if shown => {
                let progress = client.logic_progress(bus).await?;
                if let Some(percent) = (progress.captured * 100).checked_div(progress.requested) {
                    let start = *started.get_or_insert_with(Instant::now);
                    let (captured, requested) = (progress.captured, progress.requested);
                    if captured > 0 {
                        eprint!("\rCapturing {percent:>3} %  {captured} of {requested} samples");
                    } else {
                        eprint!("\rNothing arrived yet, after {} s", start.elapsed().as_secs());
                    }
                }
            }
        }
    };
    if started.is_some() {
        eprintln!();
    }
    result
}

pub fn device_text(device: &LogicDevice) -> String {
    let memory = match (device.memory, device.most_samples(&[])) {
        (0, _) | (_, None) => String::new(),
        (one, Some(all)) => {
            format!("Memory    {one} samples, or {all} with more than one group of 8 channels\n")
        }
    };
    format!(
        "Analyzer  {}\nChannels  {}\nRates     {}\n{memory}Triggers  {}\nProgram   {}\n",
        device.model,
        device.channels.join(", "),
        rates_text(device),
        if device.triggers { "by level" } else { "none" },
        device.program
    )
}

pub fn capture_text(capture: &LogicCapture) -> String {
    let mut text = String::new();
    // Writing to a `String` cannot fail.
    let _ = writeln!(
        text,
        "{} samples of {} at {} per second.",
        capture.samples,
        capture.channels.join(", "),
        rate_text(capture.rate_hz).replace("Hz", "S")
    );
    if !capture.is_complete() {
        let _ = writeln!(
            text,
            "INCOMPLETE: {} samples are missing at the end.",
            capture.requested - capture.samples
        );
    }
    if !capture.problem.is_empty() {
        let _ = writeln!(text, "{}. {}", capture.problem, capture.action);
    }
    if capture.file.is_empty() {
        return text;
    }
    let _ = writeln!(
        text,
        "File     {} of the session {}\nSHA-256  {}",
        capture.file, capture.session, capture.sha256
    );
    text.push_str(
        "To take it out: `interpres-cli session close` and `interpres-cli session export`.\n",
    );
    text
}

#[cfg(test)]
mod tests {
    use super::{level, micros, rate};

    #[test]
    fn rates_and_times_have_units() {
        assert_eq!(rate("1M"), Ok(1_000_000));
        assert_eq!(rate("500k"), Ok(500_000));
        assert_eq!(rate("20000"), Ok(20_000));
        assert_eq!(micros("2s"), Ok(2_000_000));
        assert_eq!(micros("50us"), Ok(50));
        for text in ["", "0", "1.5M", "-1", "1m", "99999999999999M", "é"] {
            assert!(rate(text).is_err(), "{text}");
        }
        let own = level("4=low").expect("it is valid");
        assert_eq!((own.channel.as_str(), own.high), ("4", false));
        assert!(level("15=1").expect("it is valid").high);
        for text in ["", "4", "4=", "4=rising", "4:0"] {
            assert!(level(text).is_err(), "{text}");
        }
        for text in ["", "5", "0s", "1h", "s"] {
            assert!(micros(text).is_err(), "{text}");
        }
    }
}
