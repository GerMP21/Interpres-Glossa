// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The `modbus` commands.

use std::{
    collections::HashMap,
    fmt::Write as _,
    fs::File,
    io::{BufRead as _, BufReader},
    path::{Path, PathBuf},
    time::Duration,
};

use clap::{Args, Subcommand, ValueEnum};
use interpres_client::{
    ApiError, Client, ErrorCode, LiveStream, ModbusData, ModbusRequest, ReceptionErrors,
    StreamRecord,
};
use interpres_decoders::modbus::{
    Data, Decoder, Event, Frame, Map, ReadFunction, ReadRequest, Value as Reading, exception_name,
    function_name,
};
use jiff::Timestamp;
use serde_json::{Value, json};
use tokio::time::timeout;

use crate::{
    agent::Agent,
    can::{ended, spaced},
    i2c::declare,
    modbus_tcp::{self, Tcp},
    output::{self, Report, hex},
    traffic::now_ns,
    uart::{Format, format, level, seconds, settings, until},
};

/// How often to look for devices that do not answer.
const CHECK: Duration = Duration::from_millis(100);
/// What arrived can take this time to reach this program.
const DELIVERY_NS: u64 = 300_000_000;

#[derive(Subcommand)]
pub enum Modbus {
    /// Listen to the devices of an RTU network, without sending anything.
    Sniff {
        /// Bus from `bridges`, such as `ftdi-0001/uart0`. With `--file`, the one to
        /// read if the session has several.
        #[arg(required_unless_present = "file")]
        bus: Option<String>,
        /// Speed, such as 9600.
        #[arg(short, long, required_unless_present = "file")]
        baud: Option<u32>,
        /// Data bits, parity (N, E or O) and stop bits.
        #[arg(short, long, default_value = "8N1", value_parser = format)]
        format: Format,
        /// Read the `transacciones.jsonl` of a session instead of a bus.
        #[arg(long, value_name = "FILE", conflicts_with_all = ["baud", "seconds"])]
        file: Option<PathBuf>,
        /// Seconds that a device has to answer.
        #[arg(long, value_name = "SECONDS", default_value = "1", value_parser = seconds)]
        wait: Duration,
        /// Stop after this many seconds. Without this, until Ctrl+C.
        #[arg(long, value_name = "SECONDS", value_parser = seconds)]
        seconds: Option<Duration>,
    },
    /// Read coils or registers from a device. This sends requests on the network.
    Read(ReadArguments),
    /// Use devices of the network, without an adapter.
    #[command(subcommand)]
    Tcp(Tcp),
}

#[derive(Args)]
pub struct ReadArguments {
    /// Bus from `bridges`, such as `ftdi-0001/uart0`.
    bus: String,
    /// What to read.
    #[arg(required_unless_present = "map", requires = "start")]
    table: Option<Table>,
    /// First address, with the number that travels on the network, from 0.
    start: Option<u16>,
    /// How many.
    #[arg(default_value = "1")]
    count: u16,
    /// Read the values of a file, with their names and units.
    #[arg(long, value_name = "FILE", conflicts_with_all = ["table", "start"])]
    map: Option<PathBuf>,
    /// Address of the device.
    #[arg(short, long, value_parser = clap::value_parser!(u8).range(1..=247))]
    device: u8,
    /// Speed, such as 9600.
    #[arg(short, long)]
    baud: u32,
    /// Data bits, parity (N, E or O) and stop bits.
    #[arg(short, long, default_value = "8N1", value_parser = format)]
    format: Format,
    /// Level of the lines: rs485, rs232, or 3.3 or 5 volts.
    #[arg(long, value_parser = level)]
    voltage: Option<u32>,
    /// Seconds to listen for another master before sending, from 10 to 600.
    #[arg(long, value_name = "SECONDS", default_value = "10",
          value_parser = clap::value_parser!(u32).range(10..=600))]
    listen: u32,
    /// Seconds that the device has to answer.
    #[arg(long, value_name = "SECONDS", default_value = "1", value_parser = seconds)]
    wait: Duration,
}

/// Only what can be read.
#[derive(Clone, Copy, Debug, ValueEnum)]
pub enum Table {
    Coils,
    Discrete,
    Holding,
    Input,
}

