// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Shows the protocols of a capture. A file needs neither the daemon nor sigrok.

use std::{fmt::Write as _, fs::File, io, path::PathBuf};

use clap::{Args, Subcommand, ValueEnum};
use interpres_client::{ApiError, Client, ErrorCode};
use interpres_common::{
    capture::{Capture, rate_text},
    decode::{Decoded, Settings, decode, hash},
};
use interpres_decoders::logic::{Annotation, Problem, What};
use serde_json::json;

use crate::output::Report;

#[derive(Args)]
pub struct Arguments {
    /// A `.sr` file, or the name of one in a session, such as `captura-1.sr`.
    file: PathBuf,
    /// Session that has the file. Without it, the file is on this computer.
    #[arg(long)]
    pub session: Option<String>,
    #[command(subcommand)]
    protocol: Protocol,
}

/// Channels have the names of the capture, such as D0.
#[derive(Subcommand)]
enum Protocol {
    /// Decode I2C.
    I2c {
        #[arg(long)]
        scl: String,
        #[arg(long)]
        sda: String,
    },
    /// Decode SPI, with MOSI, MISO or both.
    Spi {
        #[arg(long)]
        clock: String,
        #[arg(long, required_unless_present = "miso")]
        mosi: Option<String>,
        #[arg(long)]
        miso: Option<String>,
        /// Without it, every edge of the clock counts.
        #[arg(long)]
        cs: Option<String>,
        /// CS selects with a high level.
        #[arg(long, requires = "cs")]
        cs_high: bool,
        #[arg(long, default_value_t = 0, value_parser = clap::value_parser!(u8).range(0..=3))]
        mode: u8,
        /// Bits of each word.
        #[arg(long, default_value_t = 8, value_parser = clap::value_parser!(u8).range(1..=32))]
        bits: u8,
        /// The lowest bit goes first.
        #[arg(long)]
        lsb_first: bool,
    },
    /// Decode one line of a serial port.
    Uart {
        #[arg(long)]
        line: String,
        #[arg(long, value_parser = clap::value_parser!(u32).range(1..))]
        baud: u32,
        #[arg(long, default_value_t = 8, value_parser = clap::value_parser!(u8).range(5..=9))]
        bits: u8,
        #[arg(long, value_enum, default_value_t = Parity::None)]
        parity: Parity,
        #[arg(long, default_value_t = 1, value_parser = clap::value_parser!(u8).range(1..=2))]
        stop_bits: u8,
        /// The line rests at a low level.
        #[arg(long)]
        inverted: bool,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum Parity {
    None,
    Even,
    Odd,
}

impl Protocol {
    fn settings(&self) -> Settings {
        match self {
            Self::I2c { scl, sda } => Settings::I2c {
                scl: scl.clone(),
                sda: sda.clone(),
            },
            Self::Spi {
                clock,
                mosi,
                miso,
                cs,
                cs_high,
                mode,
                bits,
                lsb_first,
            } => Settings::Spi {
                clock: clock.clone(),
                mosi: mosi.clone(),
                miso: miso.clone(),
                cs: cs.clone(),
                cs_high: *cs_high,
                mode: *mode,
                bits: *bits,
                lowest_first: *lsb_first,
            },
            Self::Uart {
                line,
                baud,
                bits,
                parity,
                stop_bits,
                inverted,
            } => Settings::Uart {
                line: line.clone(),
                baud: *baud,
                bits: *bits,
                parity: match parity {
                    Parity::None => "none",
                    Parity::Even => "even",
                    Parity::Odd => "odd",
                },
                stop_bits: *stop_bits,
                inverted: *inverted,
            },
        }
    }
}

/// Decodes a file of this computer.
pub fn file(arguments: &Arguments) -> Result<Report, ApiError> {
    let file = File::open(&arguments.file).map_err(|error| failure(arguments, &error))?;
    report(arguments, &file)
}

/// Decodes a capture that the daemon has.
pub async fn session(client: &Client, arguments: &Arguments) -> Result<Report, ApiError> {
    let session = arguments.session.as_deref().unwrap_or_default();
    let name = arguments.file.to_string_lossy();
    let file = File::from(client.open_capture(session, &name).await?);
    report(arguments, &file)
}

fn failure(arguments: &Arguments, error: &io::Error) -> ApiError {
    let message = format!("{}: {error}", arguments.file.display());
    let (code, action) = match error.kind() {
        io::ErrorKind::InvalidInput => (
            ErrorCode::Unsupported,
            "See the options with `interpres-cli logic decode --help`.",
        ),
        _ => (
            ErrorCode::Internal,
            "Check that it is a whole `.sr` file with digital channels.",
        ),
    };
    let mut result = ApiError::new(code, message, action);
    result.errno = error.raw_os_error();
    result
}

fn report(arguments: &Arguments, file: &File) -> Result<Report, ApiError> {
    let decoded = file
        .try_clone()
        .and_then(Capture::open)
        .and_then(|mut capture| decode(&mut capture, &arguments.protocol.settings()));
    let decoded = decoded.map_err(|error| failure(arguments, &error))?;
    let hash = hash(file).map_err(|error| failure(arguments, &error))?;
    let text = text(&decoded);
    let mut json = json!(decoded);
    json["file"] = json!(arguments.file);
    json["session"] = json!(arguments.session);
    json["sha256"] = json!(hash);
    Ok(Report::Live { json, text })
}

/// Seconds, with as many digits as the rate has.
fn seconds(sample: u64, rate_hz: u64) -> String {
    let digits = rate_hz
        .saturating_sub(1)
        .checked_ilog10()
        .map_or(0, |d| d + 1);
    #[expect(clippy::cast_precision_loss, reason = "a capture is much shorter")]
    let time = sample as f64 / rate_hz as f64;
    format!("{time:.*}", digits as usize)
}

fn way(read: bool) -> &'static str {
    if read { "read" } else { "write" }
}

fn what_text(what: What) -> String {
    let word = |value: Option<u32>| value.map_or("-".into(), |v| format!("0x{v:02x}"));
    match what {
        What::Start => "start".into(),
        What::Restart => "restart".into(),
        What::Stop => "stop".into(),
        What::Address {
            address,
            ten_bits: false,
            read,
        } => format!("0x{address:02x} {}", way(read)),
        What::Address { address, read, .. } => format!("0x{address:03x} {} (10 bits)", way(read)),
        What::AddressHigh { read } => format!("10-bit address, {}", way(read)),
        What::Data { value } => format!("0x{value:02x}"),
        What::Ack => "ack".into(),
        What::Nack => "nack".into(),
        What::Transfer { mosi, miso } => format!("MOSI {}  MISO {}", word(mosi), word(miso)),
        What::Break => "break".into(),
        What::Glitch => "glitch".into(),
        What::Piece { bits } => format!("piece of {bits} bits"),
    }
}

fn problem_text(problem: Problem) -> &'static str {
    match problem {
        Problem::NotAcknowledged => "NO ANSWER",
        Problem::Parity => "WRONG PARITY",
        Problem::Framing => "NO STOP BIT",
        Problem::Incomplete => "INCOMPLETE",
    }
}

