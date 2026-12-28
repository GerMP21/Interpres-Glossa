// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Captures of a logic analyzer. The kernel has no driver for it, so `sigrok-cli` opens
//! its USB device, or the serial port of a board, in another process, and its failures do
//! not reach the daemon.
//!
//! The samples come through a pipe, which lets the daemon count them. `sigrok-cli`
//! says that everything went well even when it writes no file.

use std::{
    borrow::Cow,
    collections::HashSet,
    fs::{self, File},
    io::{self, Read, Seek as _},
    path::PathBuf,
    process::Command,
    sync::mpsc::{Receiver, SyncSender, sync_channel},
    thread,
    time::{Duration, Instant},
};

use interpres_client::{
    ApiError, ErrorCode, LogicCaptureRequest, LogicDevice, LogicLevel, LogicProgress,
};
use interpres_common::capture::{
    Capture, Description, MANY_RATES, Writer, parse_rate, rate_text, rates_text,
};
use sha2::{Digest, Sha256};

use crate::{
    bridges::{Analyzer, BoardAnalyzer, Protocol},
    devices::Node,
    jobs::Running,
    program::{self, MAX_TEXT, Process, collect, read_soon},
    sessions::format::hex,
};

/// Where the packages of the distributions install it.
const PROGRAM: &str = "/usr/bin/sigrok-cli";
/// Its output has no promise of staying the same, so others are not used.
const TESTED: &str = "sigrok-cli 0.7.";
/// Most samples of a capture, in bytes. The file cannot be larger than 4 GiB.
const MAX_BYTES: u64 = 2 << 30;
/// Loading the firmware takes some seconds.
const START: Duration = Duration::from_secs(20);
/// What a board needs apart from the time of the capture, as its documentation says.
const BOARD_START: Duration = Duration::from_secs(5);
/// Bytes of each sample that the driver of a board sends, whatever its channels are.
const BOARD_UNIT: usize = 4;
/// The driver only asks for groups of this many samples. With another number, it leaves out
/// the first ones.
const BOARD_STEP: u64 = 4;
const USUAL_WAIT: u32 = 30;
const LONGEST_WAIT: u32 = 3600;
const PIECE: usize = 64 * 1024;
/// Pieces that wait for the disk: 16 MiB.
const QUEUE: usize = 256;
/// An analyzer, as `sigrok-cli` finds it. No text of a user is ever here.
#[derive(Clone, Debug)]
pub struct Source {
    pub program: PathBuf,
    pub driver: String,
    /// Missing if it is a USB device of its own.
    pub board: Option<Board>,
}

/// The analyzer of a board.
#[derive(Clone, Debug)]
pub struct Board {
    /// Its name for people.
    pub model: &'static str,
    pub facts: &'static BoardAnalyzer,
    /// Directory that exists while it is connected.
    pub present: PathBuf,
}

impl Source {
    /// The analyzer of a node.
    ///
    /// # Errors
    ///
    /// Fails if it is not there.
    pub fn of(node: &Node) -> io::Result<Self> {
        match node.bridge().analyzer {
            Some(Analyzer::Board(facts)) => Ok(Self {
                program: PROGRAM.into(),
                driver: format!("ols:conn={}", node.path()?.display()),
                board: Some(Board {
                    model: node.bridge().name,
                    facts,
                    present: node.sysfs().into(),
                }),
            }),
            _ => Self::usb(node),
        }
    }

    /// The analyzer that is now at a USB port. Its number and its identifier change
    /// when it receives its firmware.
    fn usb(node: &Node) -> io::Result<Self> {
        let read = |name: &str| fs::read_to_string(node.usb().join(name));
        let number = |name: &str| {
            let text = read(name)?;
            text.trim().parse::<u16>().map_err(io::Error::other)
        };
        // The port may have another device since the last look.
        Node::check(Protocol::Logic, node.usb())
            .map_err(|refusal| io::Error::new(io::ErrorKind::NotFound, refusal.to_string()))?;
        let (bus, device) = (number("busnum")?, number("devnum")?);
        Ok(Self {
            program: PROGRAM.into(),
            driver: format!("fx2lafw:conn={bus}.{device}"),
            board: None,
        })
    }