impl From<Table> for ReadFunction {
    fn from(table: Table) -> Self {
        match table {
            Table::Coils => Self::Coils,
            Table::Discrete => Self::DiscreteInputs,
            Table::Holding => Self::HoldingRegisters,
            Table::Input => Self::InputRegisters,
        }
    }
}

impl Modbus {
    pub fn needs_daemon(&self) -> bool {
        !matches!(self, Self::Sniff { file: Some(_), .. })
    }
}

pub fn wrong(message: String) -> ApiError {
    let action = "Nothing was sent. Correct it and try again.";
    ApiError::new(ErrorCode::Unsupported, message, action)
}

/// What to ask, from a map or from a table with its addresses.
pub fn questions(
    map: Option<&Path>,
    device: u8,
    table: Option<Table>,
    start: Option<u16>,
    count: u16,
) -> Result<(Option<Map>, Vec<ReadRequest>), ApiError> {
    let map = match map {
        Some(path) => {
            let text = std::fs::read_to_string(path).map_err(|error| error.to_string());
            let map = text.and_then(|text| Map::parse(&text));
            Some(map.map_err(|error| wrong(format!("{}: {error}", path.display())))?)
        }
        None => None,
    };
    let requests = match (&map, table, start) {
        (Some(map), ..) => map.requests(device),
        (None, Some(table), Some(start)) => {
            ReadRequest::new(device, table.into(), start, count).map(|request| vec![request])
        }
        _ => Err("Say what to read".into()),
    };
    Ok((map, requests.map_err(wrong)?))
}

pub fn asked(request: &ReadRequest, wait: Duration) -> ModbusRequest {
    ModbusRequest {
        device: request.device(),
        function: request.function().code(),
        start: request.start(),
        count: request.count(),
        wait_ms: u32::try_from(wait.as_millis()).unwrap_or(u32::MAX),
    }
}

pub fn answered(request: &ReadRequest, answer: ModbusData) -> Data {
    let start = request.start();
    if answer.bits.is_empty() {
        let values = answer.registers;
        Data::Registers { start, values }
    } else {
        let values = answer.bits;
        Data::Bits { start, values }
    }
}

async fn read(client: &Client, arguments: &ReadArguments, json: bool) -> Result<Report, ApiError> {
    let (map, requests) = questions(
        arguments.map.as_deref(),
        arguments.device,
        arguments.table,
        arguments.start,
        arguments.count,
    )?;
    let bus = &arguments.bus;
    client.acquire(bus).await?;
    let result: Result<(), ApiError> = async {
        declare(client, bus, arguments.voltage).await?;
        eprintln!(
            "Reading sends requests on the network, and two masters at once can stop the \
             equipment.\nListening first for {} s, without sending. A PLC that asks less often \
             would not be heard, so check that there is none.\nSome devices change when they are \
             read. Check the manual.",
            arguments.listen
        );
        let agent = Agent::start();
        let settings = settings(arguments.baud, arguments.format);
        client
            .modbus_start_reading(bus, &settings, arguments.listen)
            .await?;
        drop(agent);
        for request in &requests {
            let answer = client
                .modbus_read(bus, &asked(request, arguments.wait))
                .await?;
            let data = answered(request, answer);
            // Now, so that a later failure does not hide it.
            if !output::print_now(&shown(map.as_ref(), request, &data), json) {
                break;
            }
        }
        Ok(())
    }
    .await;
    // Also after a failure, so that the bus does not stay busy.
    let released = client.release(bus).await;
    result?;
    released.map(|()| Report::Nothing)
}

/// The values of one answer.
pub fn shown(map: Option<&Map>, request: &ReadRequest, data: &Data) -> Report {
    let mut json = data_json(data);
    json["device"] = request.device().into();
    json["function"] = request.function().code().into();
    let Some(map) = map else {
        let text = format!("{}\n", data_text(data));
        return Report::Live { json, text };
    };
    let mut text = String::new();
    let mut values = Vec::new();
    for definition in &map.values {
        let Some(value) = definition.value(request, data) else {
            continue;
        };
        let (name, unit) = (&definition.name, &definition.unit);
        let (number, words) = match &value {
            Reading::Bit(on) => (json!(on), if *on { "on" } else { "off" }.to_owned()),
            Reading::Number(number) => {
                let exact = number.parse::<f64>().ok();
                (
                    json!(exact),
                    format!("{number} {unit}").trim_end().to_owned(),
                )
            }
            Reading::NotANumber => (Value::Null, "the device did not send a number".into()),
        };
        // Writing to a `String` cannot fail.
        let _ = writeln!(text, "{name:<28}  {words}");
        values.push(json!({ "name": name, "value": number, "unit": unit }));
    }
    json["values"] = values.into();
    json["source"] = map.source.clone().into();
    Report::Live { json, text }
}

