// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The `uart` commands.

use std::{fmt::Write as _, time::Duration};

use clap::{Args, Subcommand, ValueEnum};
use interpres_client::{
    ApiError, Client, ErrorCode, LiveStream, Losses, RS232_MV, RS485_MV, ReceptionErrors,
    StreamRecord, UartCandidate, UartDetection, UartParity, UartPort, UartSettings,
};
use serde_json::json;

use crate::{
    agent::Agent,
    i2c::{declare, millivolts},
    output::{self, Report, hex},
};

#[derive(Subcommand)]
pub enum Uart {
    /// Show what arrives, without sending anything.
    Monitor {
        #[command(flatten)]
        port: PortArguments,
        /// Stop after this many seconds. Without this, until Ctrl+C.
        #[arg(long, value_name = "SECONDS", value_parser = seconds)]
        seconds: Option<Duration>,
    },
    /// Look for the speed by listening, without sending anything.
    Detect {
        /// Bus from `bridges`, such as `mcp2221-0001/uart0`.
        bus: String,
        /// Speeds to try, separated by commas, instead of the usual ones.
        #[arg(long, value_delimiter = ',')]
        speeds: Vec<u32>,
        /// Longest search.
        #[arg(long, default_value = "20", value_parser = clap::value_parser!(u32).range(1..=120))]
        seconds: u32,
    },
    /// Send something, after a confirmation, and show the answer.
    Send {
        #[command(flatten)]
        port: PortArguments,
        /// Text to send, or bytes such as "02 31 03" with `--bytes`.
        data: String,
        /// `data` is hexadecimal bytes.
        #[arg(long)]
        bytes: bool,
        /// What to send after the data.
        #[arg(long, value_enum, default_value = "none")]
        ending: Ending,
        /// Level of the lines: 3.3 or 5 volts, rs232 or rs485.
        #[arg(long, value_parser = level)]
        voltage: Option<u32>,
        /// How long to wait for an answer.
        #[arg(long, value_name = "SECONDS", default_value = "1", value_parser = seconds)]
        seconds: Duration,
    },
}

#[derive(Args)]
pub struct PortArguments {
    /// Bus from `bridges`, such as `mcp2221-0001/uart0`.
    bus: String,
    /// Speed, such as 115200.
    #[arg(short, long)]
    baud: u32,
    /// Data bits, parity (N, E or O) and stop bits.
    #[arg(short, long, default_value = "8N1", value_parser = format)]
    format: Format,
    /// Show the bytes in hexadecimal, with the seconds since the first one.
    #[arg(long)]
    hex: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Format {
    data_bits: u8,
    parity: UartParity,
    stop_bits: u8,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
pub enum Ending {
    None,
    Cr,
    Lf,
    Crlf,
}

impl Ending {
    fn bytes(self) -> &'static [u8] {
        match self {
            Self::None => b"",
            Self::Cr => b"\r",
            Self::Lf => b"\n",
            Self::Crlf => b"\r\n",
        }
    }
}

pub fn format(text: &str) -> Result<Format, String> {
    let wrong = || "it must be like 8N1, 7E1 or 8O2".to_owned();
    let &[data @ b'5'..=b'8', parity, stop @ b'1'..=b'2'] = text.as_bytes() else {
        return Err(wrong());
    };
    Ok(Format {
        data_bits: data - b'0',
        parity: match parity.to_ascii_uppercase() {
            b'N' => UartParity::None,
            b'E' => UartParity::Even,
            b'O' => UartParity::Odd,
            _ => return Err(wrong()),
        },
        stop_bits: stop - b'0',
    })
}

pub fn seconds(text: &str) -> Result<Duration, String> {
    let seconds: f64 = text.parse().map_err(|_| "it is not a number")?;
    Duration::try_from_secs_f64(seconds).map_err(|error| error.to_string())
}

pub fn level(text: &str) -> Result<u32, String> {
    if text.eq_ignore_ascii_case("rs232") {
        return Ok(RS232_MV);
    }
    if text.eq_ignore_ascii_case("rs485") {
        return Ok(RS485_MV);
    }
    millivolts(text).map_err(|_| "it must be 3.3, 5, rs232 or rs485".into())
}

/// What the user wants to send.
pub fn message(data: &str, bytes: bool, ending: Ending) -> Result<Vec<u8>, ApiError> {
    let mut message = if bytes {
        parse_bytes(data).ok_or_else(|| {
            ApiError::new(
                ErrorCode::Unsupported,
                "The data is not hexadecimal bytes",
                "Write two digits for each byte, such as \"02 31 03\".",
            )
        })?
    } else {
        data.into()
    };
    message.extend(ending.bytes());
    Ok(message)
}

fn parse_bytes(text: &str) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    for word in text.split_whitespace() {
        let digits = word.strip_prefix("0x").unwrap_or(word).as_bytes();
        if digits.len() % 2 != 0 || !digits.iter().all(u8::is_ascii_hexdigit) {
            return None;
        }
        for pair in digits.chunks(2) {
            let pair = std::str::from_utf8(pair).ok()?;
            bytes.push(u8::from_str_radix(pair, 16).ok()?);
        }
    }
    Some(bytes)
}

