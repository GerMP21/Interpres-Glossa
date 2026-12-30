// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What LoRa nodes measure, through a board with the Meshtastic firmware. A separate
//! program with another license reads the board. It gets the port already open, and only
//! lines of JSON come back.
//!
//! Nothing here can ask the board to transmit: that program only asks for its state.

use std::{
    collections::BTreeSet,
    fs,
    io::{self, Read as _, Write as _},
    path::PathBuf,
    process::{ChildStderr, ChildStdout},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use interpres_client::{
    ApiError, ErrorCode, LoraBoard, LoraCapture, LoraMessage, LoraRequest, UartParity, UartSettings,
};
use interpres_common::lora::{self, Event};
use serde_json::{Value, json};

use crate::{
    authorization::WritePermit,
    jobs::{Running, lock},
    live::{Batch, Feed, Item, Store},
    operations::{Operator, Recorded, Signal},
    program::{self, MAX_TEXT, Process, read_soon},
    uart::{Lent, Port, now_ns},
};

const SECONDS: std::ops::RangeInclusive<u32> = 1..=24 * 3600;
/// Nodes that can be saved at once.
const MOST_CHOSEN: usize = 64;
/// Longest line that is read.
const LONGEST: usize = 64 * 1024;
/// Space for each second of a reception, at most.
const BYTES_PER_SECOND: u64 = 1024;
/// How every board with this firmware speaks through its USB.
pub const SETTINGS: UartSettings = UartSettings {
    baud: 115_200,
    data_bits: 8,
    parity: UartParity::None,
    stop_bits: 1,
};

/// The nodes that are being saved.
pub type Chosen = Arc<Mutex<BTreeSet<String>>>;
/// The result of the last reception of a bus.
pub type Last = Arc<Mutex<Option<LoraCapture>>>;

/// The program that reads a board.
#[derive(Clone, Debug)]
pub struct Reader {
    pub program: PathBuf,
    /// How long the board has to give its state. Opening the port can restart it.
    pub limit: Duration,
}

impl Default for Reader {
    fn default() -> Self {
        Self {
            program: "/usr/bin/interpres-lora-reader".into(),
            limit: Duration::from_secs(20),
        }
    }
}

/// # Errors
///
/// Explains what is not possible.
pub fn check(request: &LoraRequest) -> Result<(), String> {
    if !SECONDS.contains(&request.seconds) {
        return Err("A reception lasts from 1 second to 24 hours".into());
    }
    check_chosen(&request.saved)
}

/// # Errors
///
/// Fails if there are too many, or one of them could not be a node.
pub fn check_chosen(chosen: &[String]) -> Result<(), String> {
    if chosen.len() > MOST_CHOSEN {
        return Err(format!("At most {MOST_CHOSEN} nodes are saved at once"));
    }
    if chosen.iter().all(|node| lora::is_node(node)) {
        Ok(())
    } else {
        Err("A node is written as it is shown, such as !a1b2c3d4".into())
    }
}

/// Space that a reception needs at most.
#[must_use]
pub fn space(request: &LoraRequest) -> u64 {
    u64::from(request.seconds) * BYTES_PER_SECOND
}

fn not_started(reader: &Reader, error: &io::Error) -> ApiError {
    let program = reader.program.display();
    let mut result = if error.kind() == io::ErrorKind::NotFound {
        let message = format!("{program} is not installed");
        let action = "Install the package `interpres-lora-reader`.";
        ApiError::new(ErrorCode::Unsupported, message, action)
    } else {
        let message = format!("{program} did not start: {error}");
        ApiError::new(ErrorCode::Internal, message, "Check its installation.")
    };
    result.errno = error.raw_os_error();
    result
}

/// Explains the last line of the program.
fn ended(reason: &str) -> ApiError {
    let (code, message, action) = match reason {
        "disconnected" => (
            ErrorCode::Disconnected,
            "The board was disconnected".into(),
            "Connect it again and check the cable.",
        ),
        "restarted" => (
            ErrorCode::Disconnected,
            "The board restarted".into(),
            "Check its supply and start again. Interpres did not do it by itself.",
        ),
        "blocked" => (
            ErrorCode::Timeout,
            "The board does not take what is sent to it".into(),
            "Disconnect it, connect it again and try once more.",
        ),
        other => (
            ErrorCode::Internal,
            format!("The program that reads the board ended: {other}"),
            "Disconnect the board, connect it again and try once more.",
        ),
    };
    ApiError::new(code, message, action)
}

fn no_board() -> ApiError {
    ApiError::new(
        ErrorCode::NoResponse,
        "What is connected to this port did not answer as a Meshtastic board. It was asked for \
         its state, and the port was released",
        "Check that this is the port of the board, and that it has the Meshtastic firmware.",
    )
}

fn stopped() -> ApiError {
    ApiError::new(
        ErrorCode::Busy,
        "It was stopped before the board answered",
        "Start again when you want.",
    )
}

/// A board that answered, with the program that reads it.
pub struct Asked {
    pub board: LoraBoard,
    process: Option<Process>,
    output: ChildStdout,
    errors: ChildStderr,
    line: Vec<u8>,
    /// What arrived together with the state.
    waiting: Vec<Event>,
    /// Nobody else can open the port while this exists.
    _port: Lent,
}

impl Recorded for Asked {
    fn details(&self) -> Value {
        json!({ "board": self.board })
    }
}

impl Drop for Asked {
    fn drop(&mut self) {
        if let Some(process) = self.process.take() {
            process.end();
        }
    }
}

/// Opens the port, starts the program and waits for the state of the board, which is the
/// only thing that it is asked for.
///
/// # Errors
///
/// Fails if the port cannot be opened, the program is not installed or the board does not
/// answer.
pub fn ask(
    port: &mut Port,
    permit: &WritePermit,
    reader: &Reader,
    running: &Running<()>,
) -> io::Result<Asked> {
    // Before the port, since opening it can restart the board.
    if !reader.program.exists() {
        let missing = io::Error::from(io::ErrorKind::NotFound);
        return Err(io::Error::other(not_started(reader, &missing)));
    }
    let lent = port.open_to_lend(&SETTINGS, permit)?;
    let mut command = program::command(&reader.program);
    command.stdin(lent.input()?);
    let started = Process::start(command);
    let started = started.map_err(|error| io::Error::other(not_started(reader, &error)));
    let (process, output, errors) = started?;
    let mut asked = Asked {
        board: LoraBoard::default(),
        process: Some(process),
        output,
        errors,
        line: Vec::new(),
        waiting: Vec::new(),
        _port: lent,
    };
    let start = Instant::now();
    loop {
        if running.is_stopped() {
            return Err(io::Error::other(stopped()));
        }
        if start.elapsed() > reader.limit {
            return Err(io::Error::other(no_board()));
        }
        let mut events = asked.next().map_err(io::Error::other)?;
        let state = events
            .iter()
            .position(|event| matches!(event, Event::Message(message) if message.board.is_some()));
        let state = state.map(|place| events.remove(place));
        asked.waiting.append(&mut events);
        if let Some(Event::Message(message)) = state
            && let Some(board) = message.board
        {
            asked.board = board;
            return Ok(asked);
        }
    }
}

impl Asked {
    /// What arrived. An end goes after everything that came before it.
    fn next(&mut self) -> Result<Vec<Event>, ApiError> {
        if let Some(place) = self
            .waiting
            .iter()
            .position(|e| matches!(e, Event::Ended(_)))
        {
            if place > 0 {
                return Ok(self.waiting.drain(..place).collect());
            }
            if let Event::Ended(reason) = self.waiting.remove(0) {
                return Err(ended(&reason));
            }
        }
        if !self.waiting.is_empty() {
            return Ok(std::mem::take(&mut self.waiting));
        }
        let mut buffer = [0; 16 * 1024];
        let read = read_soon(&mut self.output, &mut buffer);
        let bytes = read.map_err(|error| ended(&error.to_string()))?;
        if bytes == Some(&[]) {
            return Err(ended(&self.last_words()));
        }
        self.line.extend_from_slice(bytes.unwrap_or_default());
        while let Some(end) = self.line.iter().position(|byte| *byte == b'\n') {
            let line: Vec<u8> = self.line.drain(..=end).collect();
            let event = lora::parse(&String::from_utf8_lossy(&line));
            // Its content is not repeated, since it could be of anybody.
            self.waiting.push(event.unwrap_or(Event::Damaged));
        }
        if self.line.len() > LONGEST {
            self.line.clear();
            self.waiting.push(Event::Damaged);
        }
        if self.waiting.is_empty() {
            return Ok(Vec::new());
        }
        self.next()
    }

    /// Why the program ended, if it did not say it as it should.
    fn last_words(&mut self) -> String {
        let mut text = Vec::new();
        let _ = (&mut self.errors).take(MAX_TEXT).read_to_end(&mut text);
        let text = String::from_utf8_lossy(&text);
        let last = text.lines().rfind(|line| !line.trim().is_empty());
        let last = last.unwrap_or("it said nothing").trim();
        last.chars().filter(|c| !c.is_control()).take(200).collect()
    }
}

#[derive(Debug, Default)]
struct Ending {
    not_chosen: u32,
    others: u32,
    damaged: u32,
    complete: bool,
    problem: Option<ApiError>,
}

/// A board that is being listened to.
pub struct Listening {
    asked: Asked,
    seconds: Duration,
    started: Instant,
    chosen: Chosen,
    ending: Arc<Mutex<Ending>>,
}

impl Listening {
    #[must_use]
    pub fn new(asked: Asked, seconds: u32, chosen: Chosen) -> Self {
        Self {
            asked,
            seconds: Duration::from_secs(seconds.into()),
            started: Instant::now(),
            chosen,
            ending: Arc::default(),
        }
    }

    /// Counts a message, and marks it if its node was chosen.
    fn count(&self, event: Event) -> Option<LoraMessage> {
        let mut ending = lock(&self.ending);
        let Event::Message(mut message) = event else {
            ending.damaged += 1;
            return None;
        };
        if let Some(reading) = &mut message.reading {
            reading.saved = lock(&self.chosen).contains(&reading.node);
            ending.not_chosen += u32::from(!reading.saved);
        } else if message.board.is_none() {
            ending.others += 1;
        }
        Some(*message)
    }
}

impl Feed for Listening {
    fn read(&mut self) -> io::Result<Batch> {
        if self.started.elapsed() >= self.seconds {
            lock(&self.ending).complete = true;
            return Err(io::Error::other("it lasted what was asked for"));
        }
        let events = self.asked.next().map_err(|error| {
            let message = error.message.clone();
            lock(&self.ending).problem = Some(error);
            io::Error::other(message)
        })?;
        let time_ns = now_ns();
        let messages = events.into_iter().filter_map(|event| self.count(event));
        let items = messages.map(|message| Item {
            time_ns,
            data: message.encode(),
        });
        Ok(Batch {
            items: items.collect(),
            ..Batch::default()
        })
    }
}

/// Writes the chosen nodes, and records the reception whatever happens.
pub struct Recording {
    file: fs::File,
    /// Bytes of its whole lines.
    length: u64,
    /// Missing once it was recorded.
    signal: Option<Signal>,
    operator: Operator,
    result: LoraCapture,
    chosen: Chosen,
    ending: Arc<Mutex<Ending>>,
    last: Last,
}

impl Recording {
    pub fn new(
        operator: Operator,
        (signal, file): (Signal, fs::File),
        request: LoraRequest,
        listening: &Listening,
        last: Last,
    ) -> Self {
        Self {
            file,
            length: 0,
            result: LoraCapture {
                session: signal.session.clone(),
                file: signal.name.clone(),
                board: listening.asked.board.clone(),
                request,
                ..LoraCapture::default()
            },
            signal: Some(signal),
            operator,
            chosen: Arc::clone(&listening.chosen),
            ending: Arc::clone(&listening.ending),
            last,
        }
    }

    fn write(&mut self, item: &Item) -> io::Result<()> {
        let message = LoraMessage::decode(&item.data).map_err(io::Error::other)?;
        if let Some(board) = &message.board {
            self.result.board.clone_from(board);
        }
        let Some(reading) = message.reading.as_ref().filter(|own| own.saved) else {
            return Ok(());
        };
        let mut line = Vec::new();
        lora::write(&mut line, item.time_ns, &message)?;
        self.file.write_all(&line)?;
        self.length += line.len() as u64;
        self.result.saved += 1;
        lora::summarize(&mut self.result.nodes, reading);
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
            result.damaged = ending.damaged;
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

/// What a session says of a reception. The nodes that nobody chose are only a number.
fn details(result: &LoraCapture, stopped: bool) -> Value {
    let nodes = result.nodes.iter().map(|own| {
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
        json!({
            "node": own.node,
            "name": (!own.name.is_empty()).then_some(&own.name),
            "messages": own.messages,
            "repeated": own.repeated,
            "values": values.collect::<Vec<_>>(),
        })
    });
    json!({
        "complete": result.complete,
        "stopped": stopped,
        "saved": result.saved,
        "not_chosen": result.not_chosen,
        "others": result.others,
        "damaged": result.damaged,
        "not_stored": result.not_stored,
        "sha256": result.sha256,
        "board": result.board,
        "nodes": nodes.collect::<Vec<_>>(),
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

    #[test]
    fn what_cannot_be_received_is_rejected() {
        let node = || "!a1b2c3d4".to_owned();
        let request = |seconds, saved| LoraRequest { seconds, saved };
        assert_eq!(check(&request(60, vec![node()])), Ok(()));
        for seconds in [0, 86_401] {
            let error = check(&request(seconds, vec![])).expect_err("it is rejected");
            assert!(error.contains("24 hours"));
        }
        for saved in [vec!["Roof".into()], vec![String::new()], vec![node(); 65]] {
            assert!(check(&request(60, saved)).is_err());
        }
    }
}