    fn command(&self) -> Command {
        program::command(&self.program)
    }
}

fn failed(message: impl Into<String>, action: &str) -> ApiError {
    ApiError::new(ErrorCode::Internal, message, action)
}

fn not_started(source: &Source, error: &io::Error) -> ApiError {
    if error.kind() == io::ErrorKind::NotFound {
        let action = match source.board {
            Some(_) => "Install `sigrok-cli`.",
            None => "Install `sigrok-cli` and the firmware `sigrok-firmware-fx2lafw`.",
        };
        let message = format!("{} is not installed", source.program.display());
        return ApiError::new(ErrorCode::Unsupported, message, action);
    }
    let mut result = failed(
        format!("`sigrok-cli` did not start: {error}"),
        "Check its installation.",
    );
    result.errno = error.raw_os_error();
    result
}

/// Runs it to the end and returns what it printed.
fn ask(source: &Source, arguments: &[&str]) -> Result<String, ApiError> {
    let mut command = source.command();
    command.args(arguments);
    let failure = |error: &io::Error| not_started(source, error);
    let (mut process, mut output, errors) =
        Process::start(command).map_err(|error| failure(&error))?;
    let errors = thread::spawn(move || collect(errors));
    let limit = Instant::now() + START;
    let (mut text, mut buffer) = (Vec::new(), [0; 4096]);
    loop {
        match read_soon(&mut output, &mut buffer).map_err(|error| failure(&error))? {
            Some([]) => break,
            Some(bytes) if text.len() as u64 <= MAX_TEXT => text.extend_from_slice(bytes),
            _ => {}
        }
        if Instant::now() > limit {
            return Err(ApiError::new(
                ErrorCode::Timeout,
                "`sigrok-cli` did not answer in time",
                "Disconnect the analyzer, connect it again and try once more.",
            ));
        }
    }
    let good = process.finish().map_err(|error| failure(&error))?;
    drop(process);
    if !good {
        let errors = errors.join().unwrap_or_default();
        return Err(refused(source, &errors));
    }
    Ok(String::from_utf8_lossy(&text).into_owned())
}

/// Explains what `sigrok-cli` printed when it failed.
fn refused(source: &Source, errors: &str) -> ApiError {
    let said = said(errors);
    if errors.contains("No devices found") {
        let action = match source.board {
            Some(_) => {
                "Close any other program that uses its port. If it repeats, connect the board again."
            }
            None => {
                "Connect it again. If it repeats, check that its firmware is installed, in the \
                 package `sigrok-firmware-fx2lafw`."
            }
        };
        let message = format!("sigrok did not find the analyzer{said}");
        return ApiError::new(ErrorCode::NoResponse, message, action);
    }
    failed(
        format!("`sigrok-cli` failed{said}"),
        "Connect the analyzer again and try once more.",
    )
}

fn said(errors: &str) -> String {
    match errors.lines().rfind(|line| !line.trim().is_empty()) {
        Some(line) => format!(": {}", line.trim()),
        None => String::new(),
    }
}

/// Asks an analyzer which channels and rates it has, which loads its firmware if it
/// does not have it. Blocks for some seconds at most.
///
/// # Errors
///
/// Fails if the program is missing or not a tested one, or the analyzer does not answer.
pub fn describe(source: &Source) -> Result<LogicDevice, ApiError> {
    let version = ask(source, &["--version"])?;
    let version = version.lines().next().unwrap_or_default().trim();
    if !version.starts_with(TESTED) {
        return Err(ApiError::new(
            ErrorCode::Unsupported,
            format!("This version was not tested: {version}"),
            format!("Install a version {}x.", TESTED.replace("sigrok-cli ", "")),
        ));
    }
    if let Some(board) = &source.board {
        return Ok(describe_board(board, version));
    }
    let text = ask(source, &["--driver", &source.driver, "--show"])?;
    let mut device = parse_device(&text).ok_or_else(|| {
        failed(
            "What `sigrok-cli` says about the analyzer was not understood",
            "Report it with the output of `sigrok-cli --driver fx2lafw --show`.",
        )
    })?;
    device.program = version.into();
    Ok(device)
}