/// Turns what arrives into text that cannot control the terminal.
#[derive(Default)]
struct Printable {
    /// A character that is not complete yet.
    partial: Vec<u8>,
    after_cr: bool,
}

impl Printable {
    fn add(&mut self, bytes: &[u8]) -> String {
        let mut text = String::new();
        self.partial.extend(bytes);
        let pending = std::mem::take(&mut self.partial);
        let mut rest = &pending[..];
        while !rest.is_empty() {
            match std::str::from_utf8(rest) {
                Ok(valid) => {
                    self.add_text(valid, &mut text);
                    break;
                }
                Err(error) => {
                    let (valid, wrong) = rest.split_at(error.valid_up_to());
                    self.add_text(std::str::from_utf8(valid).unwrap_or_default(), &mut text);
                    let Some(length) = error.error_len() else {
                        self.partial = wrong.to_vec();
                        break;
                    };
                    self.end_cr(&mut text);
                    for byte in &wrong[..length] {
                        // Writing to a `String` cannot fail.
                        let _ = write!(text, "\\x{byte:02x}");
                    }
                    rest = &wrong[length..];
                }
            }
        }
        text
    }

    fn add_text(&mut self, valid: &str, text: &mut String) {
        for character in valid.chars() {
            if character != '\n' {
                self.end_cr(text);
            }
            self.after_cr = character == '\r';
            match character {
                '\r' => {}
                '\n' | '\t' => text.push(character),
                c if c.is_control() => {
                    let _ = write!(text, "\\x{:02x}", u32::from(c));
                }
                c => text.push(c),
            }
        }
    }

    /// A carriage return without a line feed also starts a line.
    fn end_cr(&mut self, text: &mut String) {
        if std::mem::take(&mut self.after_cr) {
            text.push('\n');
        }
    }
}

/// Shows the bytes of a stream until it ends.
pub async fn show(
    bus: &str,
    stream: LiveStream,
    hex: bool,
    time: Option<Duration>,
    json: bool,
) -> Result<(), ApiError> {
    let mut viewer = Viewer {
        bus,
        stream,
        hex,
        json,
        printable: Printable::default(),
        first_ns: None,
    };
    viewer.show(time).await
}

/// Shows a stream until it ends.
struct Viewer<'a> {
    bus: &'a str,
    stream: LiveStream,
    hex: bool,
    json: bool,
    printable: Printable,
    first_ns: Option<u64>,
}

impl Viewer<'_> {
    /// Returns whether to continue.
    async fn show_next(&mut self) -> Result<bool, ApiError> {
        Ok(match self.stream.next().await? {
            Some(StreamRecord::Data { time_ns, data, .. }) => self.data(time_ns, &data),
            Some(StreamRecord::Loss(losses)) => self.warn(
                &json!({ "lost": {
                    "by_this_program": losses.client,
                    "by_interpres": losses.source,
                    "unknown_amount": losses.source_unknown,
                }}),
                &loss_text(losses),
            ),
            Some(StreamRecord::Errors(errors)) => {
                self.warn(&json!({ "reception_errors": errors }), &errors_text(errors))
            }
            Some(StreamRecord::Hello { .. }) => true,
            Some(StreamRecord::End { reason }) => {
                return Err(ApiError::new(
                    ErrorCode::Disconnected,
                    format!("The reception ended: {reason}"),
                    "Check the cable. What arrived is in the session.",
                )
                .on_bus(self.bus));
            }
            None => false,
        })
    }

    fn data(&mut self, time_ns: u64, data: &[u8]) -> bool {
        let text = if self.hex {
            let first = *self.first_ns.get_or_insert(time_ns);
            // The clock of the computer can be corrected backwards.
            let since = Duration::from_nanos(time_ns.saturating_sub(first));
            let bytes: Vec<_> = data.iter().map(|byte| format!("{byte:02x}")).collect();
            format!("{:>10.3}  {}\n", since.as_secs_f64(), bytes.join(" "))
        } else {
            self.printable.add(data)
        };
        let json = json!({ "time_us": time_ns / 1000, "data": hex(data) });
        output::print_now(&Report::Live { json, text }, self.json)
    }

    fn warn(&self, json: &serde_json::Value, text: &str) -> bool {
        if self.json {
            let report = Report::Live {
                json: json.clone(),
                text: String::new(),
            };
            return output::print_now(&report, true);
        }
        eprintln!("warning: {text}");
        true
    }

    async fn show(&mut self, time: Option<Duration>) -> Result<(), ApiError> {
        until(time, async || self.show_next().await).await
    }
}