pub async fn execute(
    client: Option<&Client>,
    command: &Modbus,
    json: bool,
) -> Result<Report, ApiError> {
    if let (Modbus::Read(arguments), Some(client)) = (command, client) {
        return read(client, arguments, json).await;
    }
    if let (Modbus::Tcp(Tcp::Read(arguments)), Some(client)) = (command, client) {
        return modbus_tcp::read(client, arguments, json).await;
    }
    let Modbus::Sniff {
        bus,
        baud,
        format,
        file,
        wait,
        seconds,
    } = command
    else {
        unreachable!("reading always has a daemon");
    };
    let mut viewer = Viewer {
        decoder: Decoder::new(u64::try_from(wait.as_nanos()).unwrap_or(u64::MAX)),
        json,
        first_ns: None,
        errors: ReceptionErrors::default(),
        errors_available: false,
        frames: 0,
        silent: 0,
        lost: false,
        doubtful_until_ns: 0,
        open: true,
    };
    if let Some(file) = file {
        viewer.read(file, bus.as_deref()).map_err(|message| {
            let action = "Give the path of the `transacciones.jsonl` of a session.";
            let message = format!("{}: {message}", file.display());
            ApiError::new(ErrorCode::Internal, message, action)
        })?;
        return Ok(Report::Nothing);
    }
    let (Some(client), Some(bus), Some(baud)) = (client, bus, baud) else {
        let action = "Give a bus with its speed, or a recording.";
        return Err(ApiError::new(
            ErrorCode::Internal,
            "Nothing to read",
            action,
        ));
    };
    client.acquire(bus).await?;
    let result = async {
        let settings = settings(*baud, *format);
        let (port, mut stream) = client.modbus_monitor(bus, &settings).await?;
        viewer.errors_available = port.errors_available;
        eprintln!("Listening only. The port was opened without permission to send.");
        let result = until(*seconds, async || viewer.next(bus, &mut stream).await).await;
        viewer.end(now_ns());
        result
    }
    .await;
    // Also after a failure, so that the bus does not stay busy.
    let released = client.release(bus).await;
    result?;
    released.map(|()| Report::Nothing)
}

struct Viewer {
    decoder: Decoder,
    json: bool,
    first_ns: Option<u64>,
    /// The last totals of the driver.
    errors: ReceptionErrors,
    /// Whether a zero in them means that there were none.
    errors_available: bool,
    frames: u64,
    /// Requests that nobody answered.
    silent: u64,
    lost: bool,
    /// The daemon can tell a loss before the bytes that it read together with it.
    doubtful_until_ns: u64,
    /// Whether somebody reads the output.
    open: bool,
}

impl Viewer {
    /// Returns whether to continue.
    async fn next(&mut self, bus: &str, stream: &mut LiveStream) -> Result<bool, ApiError> {
        let Ok(record) = timeout(CHECK, stream.next()).await else {
            let events = self.decoder.advance(now_ns().saturating_sub(DELIVERY_NS));
            self.show(&events);
            return Ok(self.open);
        };
        match record? {
            // The same precision as a recording.
            Some(StreamRecord::Data { time_ns, data, .. }) => {
                self.bytes(time_ns / 1000 * 1000, &data);
                if time_ns <= self.doubtful_until_ns {
                    self.decoder.bytes_lost();
                }
            }
            Some(StreamRecord::Loss(_)) => {
                self.doubtful_until_ns = now_ns();
                self.bytes_lost();
            }
            Some(StreamRecord::Errors(errors)) => self.reception_errors(errors),
            Some(StreamRecord::End { reason }) => return Err(ended(bus, &reason)),
            Some(StreamRecord::Hello { .. }) => {}
            None => return Ok(false),
        }
        Ok(self.open)
    }

    fn bytes(&mut self, time_ns: u64, bytes: &[u8]) {
        self.first_ns.get_or_insert(time_ns);
        let events = self.decoder.add(time_ns, bytes);
        self.show(&events);
    }

