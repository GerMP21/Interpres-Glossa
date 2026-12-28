// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Radio sensors, with `rtl_433`. It receives what anybody nearby transmits, so only
//! what the user chooses reaches the disk.
//!
//! That program can also send what it hears to a network, read a configuration of its
//! own, save raw samples and power an antenna. Nothing here asks for any of it.

use std::{
    collections::BTreeSet,
    fs,
    io::{self, Write as _},
    path::Path,
    process::{ChildStderr, ChildStdout, Command},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use interpres_client::{
    ApiError, ErrorCode, RadioMessage, RadioReceiver, SensorKey, SensorsCapture, SensorsRequest,
};
use interpres_common::{sensors, spectrum::megahertz};
use serde_json::{Value, json};

use super::{Source, decibels, disconnected, failed, gather, not_started, refused};
use crate::{
    jobs::lock,
    live::{Batch, Feed, Item, Store},
    operations::{Operator, Signal},
    program::{self, Process, read_soon},
    uart::now_ns,
};

const SECONDS: std::ops::RangeInclusive<u32> = 1..=24 * 3600;
/// Sensors that can be saved at once.
pub const MOST_CHOSEN: usize = 64;
/// Longest message that is read.
const LONGEST: usize = 64 * 1024;
/// Space for each second of a reception, at most.
const BYTES_PER_SECOND: u64 = 1024;
/// The narrow one is the usual of the program. In the bands over 800 MHz the sensors
/// use more frequencies.
const NARROW: u32 = 250_000;
const WIDE: u32 = 1_024_000;

/// The sensors that are being saved.
pub type Chosen = Arc<Mutex<BTreeSet<SensorKey>>>;
/// The result of the last reception of a bus.
pub type Last = Arc<Mutex<Option<SensorsCapture>>>;

/// A reception that the receiver can do.
#[derive(Clone, Debug)]
pub struct Plan {
    pub request: SensorsRequest,
    pub receiver: RadioReceiver,
}

/// Samples each second, which is also the width that is heard.
fn rate(frequency_hz: u64) -> u32 {
    if frequency_hz < 800_000_000 {
        NARROW
    } else {
        WIDE
    }
}

/// Checks a request against the limits and what the receiver said.
///
/// # Errors
///
/// Explains what is not possible.
pub fn plan(request: SensorsRequest, receiver: RadioReceiver) -> Result<Plan, String> {
    if !SECONDS.contains(&request.seconds) {
        return Err("A reception lasts from 1 second to 24 hours".into());
    }
    check_chosen(&request.saved)?;
    let hertz = request.frequency_hz;
    let half = u64::from(rate(hertz) / 2);
    if hertz <= half || !receiver.reaches(hertz - half, hertz.saturating_add(half)) {
        return Err(format!(
            "The tuner {} does not usually reach {}",
            receiver.tuner,
            megahertz(hertz)
        ));
    }
    if !request.automatic_gain && !receiver.gains_tenths.contains(&request.gain_tenths) {
        let gains: Vec<_> = receiver.gains_tenths.iter().map(|g| decibels(*g)).collect();
        return Err(format!(
            "{} dB is not a gain of this receiver. It has {}",
            decibels(request.gain_tenths),
            gains.join(", ")
        ));
    }
    Ok(Plan { request, receiver })
}

/// # Errors
///
/// Fails if there are too many, or one of them could not be a sensor.
pub fn check_chosen(chosen: &[SensorKey]) -> Result<(), String> {
    if chosen.len() > MOST_CHOSEN {
        return Err(format!("At most {MOST_CHOSEN} sensors are saved at once"));
    }
    let fits = |text: &String| text.len() <= 200 && !text.chars().any(char::is_control);
    let valid = |key: &SensorKey| {
        !key.model.is_empty() && [&key.model, &key.id, &key.channel].into_iter().all(fits)
    };
    if chosen.iter().all(valid) {
        Ok(())
    } else {
        Err("A sensor has a model, and names without control characters".into())
    }
}

/// How a sensor is written in a session.
#[must_use]
pub fn key_json(key: &SensorKey) -> Value {
    let known = |text: &str| (!text.is_empty()).then(|| text.to_owned());
    json!({ "model": key.model, "id": known(&key.id), "channel": known(&key.channel) })
}

impl Plan {
    /// Space that it needs at most.
    #[must_use]
    pub fn bytes(&self) -> u64 {
        u64::from(self.request.seconds) * BYTES_PER_SECOND
    }

    fn command(&self, program: &Path) -> Command {
        let request = &self.request;
        let mut command = program::command(program);
        // An empty configuration, or it would look for the one of the computer.
        command.args(["-c", "/dev/null", "-d", "0"]);
        command.args(["-f", &request.frequency_hz.to_string()]);
        command.args(["-s", &rate(request.frequency_hz).to_string()]);
        if !request.automatic_gain {
            command.args(["-g", &decibels(request.gain_tenths)]);
        }
        // The second one says why it cannot work.
        command.args(["-F", "json", "-F", "log"]);
        command.args(["-M", "level", "-C", "si"]);
        command
    }
}

#[derive(Debug, Default)]
struct Ending {
    not_chosen: u32,
    others: u32,
    not_understood: u32,
    complete: bool,
    problem: Option<ApiError>,
}

/// A receiver that is listening to sensors.
pub struct Listening {
    process: Option<Process>,
    output: ChildStdout,
    errors: ChildStderr,
    said: String,
    line: Vec<u8>,
    source: Source,
    seconds: Duration,
    started: Instant,
    /// Why it ended, once what arrived before was given.
    problem: Option<ApiError>,
    chosen: Chosen,
    ending: Arc<Mutex<Ending>>,
}

/// Starts to receive.
///
/// # Errors
///
/// Fails if the program does not start.
pub fn start(source: &Source, plan: &Plan, chosen: Chosen) -> Result<Listening, ApiError> {
    let started = Process::start(plan.command(&source.sensors));
    let (process, output, errors) = started.map_err(|e| not_started(&source.sensors, &e))?;
    Ok(Listening {
        process: Some(process),
        output,
        errors,
        said: String::new(),
        line: Vec::new(),
        source: source.clone(),
        seconds: Duration::from_secs(plan.request.seconds.into()),
        started: Instant::now(),
        problem: None,
        chosen,
        ending: Arc::default(),
    })
}

impl Listening {
    /// The messages of the lines that arrived.
    fn take_messages(&mut self) -> Vec<RadioMessage> {
        let mut messages = Vec::new();
        while let Some(end) = self.line.iter().position(|byte| *byte == b'\n') {
            let line: Vec<u8> = self.line.drain(..=end).collect();
            // It also writes there what it does, such as the serial number that it opens.
            if line.first() == Some(&b'{') {
                messages.extend(self.understand(&line));
            }
        }
        if self.line.len() > LONGEST {
            self.line.clear();
            lock(&self.ending).not_understood += 1;
        }
        messages
    }

    fn understand(&self, line: &[u8]) -> Option<RadioMessage> {
        let mut ending = lock(&self.ending);
        let Ok(mut message) = sensors::parse(&String::from_utf8_lossy(line)) else {
            ending.not_understood += 1;
            return None;
        };
        match &mut message.sensor {
            None => ending.others += 1,
            Some(sensor) => {
                sensor.saved = lock(&self.chosen).contains(&sensor.key);
                ending.not_chosen += u32::from(!sensor.saved);
            }
        }
        Some(message)
    }

    fn next(&mut self) -> Result<Vec<RadioMessage>, ApiError> {
        if let Some(problem) = self.problem.take() {
            return Err(problem);
        }
        let mut buffer = [0; 16 * 1024];
        let read = read_soon(&mut self.output, &mut buffer);
        let bytes = read.map_err(|error| failed(&error.to_string()))?;
        let ended = bytes == Some(&[]);
        self.line.extend_from_slice(bytes.unwrap_or_default());
        let messages = self.take_messages();
        // What it said last can still be on its way.
        let limit = Instant::now() + Duration::from_secs(1);
        while !gather(&mut self.errors, &mut self.said).unwrap_or(true)
            && ended
            && Instant::now() < limit
        {}
        let problem = if !self.source.is_connected() {
            Some(disconnected())
        } else {
            refused(&self.said).or_else(|| ended.then(|| failed(&self.said)))
        };
        // Each message is whole by itself, so a failure after it does not make it wrong.
        match problem {
            Some(problem) if messages.is_empty() => Err(problem),
            problem => {
                self.problem = problem;
                Ok(messages)
            }
        }
    }
}

impl Feed for Listening {
    fn read(&mut self) -> io::Result<Batch> {
        if self.started.elapsed() >= self.seconds {
            lock(&self.ending).complete = true;
            return Err(io::Error::other("it lasted what was asked for"));
        }
        let messages = self.next().map_err(|error| {
            let message = error.message.clone();
            lock(&self.ending).problem = Some(error);
            io::Error::other(message)
        })?;
        let time_ns = now_ns();
        let items = messages.iter().map(|message| Item {
            time_ns,
            data: message.encode(),
        });
        Ok(Batch {
            items: items.collect(),
            ..Batch::default()
        })
    }
}

impl Drop for Listening {
    fn drop(&mut self) {
        if let Some(process) = self.process.take() {
            process.end();
        }
    }
}

/// Writes the chosen sensors, and records the reception whatever happens.
pub struct Recording {
    file: fs::File,
    /// Bytes of its whole lines.
    length: u64,
    /// Missing once it was recorded.
    signal: Option<Signal>,
    operator: Operator,
    result: SensorsCapture,
    chosen: Chosen,
    ending: Arc<Mutex<Ending>>,
    source: Source,
    last: Last,
}

impl Recording {
    pub fn new(
        operator: Operator,
        (signal, file): (Signal, fs::File),
        plan: &Plan,
        listening: &Listening,
        last: Last,
    ) -> Self {
        Self {
            file,
            length: 0,
            result: SensorsCapture {
                session: signal.session.clone(),
                file: signal.name.clone(),
                receiver: plan.receiver.clone(),
                request: plan.request.clone(),
                ..SensorsCapture::default()
            },
            signal: Some(signal),
            operator,
            chosen: Arc::clone(&listening.chosen),
            ending: Arc::clone(&listening.ending),
            source: listening.source.clone(),
            last,
        }
    }

    fn write(&mut self, item: &Item) -> io::Result<()> {
        let message = RadioMessage::decode(&item.data).map_err(io::Error::other)?;
        let Some(sensor) = message.sensor.as_ref().filter(|sensor| sensor.saved) else {
            return Ok(());
        };
        let mut line = Vec::new();
        sensors::write(&mut line, item.time_ns, &message)?;
        self.file.write_all(&line)?;
        self.length += line.len() as u64;
        self.result.saved += 1;
        sensors::summarize(&mut self.result.sensors, sensor);
        Ok(())
    }

    fn finish(&mut self, reason: &str) -> io::Result<()> {
        let Some(signal) = self.signal.take() else {
            return Ok(());
        };
        let bus = signal.bus().to_owned();
        let result = &mut self.result;
        let mut problem = {
            let mut ending = lock(&self.ending);
            result.not_chosen = ending.not_chosen;
            result.others = ending.others;
            result.not_understood = ending.not_understood;
            result.complete = ending.complete;
            ending.problem.take()
        };
        result.request.saved = lock(&self.chosen).iter().cloned().collect();
        let empty = result.saved == 0;
        match crate::sessions::seal(&mut self.file, self.length) {
            Ok(hash) if !empty => result.sha256 = hash,
            Ok(_) => {}
            Err(error) => problem = Some(signal.not_stored(&error)),
        }
        // The notice of the disconnection can come first, as a request to stop.
        if problem.is_none() && !result.complete && !self.source.is_connected() {
            problem = Some(disconnected());
        }
        let stopped = problem.is_none() && !result.complete && reason == "stopped";
        if problem.is_none() && !result.complete && !stopped {
            let action = "Check the disk space and try again.";
            problem = Some(ApiError::new(ErrorCode::NotRecorded, reason, action));
        }
        result.complete &= problem.is_none() && result.not_stored == 0;
        let problem = problem.map(|error| error.on_bus(&bus));
        if let Some(error) = &problem {
            result.problem.clone_from(&error.message);
            result.action.clone_from(&error.action);
        } else if stopped {
            result.problem = "It was stopped".into();
            result.action = "Receive again to have all of it.".into();
        } else if result.not_stored > 0 {
            result.problem = "The disk was too slow for some messages".into();
            result.action = "Receive again without other work on the disk.".into();
        }
        if empty {
            result.file.clear();
        }
        let details = details(result, stopped);
        let ended = self
            .operator
            .end_capture_now(signal, details, problem.as_ref(), empty);
        if let Err(error) = &ended {
            result.complete = false;
            result.problem.clone_from(&error.message);
            result.action.clone_from(&error.action);
        }
        *lock(&self.last) = Some(result.clone());
        ended.map_err(|error| io::Error::other(error.message))
    }
}

/// What a session says of a reception. The sensors that nobody chose are only a number.
fn details(result: &SensorsCapture, stopped: bool) -> Value {
    let sensors = result.sensors.iter().map(|own| {
        let mut sensor = key_json(&own.key);
        let limits = own.last.iter().zip(&own.first);
        let limits = limits.zip(own.lowest.iter().zip(&own.highest));
        let values = limits.map(|((last, first), (lowest, highest))| {
            json!({
                "name": last.name,
                "unit": last.unit,
                "first": first.value,
                "last": last.value,
                "lowest": lowest.value,
                "highest": highest.value,
            })
        });
        sensor["messages"] = own.messages.into();
        sensor["unverified"] = own.unverified.into();
        sensor["values"] = values.collect();
        sensor
    });
    json!({
        "complete": result.complete,
        "stopped": stopped,
        "saved": result.saved,
        "not_chosen": result.not_chosen,
        "others": result.others,
        "not_understood": result.not_understood,
        "not_stored": result.not_stored,
        "sha256": result.sha256,
        "tuner": result.receiver.tuner,
        "range_checked": result.receiver.is_range_known(),
        "program": result.receiver.program,
        "program_sha256": result.receiver.program_sha256,
        "sensors": sensors.collect::<Vec<_>>(),
    })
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
        if let Err(error) = self.finish("The reception was interrupted") {
            eprintln!("interpres: the end of a reception was not recorded: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn receiver() -> RadioReceiver {
        RadioReceiver {
            tuner: "Fitipower FC0013".into(),
            ranges_hz: vec![(22_000_000, 1_100_000_000)],
            gains_tenths: vec![-99, 71, 197],
            ..RadioReceiver::default()
        }
    }

    fn request(frequency_hz: u64) -> SensorsRequest {
        SensorsRequest {
            frequency_hz,
            gain_tenths: 197,
            seconds: 60,
            ..SensorsRequest::default()
        }
    }

    #[test]
    fn what_cannot_be_received_is_rejected() {
        assert!(plan(request(433_920_000), receiver()).is_ok());
        let error = |request| plan(request, receiver()).expect_err("it is rejected");
        assert!(error(request(0)).contains("reach"));
        assert!(error(request(u64::MAX)).contains("reach"));
        assert!(error(request(1_099_900_000)).contains("1099.9 MHz"));
        let good = request(433_920_000);
        for seconds in [0, 86_401] {
            let request = SensorsRequest {
                seconds,
                ..good.clone()
            };
            assert!(error(request).contains("24 hours"));
        }
        let gain = SensorsRequest {
            gain_tenths: 1,
            ..good.clone()
        };
        assert!(error(gain).contains("-9.9, 7.1, 19.7"));
        let key = |model: &str| SensorKey {
            model: model.into(),
            ..SensorKey::default()
        };
        for saved in [vec![key("")], vec![key("A\n")], vec![key("A"); 65]] {
            let request = SensorsRequest {
                saved,
                ..good.clone()
            };
            assert!(plan(request, receiver()).is_err());
        }
    }

    #[test]
    fn nothing_dangerous_is_ever_asked_for() {
        for (hertz, automatic_gain) in [(433_920_000, false), (915_000_000, true)] {
            let request = SensorsRequest {
                automatic_gain,
                gain_tenths: -99,
                ..request(hertz)
            };
            let plan = plan(request, receiver()).expect("it is valid");
            let command = plan.command(Path::new("/usr/bin/rtl_433"));
            let arguments: Vec<_> = command.get_args().filter_map(|a| a.to_str()).collect();
            // It starts with an empty configuration.
            assert_eq!(arguments[..2], ["-c", "/dev/null"]);
            for pair in arguments.chunks(2) {
                let valid = match pair[0] {
                    "-F" => ["json", "log"].contains(&pair[1]),
                    "-M" => pair[1] == "level",
                    option => ["-c", "-d", "-f", "-s", "-g", "-C"].contains(&option),
                };
                assert!(valid, "{pair:?}");
            }
            assert_eq!(arguments.contains(&"-g"), !automatic_gain);
        }
        assert_eq!((rate(433_920_000), rate(915_000_000)), (NARROW, WIDE));
    }
}
