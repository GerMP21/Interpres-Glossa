// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Results as text or JSON, and exit codes.

use std::{
    fmt::Write as _,
    io::{self, Write as _},
    path::Path,
};

use crate::{flash, logic, lora, onewire, pwm, radio, sensors};
use interpres_client::{
    AdcReading, ApiError, Bridge, BridgeChange, BusState, BusStatus, Capabilities, ChangeKind,
    EdgesStarted, ErrorCode, FlagState, GpioDirection, GpioLine, I2cData, I2cMethod, I2cScan,
    IrCode, IrDevice, LimitSource, PowerWarning, RS232_MV, RS485_MV, SessionInfo, SessionState,
    Version,
};
use interpres_client::{
    FlashDump, FlashIdentity, LogicCapture, LogicDevice, LoraBoard, LoraCapture, OneWireSearch,
    OneWireStatus, OneWireTemperature, PwmChannel, PwmSignal, RadioReceiver, SensorsCapture,
    SpectrumCapture,
};
use interpres_common::{
    Answer, ChipValues, SpiAnswer, Watched, chip_notices, clock_difference, quantity_note,
    report::Language, runner::Outcome,
};
use interpres_common::{
    script::{ScriptError, Step},
    syntax::SyntaxError,
};
use interpres_decoders::profiles::{self, DATE};
use serde::Serialize;
use serde_json::json;

/// Version of the JSON output. It grows when a field changes or disappears.
const SCHEMA: u32 = 1;

/// How the program ended. The values are part of the public interface.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Exit {
    Success = 0,
    Internal = 1,
    Usage = 2,
    Connection = 3,
    Permission = 4,
    Bus = 5,
}

const EXIT_CODES: [(Exit, &str); 6] = [
    (Exit::Success, "Success"),
    (Exit::Internal, "Unexpected failure"),
    (Exit::Usage, "Invalid command, argument or request"),
    (
        Exit::Connection,
        "The daemon is stopped, unreachable or incompatible",
    ),
    (Exit::Permission, "Permission denied"),
    (Exit::Bus, "The bus or the device failed"),
];

impl From<ErrorCode> for Exit {
    fn from(code: ErrorCode) -> Self {
        match code {
            ErrorCode::DaemonUnavailable | ErrorCode::IncompatibleVersion => Self::Connection,
            ErrorCode::PermissionDenied => Self::Permission,
            ErrorCode::UnknownBus
            | ErrorCode::NotAcquired
            | ErrorCode::Unsupported
            | ErrorCode::VoltageRequired
            | ErrorCode::ConfirmationRequired
            | ErrorCode::SessionOpen => Self::Usage,
            ErrorCode::Busy
            | ErrorCode::Degraded
            | ErrorCode::NoResponse
            | ErrorCode::Timeout
            | ErrorCode::Disconnected
            | ErrorCode::BusFailure => Self::Bus,
            ErrorCode::NotRecorded | ErrorCode::Internal => Self::Internal,
        }
    }
}

pub fn exit_codes_help() -> String {
    let mut help = String::from("Exit codes:\n");
    for (code, meaning) in EXIT_CODES {
        let _ = writeln!(help, "  {}  {meaning}", code as i32);
    }
    help
}

/// The result of a command.
#[derive(Debug)]
pub enum Report {
    Status(Capabilities),
    Capabilities(Capabilities),
    Bridges(Vec<Bridge>),
    Change(BridgeChange),
    /// The kernel reported overcurrent.
    Power(PowerWarning),
    I2cScan(I2cScan),
    GpioLines(Vec<GpioLine>),
    GpioLevel {
        line: u32,
        high: bool,
    },
    /// The edges of some lines, once they are not watched any more.
    Edges(Watched),
    /// A signal that lasts until its bus is released.
    PwmSignal(PwmSignal),
    /// An output that lasts as long as the command.
    GpioHeld {
        line: u32,
        high: bool,
        only_output: bool,
    },
    GpioReleased {
        line: u32,
        only_output: bool,
    },
    Adc(AdcReading),
    OneWire(OneWireStatus),
    OneWireSearch(OneWireSearch),
    Temperature(OneWireTemperature),
    PwmChannels(Vec<PwmChannel>),
    PwmRounded(PwmSignal),
    /// A signal that lasts as long as the command.
    PwmHeld(PwmSignal),
    PwmReleased {
        channel: u32,
    },
    IrDevice(IrDevice),
    IrCode {
        code: IrCode,
        file: String,
    },
    IrSent,
    I2cData(I2cData),
    I2cWrite {
        address: u8,
        register: Option<u16>,
        data: Vec<u8>,
        verified: bool,
    },
    Spi(SpiAnswer),
    Flash(FlashIdentity),
    FlashDump(FlashDump),
    Logic(LogicDevice),
    LogicCapture(LogicCapture),
    Radio(RadioReceiver),
    Spectrum(SpectrumCapture),
    Sensors(SensorsCapture),
    LoraBoard(LoraBoard),
    LoraNodes(LoraCapture),
    /// Sessions, and what to say if there are none.
    Sessions(Vec<SessionInfo>, &'static str),
    /// The values of a known chip.
    Chip(ChipValues),
    /// A part of a stream, in both forms.
    Live {
        json: serde_json::Value,
        text: String,
    },
    /// A step of a script and how it ended.
    Step(Step, Outcome),
    /// Everything was already printed.
    Nothing,
    /// Everything was already printed, failures included.
    Ended(Exit),
}

#[derive(Serialize)]
struct Status<'a> {
    running: bool,
    api_version: Version,
    program_version: &'a str,
    power_warnings: &'a [PowerWarning],
}