/// Its driver announces rates that the board does not have, so this comes from the table.
fn describe_board(board: &Board, program: &str) -> LogicDevice {
    let rates_hz = board.facts.rates();
    LogicDevice {
        model: board.model.into(),
        channels: (0..board.facts.channels).map(|n| n.to_string()).collect(),
        lowest_hz: rates_hz.first().copied().unwrap_or_default(),
        highest_hz: rates_hz.last().copied().unwrap_or_default(),
        rates_hz,
        step_hz: 0,
        program: program.into(),
        memory: board.facts.memory,
        triggers: true,
    }
}

fn parse_device(text: &str) -> Option<LogicDevice> {
    let mut device = LogicDevice::default();
    let mut lines = text.lines().map(str::trim);
    let (model, channels) = lines.by_ref().find_map(|line| {
        let (before, channels) = line.split_once(" channels: ")?;
        let (model, _count) = before.rsplit_once(" with ")?;
        let model = model.split_once(" - ").map_or(model, |(_, model)| model);
        Some((model, channels))
    })?;
    device.model = model.into();
    device.channels = channels.split_whitespace().map(Into::into).collect();
    // The names become arguments.
    let plain = |name: &String| name.chars().all(|c| c.is_ascii_alphanumeric());
    if !device.channels.iter().all(plain) || !(1..=64).contains(&device.channels.len()) {
        return None;
    }
    let rates = lines
        .by_ref()
        .find(|line| line.starts_with("samplerate "))?;
    if let Some(range) = rates.split_once('(').map(|(_, range)| range) {
        let (low, rest) = range.split_once(" - ")?;
        let (high, step) = rest.split_once(" in steps of ")?;
        device.lowest_hz = parse_rate(low)?;
        device.highest_hz = parse_rate(high)?;
        device.step_hz = parse_rate(step.trim_end_matches(')'))?;
    } else {
        let rate = |line: &str| parse_rate(line.trim_end_matches("(current)"));
        device.rates_hz = lines.map_while(rate).collect();
        device.lowest_hz = device.rates_hz.iter().copied().min()?;
        device.highest_hz = device.rates_hz.iter().copied().max()?;
    }
    Some(device)
}

/// A capture that the analyzer can do.
#[derive(Clone, Debug)]
pub struct Plan {
    pub description: Description,
    pub samples: u64,
    pub trigger: Option<Trigger>,
}

/// What a capture waits for.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Trigger {
    pub levels: Vec<LogicLevel>,
    pub before_percent: u8,
    pub wait_seconds: u32,
}

impl Trigger {
    /// Checks what a request asks for, among the channels that it captures.
    fn new(request: &LogicCaptureRequest, channels: &[(usize, String)]) -> Result<Self, String> {
        for (place, LogicLevel { channel, .. }) in request.trigger.iter().enumerate() {
            if !channels.iter().any(|(_, name)| name == channel) {
                return Err(format!(
                    "The trigger uses channel {channel}, which is not captured"
                ));
            }
            let mut before = request.trigger[..place].iter();
            if before.any(|other| other.channel == *channel) {
                return Err(format!("The trigger has channel {channel} more than once"));
            }
        }
        if request.before_percent > 99 {
            return Err("At most 99% can be from before the trigger".into());
        }
        if request.wait_seconds > LONGEST_WAIT {
            return Err(format!(
                "A capture waits for its trigger {LONGEST_WAIT} s at most"
            ));
        }
        Ok(Self {
            levels: request.trigger.clone(),
            before_percent: request.before_percent,
            wait_seconds: match request.wait_seconds {
                0 => USUAL_WAIT,
                seconds => seconds,
            },
        })
    }