fn annotation_text(annotation: &Annotation, uart: bool) -> String {
    let mut text = what_text(annotation.what);
    if let (true, What::Data { value }) = (uart, annotation.what)
        && let Some(letter) = char::from_u32(value.into()).filter(char::is_ascii_graphic)
    {
        let _ = write!(text, " {letter}");
    }
    if let Some(problem) = annotation.problem {
        let _ = write!(text, " {}", problem_text(problem));
    }
    if annotation.doubtful {
        text.push_str(" (doubtful)");
    }
    text
}

fn text(decoded: &Decoded) -> String {
    let mut text = String::new();
    let i2c = matches!(decoded.settings, Settings::I2c { .. });
    let uart = matches!(decoded.settings, Settings::Uart { .. });
    // Writing to a `String` cannot fail.
    for warning in &decoded.warnings {
        let _ = writeln!(text, "{warning}");
    }
    let mut inside = false;
    for annotation in &decoded.annotations {
        // A message of I2C is a line, from its start to its stop.
        if i2c && inside && annotation.what != What::Start {
            text.push_str(", ");
        } else {
            if inside {
                text.push('\n');
            }
            let time = seconds(annotation.start, decoded.rate_hz);
            let _ = write!(text, "{time} s  ");
        }
        text.push_str(&annotation_text(annotation, uart));
        inside = i2c && annotation.what != What::Stop;
        if !inside {
            text.push('\n');
        }
    }
    if inside {
        text.push('\n');
    }
    let mut problems = decoded.annotations.iter().filter(|a| a.problem.is_some());
    let shown: Vec<_> = problems.by_ref().take(20).collect();
    if !shown.is_empty() {
        text.push_str("Problems:\n");
        for annotation in &shown {
            let _ = writeln!(
                text,
                "  samples {} to {}: {}",
                annotation.start,
                annotation.end,
                annotation_text(annotation, uart)
            );
        }
        let more = problems.count();
        if more > 0 {
            let _ = writeln!(text, "  and {more} more, which `--json` shows");
        }
    }
    let _ = writeln!(
        text,
        "{} results in {} samples at {}.",
        decoded.annotations.len(),
        decoded.samples,
        rate_text(decoded.rate_hz)
    );
    text
}

#[cfg(test)]
mod tests {
    use super::seconds;

    #[test]
    fn times_are_not_finer_than_the_rate() {
        assert_eq!(seconds(1, 1_000_000), "0.000001");
        assert_eq!(seconds(1, 24_000_000), "0.00000004");
        assert_eq!(seconds(3, 1), "3");
    }
}