#[derive(Serialize)]
struct Data {
    /// Hexadecimal, as in the session files.
    data: String,
    method: I2cMethod,
}

#[derive(Serialize)]
struct Written {
    written: String,
    verified: bool,
}

/// An analog reading, with `null` for what is not known.
#[derive(Serialize)]
struct Reading<'a> {
    channel: u32,
    raw: i32,
    min_raw: i32,
    max_raw: i32,
    scale_mv: Option<f64>,
    millivolts: Option<f64>,
    reference: &'a str,
    saturated: bool,
    notes: &'a [String],
}

#[derive(Serialize)]
struct Success<T> {
    schema: u32,
    result: T,
}

#[derive(Serialize)]
struct Failure<'a> {
    schema: u32,
    error: ErrorBody<'a>,
}

#[derive(Serialize)]
struct ErrorBody<'a> {
    code: &'a str,
    bus: Option<&'a str>,
    message: &'a str,
    action: &'a str,
    errno: Option<i32>,
}

impl Report {
    fn json(&self) -> serde_json::Result<String> {
        match self {
            Self::Status(capabilities) => to_line(&Success {
                schema: SCHEMA,
                result: Status {
                    running: true,
                    api_version: capabilities.api_version,
                    program_version: &capabilities.program_version,
                    power_warnings: &capabilities.power_warnings,
                },
            }),
            Self::Capabilities(result) => success(result),
            Self::Bridges(result) => success(result),
            Self::Change(result) => success(result),
            Self::Power(warning) => success(&json!({ "kind": "overcurrent", "warning": warning })),
            Self::I2cScan(result) => success(result),
            Self::GpioLines(result) => success(result),
            Self::GpioLevel { line, high } => success(&json!({ "line": line, "high": high })),
            Self::Edges(watched) => success(&edges_json(watched)),
            Self::GpioHeld { line, high, .. } => {
                success(&json!({ "line": line, "high": high, "state": "output" }))
            }
            Self::PwmSignal(signal) => success(signal),
            Self::GpioReleased { line, only_output } => {
                let state = if *only_output { "low" } else { "input" };
                success(&json!({ "line": line, "state": state }))
            }
            Self::OneWire(status) => success(status),
            Self::PwmChannels(channels) => success(channels),
            Self::PwmRounded(signal) => success(signal),
            Self::PwmHeld(signal) => success(&json!({
                "channel": signal.channel,
                "period_ns": signal.period_ns,
                "pulse_ns": signal.pulse_ns,
                "state": "on",
            })),
            Self::PwmReleased { channel } => {
                success(&json!({ "channel": channel, "state": "off" }))
            }
            Self::OneWireSearch(search) => success(search),
            Self::Temperature(temperature) => success(&json!({
                "number": temperature.number,
                "celsius": temperature.celsius,
                "resolution_bits": temperature.resolution_bits,
                "may_be_initial": temperature.may_be_initial,
                "memory": hex(&temperature.memory),
            })),
            Self::IrDevice(device) => success(device),
            Self::IrCode { code, file } => success(&json!({ "code": code, "file": file })),
            Self::IrSent => success(&json!({ "state": "sent" })),
            Self::Adc(reading) => success(&Reading {
                channel: reading.channel,
                raw: reading.raw,
                min_raw: reading.min_raw,
                max_raw: reading.max_raw,
                scale_mv: reading.scale_known.then_some(reading.scale_mv),
                millivolts: reading.scale_known.then_some(reading.millivolts),
                reference: &reading.reference,
                saturated: reading.saturated,
                notes: &reading.notes,
            }),
            Self::I2cData(result) => success(&Data {
                data: hex(&result.data),
                method: result.method,
            }),
            Self::I2cWrite { data, verified, .. } => success(&Written {
                written: hex(data),
                verified: *verified,
            }),
            Self::Spi(answer) => success(&json!({
                "data": hex(answer.asked()),
                "received": hex(&answer.result.data),
                "clock": {
                    "requested_hz": answer.result.requested_hz,
                    "accepted_hz": answer.result.accepted_hz,
                    "effective": answer.result.effective_clock,
                },
            })),
            Self::Flash(identity) => success(&identity_json(identity)),
            Self::FlashDump(dump) => success(&dump_json(dump)),
            Self::Logic(device) => success(device),
            Self::LogicCapture(capture) => success(&capture_json(capture)),
            Self::Radio(receiver) => success(&radio::receiver_json(receiver)),
            Self::Spectrum(capture) => success(&radio::capture_json(capture)),
            Self::Sensors(capture) => success(&sensors::capture_json(capture)),
            Self::LoraBoard(board) => success(&lora::board_json(board)),
            Self::LoraNodes(capture) => success(&lora::capture_json(capture)),
            Self::Sessions(result, _) => success(result),
            Self::Chip(chip) => success(&chip_json(chip)),
            Self::Live { json, .. } => success(json),
            Self::Step(step, outcome) => success(&step_json(step, outcome)),
            Self::Nothing | Self::Ended(_) => Ok(String::new()),
        }
    }