    fn bytes_lost(&mut self) {
        self.lost = true;
        self.decoder.bytes_lost();
    }

    fn reception_errors(&mut self, errors: ReceptionErrors) {
        self.errors = errors;
        self.decoder.bytes_lost();
    }

    fn read(&mut self, path: &Path, bus: Option<&str>) -> Result<(), String> {
        let file = File::open(path).map_err(|error| error.to_string())?;
        let mut chosen = bus.map(str::to_owned);
        let mut end_ns = 0;
        let mut available = HashMap::new();
        for line in BufReader::new(file).lines() {
            let line = line.map_err(|error| error.to_string())?;
            // A crash can cut the last line.
            let Ok(line) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            let field = |name: &str| line[name].as_str().unwrap_or_default();
            let kind = field("type");
            let source = field(if kind == "loss" { "source" } else { "bus" });
            if kind == "data" && chosen.is_none() {
                chosen = Some(source.into());
            }
            // It comes before the data that chooses the bus.
            if let Some(state) = line["details"]["reception_errors"].as_str() {
                available.insert(source.to_owned(), state == "available");
            }
            if source.is_empty() || chosen.as_deref() != Some(source) {
                if kind == "data" && bus.is_none() {
                    return Err(format!(
                        "it has data of {source} and of others. Choose one, as in `modbus sniff \
                         {source} --file ...`"
                    ));
                }
                continue;
            }
            let time = |name: &str| {
                let time: Timestamp = field(name).parse().ok()?;
                u64::try_from(time.as_nanosecond()).ok()
            };
            match kind {
                "data" => {
                    let bytes = bytes(field("read")).ok_or("it has bytes that are not valid")?;
                    let time = time("received").ok_or("it has a time that is not valid")?;
                    self.bytes(time, &bytes);
                    end_ns = time;
                }
                "loss" => self.bytes_lost(),
                "reception_errors" => {
                    let errors = serde_json::from_value(line.clone());
                    self.reception_errors(errors.map_err(|error| error.to_string())?);
                }
                "operation" if field("operation").ends_with(".stop") => {
                    end_ns = time("time").unwrap_or(end_ns);
                }
                _ => {}
            }
        }
        if self.first_ns.is_none() {
            return Err("it has no data of a serial port".into());
        }
        self.errors_available = chosen.is_some_and(|bus| available.get(&bus) == Some(&true));
        self.end(end_ns);
        Ok(())
    }

    fn end(&mut self, time_ns: u64) {
        let events = self.decoder.advance(time_ns);
        self.show(&events);
        let (frames, invalid) = (self.frames, self.decoder.invalid());
        let counted = self.errors_available || self.errors != ReceptionErrors::default();
        let json = json!({ "summary": {
            "frames": frames,
            "invalid": invalid,
            "without_response": self.silent,
            "bytes_lost": self.lost,
            "reception_errors": counted.then_some(self.errors),
            "errors_available": self.errors_available,
        }});
        let mut text = format!(
            "\n{frames} frames, {invalid} groups of bytes without a valid frame, {} requests with \
             no response observed\n",
            self.silent
        );
        if self.lost {
            text.push_str("Some bytes were lost.\n");
        }
        if !self.errors_available {
            text.push_str("This bridge does not report reception errors, so there may be some.\n");
        }
        if self.first_ns.is_none() {
            text.push_str("Nothing arrived. Check the wiring and that the equipment is on.\n");
        } else if frames == 0 {
            text.push_str("The speed, the format or the polarity of A and B is probably wrong.\n");
        }
        self.print(json, text);
    }

    fn print(&mut self, json: Value, text: String) {
        self.open &= output::print_now(&Report::Live { json, text }, self.json);
    }

    fn show(&mut self, events: &[Event]) {
        for event in events {
            match event {
                Event::Invalid { .. } => {}
                Event::NoResponse { .. } => self.silent += 1,
                _ => self.frames += 1,
            }
            let (json, text) = describe(event);
            let since = event_time(event).saturating_sub(self.first_ns.unwrap_or_default()) / 1000;
            let (whole, part) = (since / 1_000_000, since % 1_000_000);
            self.print(json, format!("{whole:>5}.{part:06}  {text}\n"));
        }
    }
}

fn event_time(event: &Event) -> u64 {
    match event {
        Event::Request(frame)
        | Event::Ambiguous(frame)
        | Event::Response { frame, .. }
        | Event::Exception { frame, .. }
        | Event::NoResponse { request: frame, .. } => frame.time_ns,
        Event::Invalid { time_ns, .. } => *time_ns,
    }
}