    /// As `sigrok-cli` receives it.
    fn argument(&self) -> String {
        let level = |own: &LogicLevel| format!("{}={}", own.channel, u8::from(own.high));
        let levels: Vec<_> = self.levels.iter().map(level).collect();
        levels.join(",")
    }
}

impl Plan {
    /// Space that it needs at most.
    #[must_use]
    pub fn bytes(&self) -> u64 {
        self.samples * self.description.unit as u64
    }

    fn duration(&self) -> Duration {
        Duration::from_secs_f64(self.samples as f64 / self.description.rate_hz as f64)
    }
}

/// Checks a request against what the analyzer said.
///
/// # Errors
///
/// Explains what it does not have.
pub fn plan(request: &LogicCaptureRequest, device: &LogicDevice) -> Result<Plan, String> {
    let rate = request.rate_hz;
    let offered = if device.rates_hz.is_empty() {
        (device.lowest_hz..=device.highest_hz).contains(&rate)
            && (rate - device.lowest_hz).is_multiple_of(device.step_hz.max(1))
    } else {
        device.rates_hz.contains(&rate)
    };
    if !offered || rate == 0 {
        let has = match closest(rate, &device.rates_hz) {
            Some(closest) if device.rates_hz.len() > MANY_RATES => {
                format!("The closest that it has: {closest}")
            }
            _ => format!("The analyzer has {}", rates_text(device)),
        };
        return Err(format!(
            "{rate} samples per second are not available. {has}"
        ));
    }
    let mut channels = Vec::new();
    for (bit, name) in device.channels.iter().enumerate() {
        if request.channels.is_empty() || request.channels.contains(name) {
            channels.push((bit, name.clone()));
        }
    }
    if let Some(unknown) = request
        .channels
        .iter()
        .find(|name| !device.channels.contains(name))
    {
        return Err(format!(
            "There is no channel {unknown}. The analyzer has {}",
            device.channels.join(", ")
        ));
    }
    let unit = device.channels.len().div_ceil(8);
    let most = MAX_BYTES / unit as u64;
    if !(1..=most).contains(&request.samples) {
        return Err(format!("A capture has from 1 to {most} samples"));
    }
    let fit = device.most_samples(&request.channels);
    if let Some(fit) = fit.filter(|fit| request.samples > *fit) {
        return Err(format!(
            "{} samples do not fit in the analyzer: with these channels, at most {fit}",
            request.samples
        ));
    }
    let trigger = if request.trigger.is_empty() {
        None
    } else if device.triggers {
        Some(Trigger::new(request, &channels)?)
    } else {
        return Err("This analyzer cannot wait for a trigger".into());
    };
    Ok(Plan {
        description: Description {
            rate_hz: rate,
            unit,
            channels,
        },
        samples: request.samples,
        trigger,
    })
}

/// The rates of a list at each side of another one.
fn closest(rate: u64, rates: &[u64]) -> Option<String> {
    let below = rates.iter().copied().filter(|own| *own < rate).max();
    let above = rates.iter().copied().filter(|own| *own > rate).min();
    let found: Vec<_> = below.into_iter().chain(above).map(rate_text).collect();
    (!found.is_empty()).then(|| found.join(" and "))
}

/// Checks what only the analyzer of a board limits.
///
/// # Errors
///
/// Explains the limit.
pub fn check_board(plan: &Plan, board: &Board) -> Result<(), String> {
    if plan.trigger.is_none() {
        return Ok(());
    }
    let channels = plan.description.channels.iter();
    let groups: HashSet<_> = channels.map(|(bit, _)| bit / 8).collect();
    let most = board.facts.trigger_hz / groups.len().max(1) as u64;
    if plan.description.rate_hz > most {
        return Err(format!(
            "With a trigger and these channels, the analyzer takes at most {} samples per second",
            rate_text(most).trim_end_matches("Hz")
        ));
    }
    Ok(())
}