    fn text(&self) -> String {
        match self {
            Self::Status(capabilities) => {
                let mut text = format!(
                    "Interpres {} is running (API {})\n",
                    capabilities.program_version, capabilities.api_version
                );
                text.extend(capabilities.power_warnings.iter().map(power_text));
                text
            }
            Self::Power(warning) => power_text(warning),
            Self::Capabilities(capabilities) => {
                let mut text = format!(
                    "Program  {}\nAPI      {}\n\nBuses\n",
                    capabilities.program_version, capabilities.api_version
                );
                if capabilities.status.is_empty() {
                    text.push_str("  none\n");
                }
                for status in &capabilities.status {
                    let _ = write!(text, "  {:<32}{}", status.bus, state_text(status));
                    text.push('\n');
                }
                text.push_str("\nFlags\n");
                for flag in &capabilities.flags {
                    let state = match flag.state {
                        FlagState::On => "on",
                        FlagState::Off => "off",
                        FlagState::NotCompiled => "not in this program",
                    };
                    let _ = writeln!(text, "  {:<16}{state}", flag.name);
                }
                text
            }
            Self::Bridges(bridges) if bridges.is_empty() => "No bridges connected\n".into(),
            Self::Bridges(bridges) => {
                let texts: Vec<_> = bridges.iter().map(bridge_text).collect();
                texts.join("\n")
            }
            Self::Change(change) => {
                let kind = match change.kind {
                    ChangeKind::Connected => "connected",
                    ChangeKind::Changed => "changed",
                    ChangeKind::Disconnected => "disconnected",
                };
                let buses: Vec<_> = change
                    .bridge
                    .buses
                    .iter()
                    .map(|bus| bus.protocol.as_str())
                    .collect();
                format!("{kind:<13}{}  {}\n", change.bridge.id, buses.join(" "))
            }
            Self::I2cScan(scan) => scan_text(scan),
            Self::GpioLines(lines) => lines_text(lines),
            Self::GpioLevel { line, high } => format!("Line {line} is {}.\n", level(*high)),
            Self::Edges(watched) => edges_text(watched),
            Self::GpioHeld {
                line,
                high,
                only_output,
            } => format!(
                "Line {line} is {}. It {} when this command ends.\n",
                level(*high),
                if *only_output {
                    "goes low"
                } else {
                    "becomes an input"
                }
            ),
            Self::PwmSignal(signal) => pwm::signal_line(signal),
            Self::GpioReleased { line, only_output } if *only_output => {
                format!("Line {line} is low. It can only be an output.\n")
            }
            Self::GpioReleased { line, .. } => format!("Line {line} is an input again.\n"),
            Self::IrDevice(device) => ir_device_text(*device),
            Self::IrCode { code, file } => ir_code_text(code, file),
            Self::IrSent => {
                "Sent once. Nobody can know from here whether a device obeyed.\n".into()
            }
            Self::Adc(reading) => adc_text(reading),
            Self::OneWire(status) => onewire::status_text(status),
            Self::PwmChannels(channels) => pwm::channels_text(channels),
            Self::PwmRounded(signal) => pwm::rounded_text(signal),
            Self::PwmHeld(signal) => pwm::held_text(signal),
            Self::PwmReleased { channel } => {
                format!("Channel {channel} is off, and its pin is an input again.\n")
            }
            Self::OneWireSearch(search) => onewire::search_text(search),
            Self::Temperature(temperature) => onewire::temperature_text(temperature),
            Self::I2cData(result) => bytes_text(&result.data),
            Self::I2cWrite {
                address,
                register,
                data,
                verified,
            } => {
                let unit = if data.len() == 1 { "byte" } else { "bytes" };
                let mut text = format!("Wrote {} {unit} to 0x{address:02x}", data.len());
                if let Some(register) = register {
                    let _ = write!(text, ", register 0x{register:02x}");
                }
                text.push('.');
                if *verified {
                    text.push_str(" The device returned the same when read.");
                }
                text.push('\n');
                text
            }
            Self::Spi(answer) => spi_text(answer),
            Self::Flash(identity) => flash::identity_text(identity),
            Self::FlashDump(dump) => flash::dump_text(dump),
            Self::Logic(device) => logic::device_text(device),
            Self::LogicCapture(capture) => logic::capture_text(capture),
            Self::Radio(receiver) => radio::receiver_text(receiver),
            Self::Spectrum(capture) => radio::capture_text(capture),
            Self::Sensors(capture) => sensors::capture_text(capture),
            Self::LoraBoard(board) => lora::board_text(board),
            Self::LoraNodes(capture) => lora::capture_text(capture),
            Self::Sessions(sessions, none) if sessions.is_empty() => format!("{none}\n"),
            Self::Sessions(sessions, _) => sessions.iter().map(session_text).collect(),
            Self::Chip(chip) => chip_text(chip),
            Self::Live { text, .. } => text.clone(),
            Self::Step(step, outcome) => step_text(step, outcome),
            Self::Nothing | Self::Ended(_) => String::new(),
        }
    }
}