/// Repeats `next` until Ctrl+C, the end of the time, or until it returns false.
pub async fn until(
    time: Option<Duration>,
    mut next: impl AsyncFnMut() -> Result<bool, ApiError>,
) -> Result<(), ApiError> {
    let end = async {
        match time {
            Some(time) => tokio::time::sleep(time).await,
            None => std::future::pending().await,
        }
    };
    tokio::pin!(end);
    loop {
        tokio::select! {
            more = next() => if !more? {
                return Ok(());
            },
            () = &mut end => return Ok(()),
            _ = tokio::signal::ctrl_c() => return Ok(()),
        }
    }
}

fn loss_text(losses: Losses) -> String {
    let mut parts = Vec::new();
    if losses.client > 0 {
        parts.push(format!(
            "this program was slow and did not show {} pieces, which are in the session",
            losses.client
        ));
    }
    if losses.source > 0 || losses.source_unknown {
        parts.push("the port received more than it could store, and some bytes were lost".into());
    }
    parts.join("; ")
}

fn errors_text(errors: ReceptionErrors) -> String {
    format!(
        "reception errors: {} framing, {} parity, {} breaks, {} overruns. Some bytes are wrong. \
         Check the speed and the format.",
        errors.framing, errors.parity, errors.breaks, errors.overrun
    )
}

pub fn settings(baud: u32, format: Format) -> UartSettings {
    UartSettings {
        baud,
        data_bits: format.data_bits,
        parity: format.parity,
        stop_bits: format.stop_bits,
    }
}

/// What the user must know before trusting what they see.
fn notes(settings: &UartSettings, port: &UartPort) -> String {
    let mut notes = String::new();
    if port.baud != settings.baud {
        let _ = writeln!(notes, "The bridge uses {} baud.", port.baud);
    }
    if !port.errors_available {
        notes.push_str("This bridge does not report reception errors.\n");
    }
    notes
}

async fn open<'a>(
    client: &Client,
    arguments: &'a PortArguments,
    json: bool,
) -> Result<Viewer<'a>, ApiError> {
    let format = arguments.format;
    let settings = settings(arguments.baud, format);
    let bus = &arguments.bus;
    let (port, stream) = client.uart_monitor(bus, &settings).await?;
    if json {
        let json = json!({ "port": port });
        let text = String::new();
        output::print_now(&Report::Live { json, text }, true);
    } else {
        eprint!("{}", notes(&settings, &port));
    }
    Ok(Viewer {
        bus,
        stream,
        hex: arguments.hex,
        json,
        printable: Printable::default(),
        first_ns: None,
    })
}

pub async fn execute(client: &Client, command: &Uart, json: bool) -> Result<Report, ApiError> {
    let bus = match command {
        Uart::Monitor { port, .. } | Uart::Send { port, .. } => &port.bus,
        Uart::Detect { bus, .. } => bus,
    };
    client.acquire(bus).await?;
    let result = run(client, command, json).await;
    // Also after a failure, so that the next command finds the port free.
    let released = client.release(bus).await;
    let report = result?;
    released.map(|()| report)
}

async fn run(client: &Client, command: &Uart, json: bool) -> Result<Report, ApiError> {
    match command {
        Uart::Monitor { port, seconds } => {
            let mut viewer = open(client, port, json).await?;
            viewer.show(*seconds).await.map(|()| Report::Nothing)
        }
        Uart::Detect {
            bus,
            speeds,
            seconds,
        } => {
            if !json {
                eprintln!("Listening for up to {seconds} s. Restart the device if it is silent.");
            }
            let found = client.uart_detect(bus, speeds, *seconds).await?;
            Ok(Report::Live {
                json: detection_json(&found),
                text: detection_text(&found),
            })
        }
        Uart::Send {
            port,
            data,
            bytes,
            ending,
            voltage,
            seconds,
        } => {
            let message = message(data, *bytes, *ending)?;
            let mut viewer = open(client, port, json).await?;
            declare(client, &port.bus, *voltage).await?;
            let agent = Agent::start(&client.name());
            client.uart_send(&port.bus, &message).await?;
            drop(agent);
            viewer.show(Some(*seconds)).await.map(|()| Report::Nothing)
        }
    }
}