/// What a capture obtained.
#[derive(Debug)]
pub struct Captured {
    pub samples: u64,
    /// Hash of the file.
    pub sha256: String,
    pub stopped: bool,
    /// Why it has fewer samples than requested, unless the user stopped it.
    pub problem: Option<ApiError>,
}

/// Captures to an empty file. Blocks until it ends. Every sample in the file is one
/// that the analyzer gave.
///
/// # Errors
///
/// Fails if the file cannot be written.
pub fn capture(
    source: &Source,
    plan: &Plan,
    file: File,
    running: &Running<LogicProgress>,
) -> io::Result<Captured> {
    *running.progress() = LogicProgress {
        requested: plan.samples,
        captured: 0,
    };
    let writer = Writer::new(file.try_clone()?, &plan.description)?;
    let (sender, pieces) = sync_channel(QUEUE);
    // Another thread, so that the disk does not delay the analyzer.
    let writer = thread::spawn(move || write(writer, &pieces));
    let read = read_samples(source, plan, running, &sender);
    drop(sender);
    let written = writer.join();
    let samples = written.map_err(|_| io::Error::other("a thread ended"))??;
    let mut file = file;
    file.rewind()?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0; PIECE];
    loop {
        match file.read(&mut buffer)? {
            0 => break,
            length => hash.update(&buffer[..length]),
        }
    }
    // What it says is not enough: the file itself has to be right.
    let stored = Capture::open(file)?.samples();
    if stored != samples {
        let message = format!("the file has {stored} samples instead of {samples}");
        return Err(io::Error::new(io::ErrorKind::InvalidData, message));
    }
    let (stopped, problem) = match read {
        Ok(stopped) => (stopped, None),
        Err(problem) => (false, Some(problem)),
    };
    Ok(Captured {
        samples,
        sha256: hex(&hash.finalize()),
        stopped: stopped && samples < plan.samples,
        problem: problem.filter(|_| samples < plan.samples),
    })
}

fn write(mut writer: Writer, pieces: &Receiver<Vec<u8>>) -> io::Result<u64> {
    for piece in pieces {
        writer.add(&piece)?;
    }
    writer.finish()
}

/// The analyzer of a board says nothing when it fails, so its silence has two meanings.
fn nothing(plan: &Plan) -> ApiError {
    let (message, action) = match &plan.trigger {
        Some(trigger) => (
            format!(
                "Nothing arrived in {} s: the levels did not happen, or the capture failed, and \
                 there is no way to know which one",
                trigger.wait_seconds
            ),
            "Capture without a trigger to see whether the analyzer works, or wait longer.",
        ),
        None => (
            "Nothing arrived: the analyzer lost samples, or does not answer".into(),
            "Try a lower rate. If it repeats, connect the board again.",
        ),
    };
    ApiError::new(ErrorCode::NoResponse, message, action)
}

/// Leaves out the bytes of each sample that no channel of the analyzer uses.
struct Shrink {
    unit: usize,
    /// Bytes that arrived before.
    place: usize,
}

impl Shrink {
    fn new(unit: usize) -> Self {
        Self { unit, place: 0 }
    }

    fn add(&mut self, bytes: &[u8]) -> Cow<'static, [u8]> {
        let start = self.place;
        self.place = (start + bytes.len()) % BOARD_UNIT;
        let numbered = (start..).zip(bytes);
        let own = numbered.filter(|(place, _)| place % BOARD_UNIT < self.unit);
        own.map(|(_, byte)| *byte).collect::<Vec<_>>().into()
    }
}