impl From<Answer> for Report {
    fn from(answer: Answer) -> Self {
        match answer {
            Answer::Data(data) => Self::I2cData(data),
            Answer::Written { address, data } => Self::I2cWrite {
                address,
                register: None,
                data,
                verified: false,
            },
            Answer::Spi(answer) => Self::Spi(answer),
            Answer::Scan(scan) => Self::I2cScan(scan),
            Answer::Chip(values) => Self::Chip(*values),
            Answer::Lines(lines) => Self::GpioLines(lines),
            Answer::Level { line, high } => Self::GpioLevel { line, high },
            Answer::Adc(reading) => Self::Adc(reading),
            Answer::OneWire(search) => Self::OneWireSearch(search),
            Answer::Temperature(temperature) => Self::Temperature(temperature),
            Answer::Voltage(check) => {
                if !check.warning.is_empty() {
                    eprintln!("warning: {}", check.warning);
                }
                Self::Nothing
            }
            Answer::Edges(watched) => Self::Edges(watched),
            Answer::Released => Self::Nothing,
            Answer::Rounded(signal) => Self::PwmRounded(signal),
            Answer::Signal(signal) => Self::PwmSignal(signal),
        }
    }
}

/// The notice that a result without losses cannot do without.
const LAST_EDGES: &str = "If the board lost the last edges, it did not say so.";

fn edges_json(watched: &Watched) -> serde_json::Value {
    let lines: Vec<_> = watched
        .totals
        .lines
        .iter()
        .map(|(line, own)| {
            json!({
                "line": line, "rising": own.rising, "falling": own.falling, "lost": own.lost,
            })
        })
        .collect();
    json!({
        "session": watched.started.session,
        "file": watched.started.file,
        "lines": lines,
        "times_that_the_bridge_lost_some": watched.totals.bridge_lost,
        "not_received": watched.not_received,
        "last_unknown": true,
    })
}

fn edges_text(watched: &Watched) -> String {
    let mut text = String::new();
    for (line, own) in &watched.totals.lines {
        let _ = write!(
            text,
            "Line {line}: {} rising, {} falling",
            own.rising, own.falling
        );
        if own.lost > 0 {
            let _ = write!(text, ", {} lost by Linux", own.lost);
        }
        text += ".\n";
    }
    let times = watched.totals.bridge_lost;
    if times > 0 {
        let _ = writeln!(
            text,
            "The bridge lost some {times} times. How many is not known."
        );
    }
    if watched.not_received > 0 {
        let count = watched.not_received;
        let _ = writeln!(
            text,
            "This program did not receive {count}, which are in the session."
        );
    }
    if watched.totals.edges() == 0 {
        return text + "No edge was seen. " + LAST_EDGES + "\n";
    }
    let _ = writeln!(text, "{LAST_EDGES}");
    let EdgesStarted { session, file } = &watched.started;
    // The one of another computer is there.
    if !file.is_empty() {
        let _ = writeln!(text, "They are in {file} of the session {session}.");
    }
    text
}