fn bytes(text: &str) -> Option<Vec<u8>> {
    if !text.is_ascii() || !text.len().is_multiple_of(2) {
        return None;
    }
    let byte = |at| u8::from_str_radix(&text[at..at + 2], 16).ok();
    (0..text.len()).step_by(2).map(byte).collect()
}

/// `100` or `100 to 103`.
fn range(start: u16, count: usize) -> String {
    match count {
        0 | 1 => start.to_string(),
        _ => format!("{start} to {}", usize::from(start) + count - 1),
    }
}

fn question(frame: &Frame) -> String {
    let name = function_name(frame.function());
    match frame.range() {
        Some((start, count)) => format!("{name} {}", range(start, count.into())),
        None => format!("{name} (function {})", frame.function()),
    }
}

pub fn data_text(data: &Data) -> String {
    match data {
        Data::Registers { start, values } => {
            let shown: Vec<_> = values.iter().map(u16::to_string).collect();
            format!("{} = {}", range(*start, values.len()), shown.join(" "))
        }
        Data::Bits { start, values } => {
            let shown: Vec<_> = values
                .iter()
                .map(|on| if *on { "1" } else { "0" })
                .collect();
            format!("{} = {}", range(*start, values.len()), shown.join(" "))
        }
        Data::Written { start, count } => format!("wrote {}", range(*start, (*count).into())),
        Data::Other => "accepted".into(),
    }
}

pub fn data_json(data: &Data) -> Value {
    match data {
        Data::Registers { start, values } => json!({ "start": start, "registers": values }),
        Data::Bits { start, values } => json!({ "start": start, "bits": values }),
        Data::Written { start, count } => json!({ "start": start, "written": count }),
        Data::Other => json!({}),
    }
}

fn describe(event: &Event) -> (Value, String) {
    let of = |frame: &Frame, kind: &str| {
        json!({
            "time_us": frame.time_ns / 1000,
            "type": kind,
            "device": frame.address(),
            "function": frame.function(),
            "bytes": hex(&frame.bytes),
        })
    };
    let to = |frame: &Frame| match frame.address() {
        0 => "everybody ".into(),
        device => format!("device {device:<3}"),
    };
    let mut text = String::new();
    // Writing to a `String` cannot fail.
    let json = match event {
        Event::Request(frame) => {
            let mut json = of(frame, "request");
            if let Some((start, count)) = frame.range() {
                json["start"] = start.into();
                json["count"] = count.into();
            }
            let _ = write!(text, "{}  asked: {}", to(frame), question(frame));
            json
        }
        Event::Response { frame, data } => {
            let mut json = of(frame, "response");
            let shown = if let Some(data) = data {
                json["data"] = data_json(data);
                data_text(data)
            } else {
                let content = spaced(frame.content());
                let name = function_name(frame.function());
                format!("answers to {name}, but the request was not heard: {content}")
            };
            let _ = write!(text, "{}  {shown}", to(frame));
            json
        }
        Event::Exception { frame, code } => {
            let mut json = of(frame, "exception");
            json["code"] = (*code).into();
            json["meaning"] = exception_name(*code).into();
            let _ = write!(
                text,
                "{}  refused to {}: {} (exception {code})",
                to(frame),
                function_name(frame.function()),
                exception_name(*code)
            );
            json
        }
        Event::Ambiguous(frame) => {
            let content = spaced(&frame.bytes);
            let _ = write!(
                text,
                "ambiguous: {content}  It can be a request or a response."
            );
            of(frame, "ambiguous")
        }
        Event::Invalid { time_ns, bytes } => {
            let _ = write!(text, "invalid: {}", spaced(bytes));
            json!({ "time_us": time_ns / 1000, "type": "invalid", "bytes": hex(bytes) })
        }
        Event::NoResponse { request, doubtful } => {
            let mut json = of(request, "no_response");
            json["doubtful"] = (*doubtful).into();
            let note = if *doubtful {
                ". Something wrong was heard meanwhile, which could be the response"
            } else {
                ""
            };
            let _ = write!(
                text,
                "{}  no response observed to: {}{note}",
                to(request),
                question(request)
            );
            json
        }
    };
    (json, text)
}