fn detection_json(found: &UartDetection) -> serde_json::Value {
    let candidate = |candidate: &UartCandidate| {
        json!({
            "baud": candidate.baud,
            "confidence": candidate.confidence,
            "format": candidate.format,
            "evidence": candidate.evidence,
            "sample": hex(&candidate.sample),
        })
    };
    json!({
        "baud": (found.baud != 0).then_some(found.baud),
        "traffic": !found.candidates.is_empty(),
        "candidates": found.candidates.iter().map(candidate).collect::<Vec<_>>(),
        "refused": found.refused,
    })
}

fn detection_text(found: &UartDetection) -> String {
    let mut text = String::new();
    // Writing to a `String` cannot fail.
    let _ = match (found.candidates.first(), found.baud) {
        (None, _) => writeln!(
            text,
            "No traffic. Check the wiring, or restart the device during the search."
        ),
        (Some(_), 0) => writeln!(
            text,
            "The speed could not be decided. Try these and compare what you see."
        ),
        (Some(best), baud) => writeln!(
            text,
            "Probably {baud} baud, {}. Check that the text makes sense.",
            best.format
        ),
    };
    for candidate in &found.candidates {
        let _ = writeln!(
            text,
            "{:>7} {}  {:.2}  {}",
            candidate.baud,
            candidate.format,
            candidate.confidence,
            candidate.evidence.join(", ")
        );
    }
    if let Some(best) = found.candidates.first() {
        let sample = Printable::default().add(&best.sample);
        let _ = writeln!(text, "Received at {} baud:", best.baud);
        for line in sample.lines() {
            let _ = writeln!(text, "  {line}");
        }
    }
    if !found.refused.is_empty() {
        let refused: Vec<_> = found.refused.iter().map(u32::to_string).collect();
        let _ = writeln!(text, "The bridge does not accept {}.", refused.join(", "));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_and_levels_are_understood() {
        let parsed = format("7e2").expect("it is valid");
        let expected = Format {
            data_bits: 7,
            parity: UartParity::Even,
            stop_bits: 2,
        };
        assert_eq!(parsed, expected);
        for text in ["", "8N", "9N1", "8X1", "8N3", "8N1 ", "4N1"] {
            assert!(format(text).is_err(), "{text}");
        }
        assert_eq!(level("RS232"), Ok(RS232_MV));
        assert_eq!(level("rs485"), Ok(RS485_MV));
        assert_eq!(level("3.3"), Ok(3300));
        assert!(level("12").is_err());
    }

    #[test]
    fn bytes_are_accepted_in_every_usual_form() {
        for text in ["02 31 ff", "0x02 0x31 0xFF", "0231ff"] {
            assert_eq!(parse_bytes(text), Some(vec![0x02, 0x31, 0xff]), "{text}");
        }
        for text in ["2", "0x", "zz", "02 3", "+1"] {
            let bytes = parse_bytes(text);
            assert!(bytes.is_none_or(|b| b.is_empty()), "{text}");
        }
    }

    #[test]
    fn what_arrives_cannot_control_the_terminal() {
        let mut printable = Printable::default();
        assert_eq!(printable.add(b"U-Boot\r"), "U-Boot");
        assert_eq!(printable.add(b"\nok\r10%\r"), "\nok\n10%");
        assert_eq!(printable.add(b"20%\ta"), "\n20%\ta");
        assert_eq!(
            printable.add(b"\x1b[2J\x07\x00\x7f\xff"),
            "\\x1b[2J\\x07\\x00\\x7f\\xff"
        );
        // C1 controls are also understood by some terminals.
        assert_eq!(printable.add("\u{9b}".as_bytes()), "\\x9b");
        // A character that arrives in two parts.
        assert_eq!(printable.add(b"a\xc3"), "a");
        assert_eq!(printable.add(b"\xb1o"), "ño");
        assert_eq!(printable.add(b"\xc3z"), "\\xc3z");
    }
}