fn step_text(step: &Step, outcome: &Outcome) -> String {
    let result = match outcome {
        Outcome::Bus(bus) => format!("{bus}\n"),
        Outcome::Waited => String::new(),
        Outcome::Matched => "It is the expected value.\n".into(),
        Outcome::NotCompared => "Not compared: the operation before failed.\n".into(),
        Outcome::Failed(error) => format!("Failed, and the script allows it: {}\n", error.message),
        Outcome::Answer(answer) => Report::from(answer.clone()).text(),
    };
    let mut text = format!("{:>4}  {}\n", step.line, step.text);
    for line in result.lines() {
        let _ = writeln!(text, "      {line}");
    }
    text
}

fn step_json(step: &Step, outcome: &Outcome) -> serde_json::Value {
    let (state, answer) = match outcome {
        Outcome::Bus(bus) => ("done", json!({ "bus": bus })),
        Outcome::Waited => ("done", json!(null)),
        Outcome::Matched => ("matched", json!(null)),
        Outcome::NotCompared => ("not_compared", json!(null)),
        Outcome::Failed(error) => {
            let error = json!({ "code": error.code.as_str(), "message": error.message });
            ("failed", error)
        }
        Outcome::Answer(answer) => {
            // The same as the command alone gives.
            let line = Report::from(answer.clone()).json().unwrap_or_default();
            let mut value: serde_json::Value = serde_json::from_str(&line).unwrap_or_default();
            ("done", value["result"].take())
        }
    };
    json!({ "line": step.line, "command": step.text, "state": state, "answer": answer })
}

/// Points to an error in the line of a script.
pub fn script_error(file: &Path, error: &ScriptError, line: &str, as_json: bool) -> Exit {
    if !as_json {
        eprintln!("{}, line {}:", file.display(), error.line);
        return syntax(line, &error.error, false);
    }
    let body = ErrorBody {
        code: "usage",
        bus: None,
        message: &error.to_string(),
        action: "Correct the script. Nothing was sent.",
        errno: None,
    };
    print(failure(&body), Exit::Usage)
}

/// A table with the same layout as `i2cdetect`, which technicians know.
fn scan_text(scan: &I2cScan) -> String {
    let mut text = String::from("     0  1  2  3  4  5  6  7  8  9  a  b  c  d  e  f\n");
    for row in 0..8_u8 {
        let _ = write!(text, "{row}0:");
        for address in row * 16..row * 16 + 16 {
            let mark = match address {
                0..=0x07 => "  ".into(),
                0x78.. => break,
                _ if scan.present.contains(&address) => format!("{address:02x}"),
                _ if scan.used_by_kernel.contains(&address) => "UU".into(),
                _ if scan.untested.contains(&address) => "??".into(),
                _ if scan.failed.iter().any(|f| f.address == address) => "!!".into(),
                _ => "--".into(),
            };
            let _ = write!(text, " {mark}");
        }
        text.push('\n');
    }
    for failure in &scan.failed {
        let _ = writeln!(text, "0x{:02x}: {}", failure.address, failure.message);
    }
    let _ = writeln!(
        text,
        "{} addresses were probed by reading a byte, and the rest with a quick write.",
        scan.probed_by_reading.len()
    );
    for note in &scan.notes {
        let _ = writeln!(text, "{note}");
    }
    text
}

fn level(high: bool) -> &'static str {
    if high { "high" } else { "low" }
}

fn lines_text(lines: &[GpioLine]) -> String {
    let mut text = String::from("Line  Direction  Used by  Name\n");
    for line in lines {
        let direction = match line.direction {
            GpioDirection::Input => "input",
            GpioDirection::Output => "output",
        };
        let used_by = if line.used_by.is_empty() {
            "-"
        } else {
            &line.used_by
        };
        let row = format!("{:<6}{direction:<11}{used_by:<9}{}", line.line, line.name);
        let _ = writeln!(text, "{}", row.trim_end());
    }
    text
}

fn ir_device_text(device: IrDevice) -> String {
    let text = match (device.receives, device.sends) {
        (true, true) => "It receives and sends.",
        (true, false) => "It only receives, so it cannot send codes.",
        (false, true) => "It only sends, so it cannot record codes.",
        (false, false) => "Its driver gives no times, so it cannot record or send codes.",
    };
    format!("{text}\n")
}

fn ir_code_text(code: &IrCode, file: &str) -> String {
    let total: u32 = code.times_us.iter().sum();
    let mut text = format!(
        "{} pulses in {:.1} ms, saved in {file}\n",
        code.times_us.len().div_ceil(2),
        f64::from(total) / 1000.0
    );
    if !code.complete {
        let _ = writeln!(text, "INCOMPLETE, so it cannot be sent: {}.", code.reason);
    }
    text
}