/// Returns whether the user stopped it.
fn read_samples(
    source: &Source,
    plan: &Plan,
    running: &Running<LogicProgress>,
    pieces: &SyncSender<Vec<u8>>,
) -> Result<bool, ApiError> {
    let names: Vec<_> = plan.description.channels.iter().map(|(_, n)| n).collect();
    let names: Vec<_> = names.into_iter().map(String::as_str).collect();
    let mut command = source.command();
    command.args(["--driver", &source.driver, "--channels", &names.join(",")]);
    let rate = plan.description.rate_hz;
    let mut config = format!("samplerate={rate}");
    let mut asked = plan.samples;
    if let Some(trigger) = &plan.trigger {
        command.args(["--triggers", &trigger.argument()]);
        config.push_str(&format!(":captureratio={}", trigger.before_percent));
        // It can give one less.
        asked += BOARD_STEP;
    }
    if let Some(board) = &source.board {
        let groups = plan.description.channels.iter().map(|(bit, _)| bit / 8);
        let groups = groups.collect::<HashSet<_>>().len().max(1) as u64;
        let most = board.facts.memory / groups;
        asked = asked.next_multiple_of(BOARD_STEP).min(most);
    }
    command.args(["--config", &config]);
    command.args(["--samples", &asked.to_string()]);
    command.args(["--output-format", "binary", "--output-file", "/dev/stdout"]);
    let (mut process, mut output, errors) =
        Process::start(command).map_err(|error| not_started(source, &error))?;
    let errors = thread::spawn(move || collect(errors));

    let limit = Instant::now()
        + match (&source.board, &plan.trigger) {
            (None, _) => START + plan.duration() * 2,
            (Some(_), trigger) => {
                let wait = trigger.as_ref().map_or(0, |own| own.wait_seconds);
                BOARD_START + plan.duration() + Duration::from_secs(wait.into())
            }
        };
    let unit = plan.description.unit;
    let mut shrink = source.board.as_ref().map(|_| Shrink::new(unit));
    let mut missing = plan.bytes();
    let mut buffer = vec![0; PIECE];
    let end = loop {
        if missing == 0 {
            // It still has to leave the analyzer ready for the next one.
            let _ = process.finish();
            return Ok(false);
        }
        if running.is_stopped() {
            return Ok(true);
        }
        match read_soon(&mut output, &mut buffer) {
            Ok(None) => {}
            Ok(Some([])) => break None,
            Ok(Some(bytes)) => {
                let bytes = match &mut shrink {
                    Some(shrink) => shrink.add(bytes),
                    None => Cow::Borrowed(bytes),
                };
                let length = missing.min(bytes.len() as u64) as usize;
                missing -= length as u64;
                let captured = (plan.bytes() - missing) / plan.description.unit as u64;
                running.progress().captured = captured;
                if pieces.send(bytes[..length].to_vec()).is_err() {
                    // The one that writes has the reason.
                    return Ok(false);
                }
            }
            Err(error) => break Some(format!("Its samples could not be read: {error}")),
        }
        if let Some(board) = &source.board
            && !board.present.exists()
        {
            drop(process);
            return Err(ApiError::new(
                ErrorCode::Disconnected,
                "The board was disconnected",
                "Connect it and capture again.",
            ));
        }
        if Instant::now() > limit {
            if source.board.is_some() && missing == plan.bytes() {
                drop(process);
                return Err(nothing(plan));
            }
            break Some("The analyzer stopped giving samples".into());
        }
    };
    let good = end.is_none() && process.finish().unwrap_or(false);
    drop(process);
    let errors = errors.join().unwrap_or_default();
    if let Some(end) = end {
        let action = "Connect the analyzer again and try once more.";
        return Err(ApiError::new(ErrorCode::Timeout, end, action));
    }
    if !good {
        return Err(refused(source, &errors));
    }
    if source.board.is_some() && missing == plan.bytes() {
        return Err(nothing(plan));
    }
    Err(ApiError::new(
        ErrorCode::Internal,
        format!("The analyzer ended before all the samples{}", said(&errors)),
        "Use a lower rate, or connect the analyzer to a USB port that nothing else uses.",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEMO: &str = "Driver functions:\n    Demo device\n    Logic analyzer\n\
        demo - Demo device with 8 channels: D0 D1 D2 D3 D4 D5 D6 D7\nChannel groups:\n    \
        Logic: channels D0 D1 D2 D3 D4 D5 D6 D7\nSupported configuration options:\n    \
        limit_samples: 0 (current)\n    samplerate (1 Hz - 1 GHz in steps of 1 Hz)\n    \
        averaging: on, off (current)\n";
    const LIST: &str = "fx2lafw:conn=1.7 - sigrok FX2 LA (8ch) with 8 channels: D0 D1 D2 D3 D4 \
        D5 D6 D7\nSupported configuration options:\n    samplerate - supported samplerates:\n      \
        20 kHz\n      25 kHz\n      1 MHz (current)\n      24 MHz\n    Supported triggers: 0 1\n";

    fn request(rate_hz: u64, samples: u64, channels: &[&str]) -> LogicCaptureRequest {
        LogicCaptureRequest {
            rate_hz,
            samples,
            channels: channels.iter().map(|name| (*name).into()).collect(),
            ..LogicCaptureRequest::default()
        }
    }

    /// The analyzer of the Pico, which is the only one in the table.
    fn board() -> Board {
        let mut bridges = crate::bridges::BRIDGES.iter();
        let found = bridges.find_map(|bridge| match bridge.analyzer {
            Some(Analyzer::Board(facts)) => Some((bridge.name, facts)),
            _ => None,
        });
        let (model, facts) = found.expect("there is one");
        Board {
            model,
            facts,
            present: "/".into(),
        }
    }

    fn check(request: &LogicCaptureRequest) -> Result<Plan, String> {
        let board = board();
        let plan = plan(request, &describe_board(&board, "x"))?;
        check_board(&plan, &board).map(|()| plan)
    }

    fn low(channel: &str) -> LogicLevel {
        LogicLevel {
            channel: channel.into(),
            high: false,
        }
    }

    #[test]
    fn a_board_only_has_the_rates_that_it_makes_exactly() {
        let device = describe_board(&board(), "x");
        assert_eq!(device.channels.len(), 16);
        assert_eq!((device.lowest_hz, device.highest_hz), (50, 100 * 1_000_000));
        for rate in [50, 100, 1_000_000, 12_500_000, 20_000_000, 50_000_000] {
            assert!(check(&request(rate, 1, &["0"])).is_ok(), "{rate}");
        }
        for (rate, near) in [
            (30_000_000, "25 MHz and 50 MHz"),
            (200_000_000, "100 MHz"),
            (49, "50 Hz"),
        ] {
            let error = check(&request(rate, 1, &["0"])).expect_err("it would be rounded");
            assert!(error.ends_with(&format!("it has: {near}")), "{error}");
        }
    }

    #[test]
    fn a_board_has_a_memory_for_each_group_of_channels() {
        let (one, both): (&[_], &[_]) = (&["8", "15"], &["7", "8"]);
        for (channels, most) in [(one, 221_760), (both, 110_880), (&[], 110_880)] {
            assert!(check(&request(1_000_000, most, channels)).is_ok());
            let error = check(&request(1_000_000, most + 1, channels)).expect_err("too long");
            assert!(error.ends_with(&format!("at most {most}")), "{error}");
        }
    }

    #[test]
    fn a_trigger_has_its_own_limits() {
        let with = |rate, channels: &[&str], trigger: Vec<LogicLevel>| LogicCaptureRequest {
            trigger,
            ..request(rate, 1000, channels)
        };
        let good = check(&with(20_000_000, &["0", "4"], vec![low("4")])).expect("it can");
        let trigger = good.trigger.expect("it waits");
        assert_eq!(trigger.argument(), "4=0");
        assert_eq!((trigger.before_percent, trigger.wait_seconds), (0, 30));
        assert!(check(&with(10_000_000, &["0", "15"], vec![low("0"), low("15")])).is_ok());
        for (request, reason) in [
            (with(25_000_000, &["0"], vec![low("0")]), "at most 20 M"),
            (
                with(20_000_000, &["0", "8"], vec![low("0")]),
                "at most 10 M",
            ),
            (with(1_000_000, &["0"], vec![low("4")]), "is not captured"),
            (with(1_000_000, &[], vec![low("x")]), "is not captured"),
            (
                with(1_000_000, &["0"], vec![low("0"), low("0")]),
                "more than once",
            ),
            (
                LogicCaptureRequest {
                    before_percent: 100,
                    ..with(1_000_000, &["0"], vec![low("0")])
                },
                "At most 99%",
            ),
            (
                LogicCaptureRequest {
                    wait_seconds: 3601,
                    ..with(1_000_000, &["0"], vec![low("0")])
                },
                "3600 s at most",
            ),
        ] {
            let error = check(&request).expect_err(reason);
            assert!(error.contains(reason), "{error}");
        }
        let fx2 = parse_device(LIST).expect("it is valid");
        let error = plan(&with(1_000_000, &["D0"], vec![low("D0")]), &fx2);
        assert!(error.expect_err("it has none").contains("cannot wait"));
    }

    #[test]
    fn samples_cut_anywhere_lose_nothing() {
        let sent: Vec<u8> = (0..40).collect();
        let kept: Vec<u8> = (0..40).filter(|n| n % 4 < 2).collect();
        for size in 1..10 {
            let mut shrink = Shrink::new(2);
            let got: Vec<_> = sent
                .chunks(size)
                .flat_map(|piece| shrink.add(piece).into_owned())
                .collect();
            assert_eq!(got, kept, "{size}");
        }
    }

    #[test]
    fn what_the_analyzer_has_is_understood() {
        let device = parse_device(DEMO).expect("it is valid");
        assert_eq!(device.model, "Demo device");
        assert_eq!(device.channels.len(), 8);
        assert_eq!((device.lowest_hz, device.highest_hz), (1, 1_000_000_000));
        let device = parse_device(LIST).expect("it is valid");
        assert_eq!(device.model, "sigrok FX2 LA (8ch)");
        assert_eq!(device.rates_hz, [20_000, 25_000, 1_000_000, 24_000_000]);
        for text in [
            "",
            "No devices found.",
            &LIST.replace("D7", "D7,x"),
            &LIST.replace("samplerate ", "rate "),
        ] {
            assert!(parse_device(text).is_none(), "{text}");
        }
    }

    #[test]
    fn what_it_does_not_have_is_rejected() {
        let device = parse_device(LIST).expect("it is valid");
        let good = plan(&request(1_000_000, 1000, &["D3", "D0"]), &device);
        let good = good.expect("it has it").description;
        assert_eq!(good.unit, 1);
        assert_eq!(good.channels, [(0, "D0".into()), (3, "D3".into())]);
        let error = plan(&request(100_000_000, 1, &[]), &device).expect_err("too fast");
        assert!(error.contains("20 kHz, 25 kHz, 1 MHz, 24 MHz"), "{error}");
        let error = plan(&request(1_000_000, 1, &["D8"]), &device).expect_err("missing");
        assert!(error.contains("no channel D8"), "{error}");
        for samples in [0, u64::MAX] {
            assert!(plan(&request(1_000_000, samples, &[]), &device).is_err());
        }
        let demo = parse_device(DEMO).expect("it is valid");
        let error = plan(&request(7_000_000_000, 1, &[]), &demo).expect_err("too fast");
        assert!(error.contains("from 1 Hz to 1 GHz"), "{error}");
        assert!(plan(&request(0, 1, &[]), &demo).is_err());
    }
}
