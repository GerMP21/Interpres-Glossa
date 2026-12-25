// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Captures of a logic analyzer. It is the only hardware that Interpres does not use
//! through a driver of the kernel: `sigrok-cli` opens its USB device, in another
//! process, so its failures do not reach the daemon.
//!
//! The samples come through a pipe, which lets the daemon count them. `sigrok-cli`
//! says that everything went well even when it writes no file.

use std::{
    fs::{self, File},
    io::{self, Read, Seek as _},
    path::PathBuf,
    process::{Child, ChildStderr, ChildStdout, Command, Stdio},
    sync::mpsc::{Receiver, SyncSender, sync_channel},
    thread,
    time::{Duration, Instant},
};

use interpres_client::{ApiError, ErrorCode, LogicCaptureRequest, LogicDevice, LogicProgress};
use interpres_common::capture::{Capture, Description, Writer, parse_rate, rate_text};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use sha2::{Digest, Sha256};

use crate::{bridges::Protocol, devices::Node, jobs::Running, sessions::format::hex};

/// Where the packages of the distributions install it.
const PROGRAM: &str = "/usr/bin/sigrok-cli";
/// Its output has no promise of staying the same, so others are not used.
const TESTED: &str = "sigrok-cli 0.7.";
/// Most samples of a capture, in bytes. The file cannot be larger than 4 GiB.
const MAX_BYTES: u64 = 2 << 30;
/// Loading the firmware takes some seconds.
const START: Duration = Duration::from_secs(20);
/// How often a capture looks at whether it must stop.
const TICK: Duration = Duration::from_millis(100);
const PIECE: usize = 64 * 1024;
/// Pieces that wait for the disk: 16 MiB.
const QUEUE: usize = 256;
/// Most text that is kept of what the program prints.
const MAX_TEXT: u64 = 64 * 1024;

/// An analyzer, as `sigrok-cli` finds it. No text of a user is ever here.
#[derive(Clone, Debug)]
pub struct Source {
    pub program: PathBuf,
    pub driver: String,
}

impl Source {
    /// The analyzer that is now at a USB port. Its number and its identifier change
    /// when it receives its firmware.
    ///
    /// # Errors
    ///
    /// Fails if it is not there.
    pub fn usb(node: &Node) -> io::Result<Self> {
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
        })
    }

    fn command(&self) -> Command {
        let mut command = Command::new(&self.program);
        // Nothing of the daemon passes to it.
        command.env_clear().env("LC_ALL", "C");
        command.stdin(Stdio::null());
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
        command
    }
}

/// A process that never outlives its owner.
struct Process(Child);

impl Drop for Process {
    fn drop(&mut self) {
        // An error means that it ended by itself.
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Process {
    /// Starts it without the capability of the daemon.
    fn start(mut command: Command) -> io::Result<(Self, ChildStdout, ChildStderr)> {
        // The set belongs to each thread, and a process inherits the one of its thread.
        let start = thread::spawn(move || {
            rustix::thread::clear_ambient_capability_set()?;
            command.spawn()
        });
        let started = start.join();
        let mut child = started.map_err(|_| io::Error::other("a thread ended"))??;
        let pipes = child.stdout.take().zip(child.stderr.take());
        let process = Self(child);
        let (output, errors) = pipes.ok_or_else(|| io::Error::other("it has no output"))?;
        Ok((process, output, errors))
    }

    /// Whether it ended well, after some time to do it.
    fn finish(&mut self) -> io::Result<bool> {
        let limit = Instant::now() + Duration::from_secs(2);
        loop {
            if let Some(status) = self.0.try_wait()? {
                return Ok(status.success());
            }
            if Instant::now() > limit {
                return Ok(false);
            }
            thread::sleep(TICK / 10);
        }
    }
}

/// What a pipe has, or nothing if it has nothing yet. No bytes mean its end.
fn read_soon<'a>(pipe: &mut ChildStdout, buffer: &'a mut [u8]) -> io::Result<Option<&'a [u8]>> {
    let wait = Timespec {
        tv_sec: 0,
        tv_nsec: TICK.as_nanos() as _,
    };
    let mut ready = [PollFd::new(pipe, PollFlags::IN)];
    if poll(&mut ready, Some(&wait))? == 0 {
        return Ok(None);
    }
    let length = pipe.read(buffer)?;
    Ok(Some(&buffer[..length]))
}

/// The first lines of a pipe. The rest is read too, or the program would wait.
fn collect(mut pipe: impl Read) -> String {
    let mut text = Vec::new();
    let _ = pipe.by_ref().take(MAX_TEXT).read_to_end(&mut text);
    let _ = io::copy(&mut pipe, &mut io::sink());
    let text = String::from_utf8_lossy(&text);
    let clean = |c: char| if c.is_control() { ' ' } else { c };
    let lines = text.lines().map(|line| line.chars().map(clean).collect());
    lines.collect::<Vec<String>>().join("\n")
}

fn failed(message: impl Into<String>, action: &str) -> ApiError {
    ApiError::new(ErrorCode::Internal, message, action)
}

fn not_started(source: &Source, error: &io::Error) -> ApiError {
    if error.kind() == io::ErrorKind::NotFound {
        return ApiError::new(
            ErrorCode::Unsupported,
            format!("{} is not installed", source.program.display()),
            "Install `sigrok-cli` and the firmware `sigrok-firmware-fx2lafw`.",
        );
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
        return Err(refused(&errors));
    }
    Ok(String::from_utf8_lossy(&text).into_owned())
}

/// Explains what `sigrok-cli` printed when it failed.
fn refused(errors: &str) -> ApiError {
    let said = said(errors);
    if errors.contains("No devices found") {
        return ApiError::new(
            ErrorCode::NoResponse,
            format!("sigrok did not find the analyzer{said}"),
            "Connect it again. If it repeats, check that its firmware is installed, in the \
             package `sigrok-firmware-fx2lafw`.",
        );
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
        return Err(format!(
            "{rate} samples per second are not available. The analyzer has {}",
            rates_text(device)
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
    Ok(Plan {
        description: Description {
            rate_hz: rate,
            unit,
            channels,
        },
        samples: request.samples,
    })
}

/// The rates of an analyzer, for people.
#[must_use]
pub fn rates_text(device: &LogicDevice) -> String {
    if device.rates_hz.is_empty() {
        return format!(
            "from {} to {}, in steps of {}",
            rate_text(device.lowest_hz),
            rate_text(device.highest_hz),
            rate_text(device.step_hz)
        );
    }
    let rates: Vec<_> = device.rates_hz.iter().map(|hz| rate_text(*hz)).collect();
    rates.join(", ")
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
    command.args(["--config", &format!("samplerate={rate}")]);
    command.args(["--samples", &plan.samples.to_string()]);
    command.args(["--output-format", "binary", "--output-file", "/dev/stdout"]);
    let (mut process, mut output, errors) =
        Process::start(command).map_err(|error| not_started(source, &error))?;
    let errors = thread::spawn(move || collect(errors));

    let limit = Instant::now() + START + plan.duration() * 2;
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
        if Instant::now() > limit {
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
        return Err(refused(&errors));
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