fn adc_text(reading: &AdcReading) -> String {
    let mut text = if reading.scale_known {
        format!(
            "{:.3} V (raw {} of {}, reference {})\n",
            reading.millivolts / 1000.0,
            reading.raw,
            reading.max_raw,
            reading.reference
        )
    } else {
        format!(
            "Raw {} of {}, reference {}\n",
            reading.raw, reading.max_raw, reading.reference
        )
    };
    for note in &reading.notes {
        let _ = writeln!(text, "{note}");
    }
    text
}

/// What to know about the values, with the difference of a clock.
fn notices(chip: &ChipValues) -> Vec<String> {
    let (profile, values) = (chip.profile, &chip.values);
    let mut notices = chip_notices(profile, &chip.settings, values, Language::English);
    let dates = values.quantities.iter().filter(|own| own.name == DATE);
    notices.extend(dates.filter_map(|own| {
        let difference = clock_difference(&own.value()?, Language::English)?;
        Some(format!("{difference}."))
    }));
    notices
}

fn chip_json(chip: &ChipValues) -> serde_json::Value {
    let quantities = chip.values.quantities.iter().map(|quantity| {
        let value = match &quantity.reading {
            profiles::Reading::Number(number) => json!(number),
            profiles::Reading::Text(text) => json!(text),
            profiles::Reading::Missing => serde_json::Value::Null,
        };
        json!({
            "name": quantity.name,
            "unit": quantity.unit,
            "value": value,
            "source": quantity.source,
            "note": quantity_note(chip.profile, quantity, Language::English),
        })
    });
    let registers = chip.blocks.iter().map(|block| {
        json!({ "name": block.name, "register": block.register, "data": hex(&block.bytes) })
    });
    let settings = chip.settings.iter();
    let settings = settings.map(|(own, value)| (own.name.into(), value.into()));
    json!({
        "chip": chip.profile.name,
        "address": chip.address,
        "confirmed": chip.profile.unconfirmed().is_none(),
        "settings": settings.collect::<serde_json::Map<_, _>>(),
        "quantities": quantities.collect::<Vec<_>>(),
        "notices": notices(chip),
        "registers": registers.collect::<Vec<_>>(),
    })
}

fn chip_text(chip: &ChipValues) -> String {
    let mut text = format!("{} at 0x{:02x}\n", chip.profile.title, chip.address);
    let name = |name: &str| name.chars().count();
    let quantities = &chip.values.quantities;
    let width = quantities.iter().map(|own| name(own.name)).max();
    let width = width.unwrap_or_default().max(12) + 1;
    for quantity in quantities {
        let value = quantity.value().unwrap_or_else(|| "-".into());
        let _ = write!(
            text,
            "  {:<width$}{value:>8} {:<5}from {}",
            quantity.name, quantity.unit, quantity.source
        );
        let note = quantity_note(chip.profile, quantity, Language::English);
        if !note.is_empty() {
            let _ = write!(text, " ({note})");
        }
        text.push('\n');
    }
    for notice in notices(chip) {
        let _ = writeln!(text, "{notice}");
    }
    text.push_str("Bytes\n");
    for block in &chip.blocks {
        for (row, bytes) in block.bytes.chunks(16).enumerate() {
            let place = match block.register {
                Some(register) => format!("0x{:02x}", usize::from(register) + 16 * row),
                None => "    ".into(),
            };
            let _ = write!(text, "  {place}  {}", bytes_text(bytes));
        }
    }
    text
}

