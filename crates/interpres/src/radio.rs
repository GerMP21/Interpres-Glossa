// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Levels of radio frequencies, with an RTL-SDR receiver. The driver of the kernel is
//! only for television, so `rtl_test` and `rtl_power` use its USB device, in another
//! process.
//!
//! It only receives. Those programs can also power an antenna (`-T`), which can damage
//! what is connected, and nothing here asks for it.
//!
//! `rtl_power` gives levels and ends well even when the tuner does not reach a
//! frequency or the receiver was disconnected, so both are checked here.

#[cfg(feature = "radio-sensors")]
pub mod sensors;

use std::{
    fs,
    io::{self, Read as _, Seek as _, Write as _},
    ops::RangeInclusive,
    path::{Path, PathBuf},
    process::{ChildStderr, ChildStdout, Command},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use interpres_client::{
    ApiError, ErrorCode, RadioReceiver, SpectrumCapture, SpectrumRequest, SpectrumSweep,
};
use interpres_common::spectrum::{self, Assembler, Summary, megahertz};
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::{
    devices::Node,
    jobs::lock,
    live::{Batch, Feed, Item, Store},
    operations::{Operator, Signal},
    program::{self, MAX_TEXT, Process, read_soon},
    sessions::format::hex,
    uart::now_ns,
};

/// Where the packages of the distributions install them.
const TEST: &str = "/usr/bin/rtl_test";
const POWER: &str = "/usr/bin/rtl_power";
const SENSORS: &str = "/usr/bin/rtl_433";
/// Time to say what the receiver has. It takes less than a second.
const ANSWER: Duration = Duration::from_secs(10);
/// Time to prepare the receiver, besides three sweeps.
const MARGIN: Duration = Duration::from_secs(10);

const WIDTH_HZ: RangeInclusive<u64> = 100_000..=100_000_000;
const STEP_HZ: RangeInclusive<u32> = 500..=100_000;
const LEVELS: RangeInclusive<u64> = 10..=4096;
const SECONDS: RangeInclusive<u32> = 1..=3600;
/// What the receiver measures at once, at most.
const TUNING_HZ: u64 = 2_000_000;
/// Time for each tuning, measured with a real receiver and rounded up.
const TUNING_S: f64 = 0.07;

/// Part of the name of each tuner, and what it usually reaches. The sources are in
/// `crates/SOURCES.md`.
const TUNERS: [(&str, &[(u64, u64)]); 6] = [
    (
        "E4000",
        &[(52_000_000, 1_100_000_000), (1_250_000_000, 2_200_000_000)],
    ),
    ("FC0012", &[(22_000_000, 948_600_000)]),
    ("FC0013", &[(22_000_000, 1_100_000_000)]),
    (
        "2580",
        &[(146_000_000, 308_000_000), (438_000_000, 924_000_000)],
    ),
    ("R820T", &[(24_000_000, 1_766_000_000)]),
    ("R828D", &[(24_000_000, 1_766_000_000)]),
];

/// A receiver and the programs that use it. No text of a user is ever here.
#[derive(Clone, Debug)]
pub struct Source {
    pub test: PathBuf,
    pub power: PathBuf,
    pub sensors: PathBuf,
    /// Its directory in sysfs.
    pub usb: PathBuf,
}

impl Source {
    #[must_use]
    pub fn usb(node: &Node) -> Self {
        Self {
            test: TEST.into(),
            power: POWER.into(),
            sensors: SENSORS.into(),
            usb: node.usb().into(),
        }
    }

    fn is_connected(&self) -> bool {
        self.usb.join("idVendor").exists()
    }

    /// The driver of the kernel that has the receiver, unless it is the one that lends
    /// it to programs.
    fn driver(&self) -> Option<String> {
        let port = self.usb.file_name()?.to_str()?;
        let interface = self.usb.join(format!("{port}:1.0/driver"));
        let driver = fs::canonicalize(interface).ok()?;
        let name = driver.file_name()?.to_str()?;
        (name != "usbfs").then(|| name.to_owned())
    }
}

fn disconnected() -> ApiError {
    ApiError::new(
        ErrorCode::Disconnected,
        "The receiver was disconnected",
        "Connect it again, directly to the computer if it repeats.",
    )
}

fn not_started(program: &Path, error: &io::Error) -> ApiError {
    let mut result = if error.kind() == io::ErrorKind::NotFound {
        let message = format!("{} is not installed", program.display());
        let action = if program.ends_with("rtl_433") {
            "Install the package `rtl_433`."
        } else {
            "Install the package `rtl-sdr`."
        };
        ApiError::new(ErrorCode::Unsupported, message, action)
    } else {
        let message = format!("{} did not start: {error}", program.display());
        ApiError::new(ErrorCode::Internal, message, "Check its installation.")
    };
    result.errno = error.raw_os_error();
    result
}

/// Explains what the programs print when they cannot use a receiver.
fn refused(text: &str) -> Option<ApiError> {
    let (code, message, action) = if text.contains("usb_claim_interface error") {
        (
            ErrorCode::Busy,
            "Another program is using the receiver",
            "Close it, for example Gqrx, `rtl_433` or `rtl_tcp`, and try again.",
        )
    } else if text.contains("usb_open error -3") {
        (
            ErrorCode::PermissionDenied,
            "The daemon has no permission to open the receiver",
            "Disconnect it and connect it again. If it repeats, check that the rules \
             `70-interpres.rules` are installed.",
        )
    } else if text.contains("No supported devices found") {
        (
            ErrorCode::NoResponse,
            "`rtl-sdr` did not find the receiver",
            "Disconnect it and connect it again.",
        )
    } else {
        return None;
    };
    Some(ApiError::new(code, message, action))
}

/// The last line that says something, without control characters.
fn last_line(text: &str) -> String {
    let last = text.lines().rfind(|line| !line.trim().is_empty());
    let last = last.unwrap_or("it said nothing").trim();
    last.chars().filter(|c| !c.is_control()).take(200).collect()
}

fn failed(text: &str) -> ApiError {
    refused(text).unwrap_or_else(|| {
        ApiError::new(
            ErrorCode::Internal,
            format!("The program of the receiver ended: {}", last_line(text)),
            "Disconnect the receiver, connect it again and try once more.",
        )
    })
}

/// Adds what a pipe has now. Returns whether it reached its end.
fn gather(pipe: &mut ChildStderr, text: &mut String) -> io::Result<bool> {
    let mut buffer = [0; 4096];
    match read_soon(pipe, &mut buffer)? {
        Some([]) => Ok(true),
        Some(bytes) => {
            if (text.len() as u64) < MAX_TEXT {
                text.push_str(&String::from_utf8_lossy(bytes));
            }
            Ok(false)
        }
        None => Ok(false),
    }
}

/// Asks a receiver what it has, to use it with a program. Blocks for some seconds at
/// most.
///
/// # Errors
///
/// Fails if something else has the receiver, a program is missing or it does not answer.
pub fn describe(source: &Source, program: &Path) -> Result<RadioReceiver, ApiError> {
    if !source.is_connected() {
        return Err(disconnected());
    }
    if let Some(driver) = source.driver() {
        return Err(ApiError::new(
            ErrorCode::Busy,
            format!("The driver `{driver}` of the kernel has the receiver"),
            format!(
                "Restart the computer, since the package `rtl-sdr` blocks the driver of \
                 television from then on, or unload it with `sudo modprobe -r {driver}`."
            ),
        ));
    }
    let content = fs::read(program).map_err(|error| not_started(program, &error))?;
    let failure = |error: io::Error| not_started(&source.test, &error);
    let mut command = program::command(&source.test);
    command.args(["-d", "0", "-t"]);
    // It says everything as errors.
    let (process, _output, mut errors) = Process::start(command).map_err(failure)?;
    let limit = Instant::now() + ANSWER;
    let mut text = String::new();
    let receiver = loop {
        let ended = gather(&mut errors, &mut text).map_err(failure)?;
        // With some tuners it continues with a test of minutes that is not needed.
        if let Some(receiver) = parse_receiver(&text) {
            break receiver;
        }
        if ended {
            return Err(failed(&text));
        }
        if Instant::now() > limit {
            return Err(ApiError::new(
                ErrorCode::Timeout,
                "The receiver did not answer in time",
                "Disconnect it, connect it again and try once more.",
            ));
        }
    };
    process.end();
    let name = program.file_name().unwrap_or_default();
    Ok(RadioReceiver {
        program: name.to_string_lossy().into_owned(),
        program_sha256: hex(&Sha256::digest(&content)),
        ..receiver
    })
}

/// Understands `rtl_test -t` once it said the gains, which come after the tuner.
fn parse_receiver(text: &str) -> Option<RadioReceiver> {
    let whole = &text[..=text.rfind('\n')?];
    let mut lines = whole.lines().map(str::trim);
    let gains = lines.find_map(|line| line.strip_prefix("Supported gain values ("))?;
    let (_, gains) = gains.split_once("):")?;
    let gains = gains.split_whitespace().map(|gain| {
        let gain = gain.parse::<f64>().ok()?;
        (gain.abs() < 1000.0).then(|| (gain * 10.0).round() as i32)
    });
    // The first line that starts so counts the receivers.
    let mut found = whole
        .lines()
        .filter_map(|line| line.trim().strip_prefix("Found "));
    let tuner = found.find_map(|rest| rest.strip_suffix(" tuner"));
    let tuner = tuner.unwrap_or_default();
    let tuner: String = tuner.chars().filter(|c| !c.is_control()).take(60).collect();
    let known = TUNERS.iter().find(|(name, _)| tuner.contains(name));
    Some(RadioReceiver {
        ranges_hz: known.map(|(_, ranges)| ranges.to_vec()).unwrap_or_default(),
        gains_tenths: gains.collect::<Option<_>>()?,
        tuner,
        ..RadioReceiver::default()
    })
}

/// A capture that the receiver can do.
#[derive(Clone, Debug)]
pub struct Plan {
    pub request: SpectrumRequest,
    pub receiver: RadioReceiver,
    /// Seconds between two sweeps.
    pub interval_s: u32,
}

/// Checks a request against the limits and what the receiver said.
///
/// # Errors
///
/// Explains what is not possible.
pub fn plan(request: SpectrumRequest, receiver: RadioReceiver) -> Result<Plan, String> {
    let (low, high) = (request.low_hz, request.high_hz);
    let width = high.saturating_sub(low);
    if !WIDTH_HZ.contains(&width) {
        return Err(format!(
            "A range has from {} to {} of width",
            megahertz(*WIDTH_HZ.start()),
            megahertz(*WIDTH_HZ.end())
        ));
    }
    if !STEP_HZ.contains(&request.step_hz) {
        let (first, last) = STEP_HZ.into_inner();
        return Err(format!("The detail goes from {first} to {last} Hz"));
    }
    if !LEVELS.contains(&width.div_ceil(request.step_hz.into())) {
        let (first, last) = LEVELS.into_inner();
        return Err(format!(
            "A range is divided in {first} to {last} parts, so it needs a detail from {} to {} Hz",
            width.div_ceil(last).max((*STEP_HZ.start()).into()),
            (width / first).min((*STEP_HZ.end()).into())
        ));
    }
    if !SECONDS.contains(&request.seconds) {
        let (first, last) = SECONDS.into_inner();
        return Err(format!("A capture lasts from {first} to {last} seconds"));
    }
    if !receiver.reaches(low, high) {
        let ranges = receiver.ranges_hz.iter();
        let ranges: Vec<_> = ranges
            .map(|(low, high)| format!("from {} to {}", megahertz(*low), megahertz(*high)))
            .collect();
        return Err(format!(
            "The tuner {} usually reaches {}. Outside it gives levels that mean nothing",
            receiver.tuner,
            ranges.join(" and ")
        ));
    }
    if !request.automatic_gain && !receiver.gains_tenths.contains(&request.gain_tenths) {
        let gains = receiver.gains_tenths.iter();
        let gains: Vec<_> = gains.map(|g| decibels(*g)).collect();
        return Err(format!(
            "{} dB is not a gain of this receiver. It has {}",
            decibels(request.gain_tenths),
            gains.join(", ")
        ));
    }
    let tunings = width.div_ceil(TUNING_HZ) as f64;
    Ok(Plan {
        request,
        receiver,
        interval_s: (tunings * TUNING_S).ceil().max(1.0) as u32,
    })
}

/// A gain, from tenths of a decibel.
fn decibels(tenths: i32) -> String {
    format!("{:.1}", f64::from(tenths) / 10.0)
}

impl Plan {
    /// Space that it needs at most.
    #[must_use]
    pub fn bytes(&self) -> u64 {
        let request = &self.request;
        let width = request.high_hz - request.low_hz;
        // The program can give twice the detail. A level has up to 8 characters.
        let levels = 2 * width.div_ceil(request.step_hz.into()) * 8;
        let sweeps = u64::from(request.seconds / self.interval_s) + 3;
        sweeps * (levels + (width / 1_000_000 + 2) * 100)
    }

    fn command(&self, program: &Path) -> Command {
        let request = &self.request;
        let mut command = program::command(program);
        command.args(["-d", "0", "-f"]);
        let (low, high) = (request.low_hz, request.high_hz);
        command.arg(format!("{low}:{high}:{}", request.step_hz));
        command.args(["-i", &self.interval_s.to_string()]);
        // The edges of each tuning are weaker, and a strong signal must not spread.
        command.args(["-c", "25%", "-w", "hamming"]);
        if !request.automatic_gain {
            command.args(["-g", &decibels(request.gain_tenths)]);
        }
        command.arg("-");
        command
    }
}

/// What the one that measures tells the one that records.
#[derive(Debug, Default)]
struct Ending {
    cut: u32,
    complete: bool,
    problem: Option<ApiError>,
}

/// The result of the last capture of a bus.
pub type Last = Arc<Mutex<Option<SpectrumCapture>>>;

/// A receiver that is measuring.
pub struct Sweeping {
    process: Option<Process>,
    output: ChildStdout,
    errors: ChildStderr,
    said: String,
    line: Vec<u8>,
    assembler: Assembler,
    /// Whole sweeps that arrived together with a failure, so nobody knows if they are good.
    doubtful: u32,
    source: Source,
    seconds: Duration,
    patience: Duration,
    first: Option<Instant>,
    last: Instant,
    ending: Arc<Mutex<Ending>>,
}

/// Starts to measure. What it gives is recorded in a file of the session.
///
/// # Errors
///
/// Fails if the program does not start.
pub fn start(source: &Source, plan: &Plan) -> Result<Sweeping, ApiError> {
    let started = Process::start(plan.command(&source.power));
    let (process, output, errors) = started.map_err(|e| not_started(&source.power, &e))?;
    let interval = Duration::from_secs(plan.interval_s.into());
    Ok(Sweeping {
        process: Some(process),
        output,
        errors,
        said: String::new(),
        line: Vec::new(),
        assembler: Assembler::new(plan.request.low_hz, plan.request.high_hz),
        doubtful: 0,
        source: source.clone(),
        seconds: Duration::from_secs(plan.request.seconds.into()),
        patience: interval * 3 + MARGIN,
        first: None,
        last: Instant::now(),
        ending: Arc::default(),
    })
}

impl Sweeping {
    /// What the program says when it loses the receiver or does not obey. It can go on
    /// printing old levels after it.
    fn check(&mut self) -> Result<bool, ApiError> {
        let failure = |error: io::Error| failed(&error.to_string());
        let before = self.said.len();
        let ended = gather(&mut self.errors, &mut self.said).map_err(failure)?;
        if !self.source.is_connected() {
            return Err(disconnected());
        }
        if self.said.len() == before {
            return Ok(ended);
        }
        if let Some(error) = refused(&self.said) {
            return Err(error);
        }
        for problem in ["sync read failed", "dropped samples", "Failed to"] {
            if let Some(line) = self.said.lines().find(|line| line.contains(problem)) {
                return Err(ApiError::new(
                    ErrorCode::Disconnected,
                    format!("The receiver stopped answering well: {}", last_line(line)),
                    "Disconnect it, connect it again and try once more.",
                ));
            }
        }
        Ok(ended)
    }

    /// The whole sweeps of the lines that arrived.
    fn take_sweeps(&mut self) -> Result<Vec<SpectrumSweep>, String> {
        let mut sweeps = Vec::new();
        while let Some(end) = self.line.iter().position(|byte| *byte == b'\n') {
            let line: Vec<u8> = self.line.drain(..=end).collect();
            let line = String::from_utf8_lossy(&line);
            sweeps.extend(self.assembler.add(line.trim_end())?);
        }
        Ok(sweeps)
    }

    /// Counts what arrived together with a failure, and does not use it.
    fn discard(&mut self) {
        let sweeps = self.take_sweeps().map_or(0, |sweeps| sweeps.len());
        self.doubtful += u32::try_from(sweeps).unwrap_or(u32::MAX);
    }

    fn next(&mut self) -> Result<Vec<SpectrumSweep>, ApiError> {
        let mut buffer = [0; 16 * 1024];
        let read = read_soon(&mut self.output, &mut buffer);
        let bytes = read.map_err(|error| failed(&error.to_string()))?;
        let ended = bytes == Some(&[]);
        self.line.extend_from_slice(bytes.unwrap_or_default());
        // After the levels, since what it says before them can make them wrong.
        let silent = self.check().inspect_err(|_| self.discard())?;
        if ended {
            // What it said last can still be on its way.
            let limit = Instant::now() + Duration::from_secs(1);
            let mut silent = silent;
            while !silent && Instant::now() < limit {
                silent = self.check()?;
            }
            return Err(failed(&self.said));
        }
        let sweeps = self.take_sweeps().map_err(|error| {
            ApiError::new(
                ErrorCode::Internal,
                format!("`rtl_power` answered something unexpected: {error}"),
                "Report it with the version of the package `rtl-sdr`.",
            )
        })?;
        if self.line.len() > 1024 * 1024 {
            return Err(failed("it gave a line without an end"));
        }
        let now = Instant::now();
        if !sweeps.is_empty() {
            self.first.get_or_insert(now);
            self.last = now;
        } else if now - self.last > self.patience {
            return Err(ApiError::new(
                ErrorCode::Timeout,
                "The receiver stopped giving levels",
                "Disconnect it, connect it again and try once more.",
            ));
        }
        Ok(sweeps)
    }

    /// Whether it lasted what was asked for, with more than the sweep that settles it.
    fn is_complete(&self) -> bool {
        let long = |first: Instant| first.elapsed() >= self.seconds;
        self.first.is_some_and(long) && self.assembler.number() > 1
    }
}

impl Feed for Sweeping {
    fn read(&mut self) -> io::Result<Batch> {
        if self.is_complete() {
            lock(&self.ending).complete = true;
            return Err(io::Error::other("it lasted what was asked for"));
        }
        let next = self.next();
        let mut ending = lock(&self.ending);
        ending.cut = self.assembler.cut() + self.doubtful;
        let sweeps = next.map_err(|error| {
            let message = error.message.clone();
            ending.problem = Some(error);
            io::Error::other(message)
        })?;
        let time_ns = now_ns();
        let items = sweeps.iter().map(|sweep| Item {
            time_ns,
            data: sweep.encode(),
        });
        Ok(Batch {
            items: items.collect(),
            ..Batch::default()
        })
    }
}

impl Drop for Sweeping {
    fn drop(&mut self) {
        if let Some(process) = self.process.take() {
            process.end();
        }
    }
}

/// Leaves only what was written whole, and returns the hash of the file.
fn seal(file: &mut fs::File, length: u64) -> io::Result<String> {
    file.set_len(length)?;
    file.sync_all()?;
    file.rewind()?;
    let mut content = Vec::new();
    let mut hash = Sha256::new();
    loop {
        content.clear();
        let piece = (&mut *file).take(64 * 1024).read_to_end(&mut content)?;
        if piece == 0 {
            return Ok(hex(&hash.finalize()));
        }
        hash.update(&content);
    }
}

/// Writes the file of a spectrum, and records it whatever happens.
pub struct Recording {
    file: fs::File,
    /// Bytes of its whole sweeps.
    length: u64,
    /// Missing once it was recorded.
    signal: Option<Signal>,
    operator: Operator,
    summary: Summary,
    result: SpectrumCapture,
    ending: Arc<Mutex<Ending>>,
    source: Source,
    last: Last,
}

impl Recording {
    /// # Errors
    ///
    /// Fails if the file cannot be written. That is recorded too.
    pub fn new(
        operator: Operator,
        (signal, file): (Signal, fs::File),
        plan: &Plan,
        sweeping: &Sweeping,
        last: Last,
    ) -> io::Result<Self> {
        let mut recording = Self {
            file,
            length: 0,
            result: SpectrumCapture {
                session: signal.session.clone(),
                file: signal.name.clone(),
                receiver: plan.receiver.clone(),
                request: plan.request,
                ..SpectrumCapture::default()
            },
            signal: Some(signal),
            operator,
            summary: Summary::default(),
            ending: Arc::clone(&sweeping.ending),
            source: sweeping.source.clone(),
            last,
        };
        let header = format!("{}\n", spectrum::HEADER);
        recording.file.write_all(header.as_bytes())?;
        recording.length = header.len() as u64;
        Ok(recording)
    }

    fn write(&mut self, item: &Item) -> io::Result<()> {
        let sweep = SpectrumSweep::decode(&item.data).map_err(io::Error::other)?;
        self.summary.add(&sweep).map_err(io::Error::other)?;
        let mut text = Vec::new();
        spectrum::write_sweep(&mut text, item.time_ns, &sweep)?;
        self.file.write_all(&text)?;
        self.length += text.len() as u64;
        self.result.sweeps += 1;
        Ok(())
    }

    fn finish(&mut self, reason: &str) -> io::Result<()> {
        let Some(signal) = self.signal.take() else {
            return Ok(());
        };
        let bus = signal.bus().to_owned();
        let mut problem = {
            let mut ending = lock(&self.ending);
            self.result.cut = ending.cut;
            self.result.complete = ending.complete;
            ending.problem.take()
        };
        let empty = self.result.sweeps == 0;
        match seal(&mut self.file, self.length) {
            Ok(hash) if !empty => self.result.sha256 = hash,
            Ok(_) => {}
            Err(error) => problem = Some(signal.not_stored(&error)),
        }
        // The notice of the disconnection can come first, as a request to stop.
        if problem.is_none() && !self.result.complete && !self.source.is_connected() {
            problem = Some(disconnected());
        }
        let stopped = problem.is_none() && !self.result.complete && reason == "stopped";
        if problem.is_none() && !self.result.complete && !stopped {
            let action = "Check the disk space and try again.";
            problem = Some(ApiError::new(ErrorCode::NotRecorded, reason, action));
        }
        // Sweeps that did not reach the file are not all of it.
        self.result.complete &= problem.is_none() && self.result.not_stored == 0;
        let problem = problem.map(|error| error.on_bus(&bus));
        if let Some(error) = &problem {
            self.result.problem.clone_from(&error.message);
            self.result.action.clone_from(&error.action);
        } else if stopped {
            self.result.problem = "It was stopped".into();
            self.result.action = "Capture it again to have all of it.".into();
        } else if self.result.not_stored > 0 {
            self.result.problem = "The disk was too slow for some sweeps".into();
            self.result.action = "Capture it again without other work on the disk.".into();
        }
        self.result.floor_db = self.summary.floor().map_or(0.0, spectrum::rounded);
        self.result.peaks = self.summary.peaks();
        if empty {
            self.result.file.clear();
        }
        let result = &self.result;
        let peaks = result.peaks.iter();
        let peaks: Vec<_> = peaks
            .map(|p| json!({ "hz": p.hz, "level_db": p.level_db, "doubtful": p.doubtful }))
            .collect();
        let details = json!({
            "complete": result.complete,
            "stopped": stopped,
            "sweeps": result.sweeps,
            "cut": result.cut,
            "not_stored": result.not_stored,
            "sha256": result.sha256,
            "tuner": result.receiver.tuner,
            "range_checked": result.receiver.is_range_known(),
            "program": result.receiver.program,
            "program_sha256": result.receiver.program_sha256,
            "floor_db": result.floor_db,
            "peaks": peaks,
        });
        let ended = self
            .operator
            .end_capture_now(signal, details, problem.as_ref(), empty);
        if let Err(error) = &ended {
            self.result.complete = false;
            self.result.problem.clone_from(&error.message);
            self.result.action.clone_from(&error.action);
        }
        *lock(&self.last) = Some(self.result.clone());
        ended.map_err(|error| io::Error::other(error.message))
    }
}

impl Store for Recording {
    fn store(&mut self, batch: &Batch, dropped: u64) -> io::Result<()> {
        let dropped = u32::try_from(dropped).unwrap_or(u32::MAX);
        self.result.not_stored = self.result.not_stored.saturating_add(dropped);
        let written = batch.items.iter().try_for_each(|item| self.write(item));
        written.inspect_err(|error| {
            if let Some(signal) = &self.signal {
                lock(&self.ending).problem = Some(signal.not_stored(error));
            }
        })
    }

    fn end(&mut self, reason: &str) -> io::Result<()> {
        self.finish(reason)
    }
}

impl Drop for Recording {
    fn drop(&mut self) {
        // Only if the capture did not end by itself.
        if let Err(error) = self.finish("The capture was interrupted") {
            eprintln!("interpres: the end of a spectrum was not recorded: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MHZ: u64 = 1_000_000;
    const SAID: &str = "Found 1 device(s):\n  0:  Realtek, RTL2832U, SN: 1\n\n\
        Using device 0: Generic RTL2832U\nFound Fitipower FC0013 tuner\n\
        Supported gain values (3): -9.9 7.1 19.7 \n";

    fn receiver(text: &str) -> RadioReceiver {
        parse_receiver(text).expect("it is understood")
    }

    fn request(low_hz: u64, high_hz: u64, step_hz: u32) -> SpectrumRequest {
        SpectrumRequest {
            low_hz,
            high_hz,
            step_hz,
            automatic_gain: false,
            gain_tenths: 197,
            seconds: 10,
        }
    }

    #[test]
    fn what_the_receiver_has_is_understood() {
        let found = receiver(SAID);
        assert_eq!(found.tuner, "Fitipower FC0013");
        assert_eq!(found.gains_tenths, [-99, 71, 197]);
        assert_eq!(found.ranges_hz, [(22 * MHZ, 1100 * MHZ)]);
        let other = receiver(&SAID.replace("Fitipower FC0013", "Acme X1"));
        assert!(!other.is_range_known() && other.reaches(MHZ, 9000 * MHZ));
        // The line of the gains has not arrived whole.
        assert_eq!(parse_receiver(SAID.trim_end()), None);
        assert_eq!(parse_receiver(&SAID.replace("7.1", "many")), None);
        assert_eq!(parse_receiver(""), None);
    }

    #[test]
    fn every_tuner_has_its_range() {
        for (name, inside, outside) in [
            ("Elonics E4000", (1300, 1310), (1090, 1260)),
            ("Fitipower FC0012", (900, 948), (940, 950)),
            ("Fitipower FC0013", (1000, 1100), (1099, 1101)),
            ("FCI 2580", (433 + 6, 445), (305, 440)),
            ("Rafael Micro R820T", (24, 26), (23, 25)),
            ("Rafael Micro R828D", (1700, 1766), (1765, 1767)),
        ] {
            let found = receiver(&SAID.replace("Fitipower FC0013", name));
            assert!(found.reaches(inside.0 * MHZ, inside.1 * MHZ), "{name}");
            assert!(!found.reaches(outside.0 * MHZ, outside.1 * MHZ), "{name}");
        }
        assert_eq!(TUNERS.len(), 6);
    }

    #[test]
    fn what_cannot_be_measured_is_rejected() {
        let error = |request| plan(request, receiver(SAID)).expect_err("it is rejected");
        let good = request(433 * MHZ, 435 * MHZ, 10_000);
        assert!(plan(good, receiver(SAID)).is_ok());
        let text = error(request(1500 * MHZ, 1502 * MHZ, 10_000));
        assert!(text.contains("from 22 MHz to 1100 MHz"), "{text}");
        assert!(error(request(435 * MHZ, 433 * MHZ, 10_000)).contains("width"));
        assert!(error(request(100 * MHZ, 201 * MHZ, 50_000)).contains("0.1 MHz to 100 MHz"));
        assert!(error(request(100 * MHZ, 101 * MHZ, 499)).contains("500 to 100000 Hz"));
        let text = error(request(100 * MHZ, 200 * MHZ, 1000));
        assert!(text.contains("from 24415 to 100000 Hz"), "{text}");
        assert!(plan(request(100 * MHZ, 200 * MHZ, 24_415), receiver(SAID)).is_ok());
        assert!(error(SpectrumRequest { seconds: 0, ..good }).contains("3600"));
        let gain = SpectrumRequest {
            gain_tenths: 500,
            ..good
        };
        assert!(error(gain).contains("-9.9, 7.1, 19.7"));
        let automatic = SpectrumRequest {
            automatic_gain: true,
            ..gain
        };
        assert!(plan(automatic, receiver(SAID)).is_ok());
    }

    #[test]
    fn wide_ranges_have_time_for_every_tuning() {
        for (width, seconds) in [(2, 1), (26, 1), (50, 2), (100, 4)] {
            let request = request(100 * MHZ, (100 + width) * MHZ, 50_000);
            let plan = plan(request, receiver(SAID)).expect("it is valid");
            assert_eq!(plan.interval_s, seconds, "{width} MHz");
        }
    }

    #[test]
    fn the_antenna_never_gets_a_voltage() {
        for automatic_gain in [false, true] {
            let request = SpectrumRequest {
                automatic_gain,
                gain_tenths: -99,
                ..request(433 * MHZ, 435 * MHZ, 10_000)
            };
            let plan = plan(request, receiver(SAID)).expect("it is valid");
            let command = plan.command(Path::new(POWER));
            let arguments: Vec<_> = command.get_args().filter_map(|a| a.to_str()).collect();
            let options = ["-d", "-f", "-i", "-c", "-w", "-g", "-", "-9.9"];
            for argument in arguments.iter().filter(|a| a.starts_with('-')) {
                assert!(options.contains(argument), "{argument}");
            }
            assert_eq!(arguments[3], "433000000:435000000:10000");
            assert_eq!(arguments.contains(&"-g"), !automatic_gain);
        }
    }
}