pub fn hex(data: &[u8]) -> String {
    data.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn bytes_text(data: &[u8]) -> String {
    let mut text = String::new();
    for line in data.chunks(16) {
        let bytes: Vec<_> = line.iter().map(|byte| format!("{byte:02x}")).collect();
        let _ = writeln!(text, "{}", bytes.join(" "));
    }
    text
}

/// With `null` for what is not known.
fn identity_json(identity: &FlashIdentity) -> serde_json::Value {
    let known = |text: &str| (!text.is_empty()).then(|| text.to_owned());
    json!({
        "jedec_id": hex(&identity.jedec_id),
        "manufacturer": known(&identity.manufacturer),
        "name": known(&identity.name),
        "capacity": (identity.capacity > 0).then_some(identity.capacity),
        "capacity_source": identity.capacity_source,
        "sfdp": identity.sfdp,
        "busy": identity.busy,
    })
}

fn dump_json(dump: &FlashDump) -> serde_json::Value {
    json!({
        "session": dump.session,
        "file": dump.file,
        "identity": identity_json(&dump.identity),
        "capacity": dump.capacity,
        "capacity_source": dump.capacity_source,
        "complete": dump.is_complete(),
        "valid_bytes": dump.valid_bytes,
        "sha256": dump.sha256,
        "comparison": dump.comparison,
        "first_difference": (dump.different_bytes > 0).then_some(dump.first_difference),
        "different_bytes": dump.different_bytes,
        "problem": (!dump.problem.is_empty()).then_some(&dump.problem),
        "action": (!dump.action.is_empty()).then_some(&dump.action),
    })
}

fn capture_json(capture: &LogicCapture) -> serde_json::Value {
    let known = |text: &str| (!text.is_empty()).then(|| text.to_owned());
    json!({
        "session": capture.session,
        "file": known(&capture.file),
        "rate_hz": capture.rate_hz,
        "channels": capture.channels,
        "complete": capture.is_complete(),
        "requested": capture.requested,
        "samples": capture.samples,
        "sha256": known(&capture.sha256),
        "problem": known(&capture.problem),
        "action": known(&capture.action),
    })
}

fn spi_text(answer: &SpiAnswer) -> String {
    let mut text = bytes_text(answer.asked());
    let total = answer.result.data.len();
    let unit = if total == 1 { "byte" } else { "bytes" };
    let _ = write!(text, "{total} {unit} transferred");
    if answer.result.requested_hz != 0 {
        let megahertz = |hz: u32| f64::from(hz) / 1e6;
        let _ = write!(
            text,
            ". Clock: {} MHz requested, {} MHz accepted, real one unmeasured",
            megahertz(answer.result.requested_hz),
            megahertz(answer.result.accepted_hz)
        );
    }
    text.push_str(". SPI does not tell whether a chip answered.\n");
    if let Some(byte) = answer.silence() {
        let _ = writeln!(
            text,
            "Only 0x{byte:02x} arrived, which is also what a line without a chip gives."
        );
    }
    text
}

fn session_text(session: &SessionInfo) -> String {
    let state = match session.state {
        SessionState::Open => "open",
        SessionState::Closed => "closed",
        SessionState::Interrupted => "interrupted",
        SessionState::Unreadable => "unreadable",
    };
    let mut text = format!("{:<20}{state:<13}", session.id);
    let _ = write!(text, "{:>6} operations", session.operations);
    if session.losses > 0 {
        let _ = write!(text, ", {} losses", session.losses);
    }
    if !session.name.is_empty() {
        let _ = write!(text, "  {}", session.name);
    }
    text.push('\n');
    text
}

/// Who has a bus, with the voltage that they declared.
fn state_text(status: &BusStatus) -> String {
    let mut text = match status.state {
        BusState::Free => "free".to_owned(),
        BusState::InUse => format!("in use by {}", status.client),
        BusState::Degraded => "stuck".to_owned(),
    };
    match status.voltage_mv {
        0 => {}
        RS232_MV => text += ", RS-232",
        RS485_MV => text += ", RS-485",
        millivolts => {
            // Writing to a `String` cannot fail.
            let _ = write!(text, ", {} V", f64::from(millivolts) / 1000.0);
        }
    }
    text
}

fn bridge_text(bridge: &Bridge) -> String {
    let mut text = format!(
        "{}\n  {}, USB {} on port {}",
        bridge.id, bridge.model, bridge.usb_id, bridge.port
    );
    if !bridge.serial.is_empty() {
        let _ = write!(text, ", serial {}", bridge.serial);
    }
    text.push_str("\n  Buses\n");
    for bus in &bridge.buses {
        let _ = writeln!(text, "    {:<34}{}", bus.id, bus.node);
    }
    text.push_str("  Limits\n");
    for limit in &bridge.limits {
        let source = match limit.source {
            LimitSource::Driver => " (driver)",
            LimitSource::Datasheet => " (datasheet)",
            LimitSource::Measured => " (measured)",
            LimitSource::Unmeasured => "",
        };
        let _ = writeln!(text, "    {:<34}{}{source}", limit.name, limit.value);
    }
    text
}

/// Prints one change on its own line. Returns whether somebody is still reading.
pub fn print_change(change: BridgeChange, as_json: bool) -> bool {
    print_now(&Report::Change(change), as_json)
}

fn power_text(warning: &PowerWarning) -> String {
    let bridges = if warning.bridges.is_empty() {
        "no known bridge is in that hub".to_owned()
    } else {
        format!("may be affected: {}", warning.bridges.join(", "))
    };
    format!(
        "WARNING: too much current in the USB port {} at {}, {} times; {bridges}. Disconnect the \
         circuit and use a powered hub.\n",
        warning.port, warning.time, warning.events
    )
}

/// Prints a result before the command ends. Returns whether somebody is reading.
pub fn print_now(report: &Report, as_json: bool) -> bool {
    let text = if as_json {
        report.json().unwrap_or_default()
    } else {
        report.text()
    };
    io::stdout().lock().write_all(text.as_bytes()).is_ok()
}

fn success(result: &impl Serialize) -> serde_json::Result<String> {
    to_line(&Success {
        schema: SCHEMA,
        result,
    })
}

fn to_line(value: &impl Serialize) -> serde_json::Result<String> {
    serde_json::to_string(value).map(|text| text + "\n")
}

fn failure(error: &ErrorBody<'_>) -> serde_json::Result<String> {
    to_line(&Failure {
        schema: SCHEMA,
        error: ErrorBody { ..*error },
    })
}

/// Writes the result and returns how to exit. Only results go to standard output.
pub fn finish(result: Result<Report, ApiError>, as_json: bool) -> Exit {
    let (text, exit) = match &result {
        Ok(Report::Ended(exit)) => return *exit,
        Ok(report) if as_json => (report.json(), Exit::Success),
        Ok(report) => (Ok(report.text()), Exit::Success),
        Err(error) => {
            let exit = error.code.into();
            if !as_json {
                eprintln!("error: {error}");
                return exit;
            }
            let body = ErrorBody {
                code: error.code.as_str(),
                bus: error.bus.as_deref(),
                message: &error.message,
                action: &error.action,
                errno: error.errno,
            };
            (failure(&body), exit)
        }
    };
    print(text, exit)
}

/// Points to the error of a line in the interactive mode.
pub fn syntax(line: &str, error: &SyntaxError, as_json: bool) -> Exit {
    if !as_json {
        let line = line.replace('\t', " ");
        eprintln!(
            "  {line}\n  {}^ {}",
            " ".repeat(error.position),
            error.message
        );
        return Exit::Usage;
    }
    let body = ErrorBody {
        code: "usage",
        bus: None,
        message: &error.to_string(),
        action: "Nothing was sent. Enter `help` to see the commands.",
        errno: None,
    };
    print(failure(&body), Exit::Usage)
}

/// Reports a command line that could not be understood, or a request for help.
pub fn usage(error: &clap::Error, as_json: bool) -> Exit {
    if !error.use_stderr() {
        return print(Ok(error.to_string()), Exit::Success);
    }
    if !as_json {
        let _ = error.print();
        return Exit::Usage;
    }
    let message = error.to_string();
    let body = ErrorBody {
        code: "usage",
        bus: None,
        message: message.lines().next().unwrap_or_default(),
        action: "Run it with `--help` to see the valid commands.",
        errno: None,
    };
    print(failure(&body), Exit::Usage)
}

fn print(text: serde_json::Result<String>, exit: Exit) -> Exit {
    let written = text
        .map_err(io::Error::from)
        .and_then(|text| io::stdout().lock().write_all(text.as_bytes()));
    match written {
        // The reader may leave early, as `head` does.
        Err(error) if error.kind() != io::ErrorKind::BrokenPipe => {
            eprintln!("error: could not write the result: {error}");
            Exit::Internal
        }
        _ => exit,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_error_has_its_exit_code() {
        let codes = ErrorCode::ALL.map(|code| (code.as_str(), Exit::from(code) as i32));
        assert_eq!(
            codes,
            [
                ("daemon_unavailable", 3),
                ("incompatible_version", 3),
                ("permission_denied", 4),
                ("unknown_bus", 2),
                ("not_acquired", 2),
                ("busy", 5),
                ("degraded", 5),
                ("unsupported", 2),
                ("no_response", 5),
                ("timeout", 5),
                ("disconnected", 5),
                ("not_recorded", 1),
                ("session_open", 2),
                ("voltage_required", 2),
                ("confirmation_required", 2),
                ("bus_failure", 5),
                ("internal", 1),
            ]
        );
    }

    #[test]
    fn failures_have_a_stable_json_form() {
        let body = ErrorBody {
            code: "bus_failure",
            bus: Some("i2c0"),
            message: "No answer",
            action: "Check the wiring.",
            errno: Some(121),
        };
        assert_eq!(
            failure(&body).expect("it serializes"),
            concat!(
                r#"{"schema":1,"error":{"code":"bus_failure","bus":"i2c0","#,
                r#""message":"No answer","action":"Check the wiring.","errno":121}}"#,
                "\n"
            )
        );
    }

    #[test]
    fn the_document_lists_the_same_exit_codes() {
        let document = include_str!("../../../docs/cli.md");
        let listed: Vec<&str> = document
            .lines()
            .filter(|line| {
                line.strip_prefix("| ")
                    .is_some_and(|rest| rest.starts_with(|first: char| first.is_ascii_digit()))
            })
            .collect();
        let expected = EXIT_CODES.map(|(code, meaning)| format!("| {} | {meaning} |", code as i32));
        assert_eq!(listed, expected);
    }
}
