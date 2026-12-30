// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Turns an exported session into a report for a client: one HTML file that needs
//! nothing else. It says what was recorded, without conclusions of its own.
//!
//! Everything in a session can come from hostile equipment, so nothing reaches the
//! file without `escape`.

mod loops;

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
    io,
    path::Path,
};

use interpres_decoders::{
    modbus::{crc, take_tcp},
    profiles::{self, PROFILES, Profile, Quantity, Reading, Recognition, Settings, Step, Values},
};
use jiff::Timestamp;
use serde_json::Value;

use crate::{
    chip_notices, chip_words,
    lora::{node_text, radio_text},
    onewire::celsius,
    package::{self, Contents},
    pwm::signal_text,
    quantity_note,
    sensors::{key_text, value_text},
    session::{Line, Metadata, Outcome, Record, Request, Status, UsedBridge, is_request},
    spectrum::megahertz,
};
use interpres_client::{
    AdcReading, LoraBoard, LoraTransmission, RS232_MV, RS485_MV, SensorKey, SensorValue,
    SessionState,
};

/// Most rows of each table. The package has everything.
const ROWS: usize = 300;
/// Most bytes of the text of each serial port.
const TEXT: usize = 4000;
/// Most bytes of a record.
const BYTES: usize = 48;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Language {
    #[default]
    English,
    Spanish,
}

impl Language {
    pub(crate) fn pick(self, english: &'static str, spanish: &'static str) -> &'static str {
        match self {
            Self::English => english,
            Self::Spanish => spanish,
        }
    }
}

/// A part that the technician can leave out. The report says so. Failures and
/// missing data are always in it.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Section {
    Configuration,
    Measurements,
    Received,
    Writes,
    Records,
}

impl Section {
    pub const ALL: [Self; 5] = [
        Self::Configuration,
        Self::Measurements,
        Self::Received,
        Self::Writes,
        Self::Records,
    ];

    /// Name for commands.
    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            Self::Configuration => "configuration",
            Self::Measurements => "measurements",
            Self::Received => "received",
            Self::Writes => "writes",
            Self::Records => "records",
        }
    }

    fn title(self, language: Language) -> &'static str {
        match self {
            Self::Configuration => language.pick("Configuration", "Configuración"),
            Self::Measurements => language.pick("Measured values", "Valores medidos"),
            Self::Received => language.pick("Received text", "Texto recibido"),
            Self::Writes => language.pick("Writes", "Escrituras"),
            Self::Records => language.pick("Records", "Registros"),
        }
    }
}

/// What the technician adds.
#[derive(Clone, Debug, Default)]
pub struct Options {
    pub language: Language,
    pub technician: String,
    pub client: String,
    pub equipment: String,
    /// `#12` leads to that record.
    pub comments: String,
    pub excluded: BTreeSet<Section>,
}

/// Writes the report of an exported session.
///
/// # Errors
///
/// Fails if the package cannot be read or was altered.
pub fn generate(package: &Path, options: &Options) -> io::Result<String> {
    let mut data = Collected::new(&options.comments);
    let contents = package::read(package, |line| data.add(line))?;
    data.finish_loops();
    let now = jiff::ZonedDateTime::now().strftime("%Y-%m-%d").to_string();
    Ok(Writer {
        options,
        data: &data,
        contents: &contents,
    }
    .document(&now))
}

struct Measurement {
    name: String,
    value: String,
    bus: String,
    note: &'static str,
    /// What it is, if a chip gave it.
    quantity: Option<(&'static Profile, Quantity)>,
    /// Records that it comes from. The last one is the measurement.
    records: Vec<u64>,
}

/// Rows with a limit, and how many there were.
struct Rows<T> {
    kept: Vec<T>,
    total: usize,
}

impl<T> Default for Rows<T> {
    fn default() -> Self {
        Self {
            kept: Vec::new(),
            total: 0,
        }
    }
}

impl<T> Rows<T> {
    fn push(&mut self, row: T) -> bool {
        self.total += 1;
        let fits = self.kept.len() < ROWS;
        if fits {
            self.kept.push(row);
        }
        fits
    }
}

/// Blocks of a known chip that were read, with their records.
#[derive(Default)]
struct Chip {
    profile: Option<&'static Profile>,
    settings: Settings,
    /// By register, or without one.
    blocks: BTreeMap<Option<u8>, (Line, Vec<u8>)>,
}

/// What the report needs from the records, whatever their number.
#[derive(Default)]
struct Collected {
    total: u64,
    operations: BTreeMap<String, u64>,
    bridges: BTreeSet<String>,
    buses: BTreeSet<String>,
    unknown: u64,
    failed: u64,
    failures: Rows<u64>,
    losses: Rows<(u64, String)>,
    reception_errors: Rows<u64>,
    /// Serial ports whose driver does not count them.
    uncounted: BTreeSet<String>,
    overcurrents: Rows<(u64, String)>,
    writes: Rows<u64>,
    /// Files with the content of a memory, and how each copy ended.
    memories: Rows<(u64, String, Value)>,
    /// Files with the samples of an analyzer, and how each capture ended.
    captures: Rows<(u64, String, Value)>,
    /// The same, of Bluetooth.
    traffic: Rows<(u64, String, Value)>,
    /// With what was asked for and what was found.
    spectra: Rows<(u64, Value, Value)>,
    /// The same, of radio sensors.
    sensors: Rows<(u64, Value, Value)>,
    /// The same, of LoRa nodes.
    nodes: Rows<(u64, Value, Value)>,
    /// The same, of the edges of some lines.
    edges: Rows<(u64, Value, Value)>,
    /// Requests that only read, but were transmitted.
    requests: u64,
    configuration: BTreeSet<(String, String, String)>,
    measurements: Rows<Measurement>,
    /// Start of what each port received, its size and its first record.
    received: BTreeMap<String, (Vec<u8>, usize, u64)>,
    chips: BTreeMap<(String, u16), Chip>,
    loops: loops::Loops,
    /// What to know about the values of each chip.
    chip_values: Vec<(String, &'static Profile, Settings, Values)>,
    /// Records that something refers to.
    shown: BTreeMap<u64, Line>,
    mentioned: BTreeSet<u64>,
}

impl Collected {
    fn new(comments: &str) -> Self {
        Self {
            mentioned: mentions(comments).map(|(_, _, seq)| seq).collect(),
            ..Self::default()
        }
    }

    fn add(&mut self, line: Line) {
        self.total += 1;
        let seq = line.seq;
        let mut shown = self.mentioned.contains(&seq);
        match &line.record {
            Record::Intent(request) => self.uses(&request.bus, &request.bridge),
            Record::Operation {
                intent,
                request,
                outcome,
            } => {
                self.uses(&request.bus, &request.bridge);
                *self
                    .operations
                    .entry(request.operation.clone())
                    .or_default() += 1;
                if outcome.result == Status::Ok {
                    self.loops.add(seq, request);
                } else {
                    self.loops.failed(seq, request);
                }
                match outcome.result {
                    Status::Ok => {
                        for measurement in self.measure(&line, request, outcome) {
                            let records = measurement.records.clone();
                            if self.measurements.push(measurement) {
                                shown |= records.contains(&seq);
                            }
                        }
                    }
                    Status::Error => {
                        self.failed += 1;
                        shown |= self.failures.push(seq);
                    }
                    Status::Unknown => {
                        self.unknown += 1;
                        shown |= self.failures.push(seq);
                    }
                }
                if outcome.details["reception_errors"] == "unavailable"
                    && self.uncounted.len() < ROWS
                {
                    self.uncounted.insert(request.bus.clone());
                }
                if request.operation == "flash.dump" {
                    let file = plain(&request.parameters["file"]);
                    shown |= self.memories.push((seq, file, outcome.details.clone()));
                }
                // Without samples there is no file.
                if request.operation == "logic.capture" && outcome.details["samples"] != 0 {
                    let file = plain(&request.parameters["file"]);
                    shown |= self.captures.push((seq, file, outcome.details.clone()));
                }
                if request.operation == "ble.capture" && outcome.details["packets"] != 0 {
                    let file = plain(&request.parameters["file"]);
                    let device = plain(&request.parameters["device"]);
                    let entry = (seq, format!("{file} · {device}"), outcome.details.clone());
                    shown |= self.traffic.push(entry);
                }
                if request.operation == "radio.spectrum" && outcome.details["sweeps"] != 0 {
                    let entry = (seq, request.parameters.clone(), outcome.details.clone());
                    shown |= self.spectra.push(entry);
                }
                if request.operation == "radio.sensors" {
                    let entry = (seq, request.parameters.clone(), outcome.details.clone());
                    shown |= self.sensors.push(entry);
                }
                if request.operation == "lora.sensors" {
                    let entry = (seq, request.parameters.clone(), outcome.details.clone());
                    shown |= self.nodes.push(entry);
                }
                if request.operation == "gpio.edges" {
                    let entry = (seq, request.parameters.clone(), outcome.details.clone());
                    shown |= self.edges.push(entry);
                }
                if is_request(&request.operation) {
                    self.requests += 1;
                } else if intent.is_some() {
                    shown |= self.writes.push(seq);
                }
                self.configure(request);
            }
            Record::Data {
                bus, from, read, ..
            } => {
                self.uses(bus, bus.split('/').next().unwrap_or_default());
                let source = sender(bus, from.as_deref());
                let bytes = unhex(read);
                let entry = self.received.entry(source).or_insert((Vec::new(), 0, seq));
                entry.1 += bytes.len();
                let room = TEXT.saturating_sub(entry.0.len());
                entry.0.extend(bytes.iter().take(room));
            }
            Record::ReceptionErrors { .. } => shown |= self.reception_errors.push(seq),
            Record::Overcurrent { port, .. } => {
                shown |= self.overcurrents.push((seq, port.clone()));
            }
            Record::Loss { reason, .. } => shown |= self.losses.push((seq, reason.clone())),
        }
        if shown {
            self.shown.insert(seq, line);
        }
    }

    fn uses(&mut self, bus: &str, bridge: &str) {
        for (known, new) in [(&mut self.buses, bus), (&mut self.bridges, bridge)] {
            if !new.is_empty() && !known.contains(new) {
                known.insert(new.into());
            }
        }
    }

    fn configure(&mut self, request: &Request) {
        let settings = match &request.parameters {
            Value::Object(settings) if request.operation.ends_with(".monitor") => settings
                .iter()
                .map(|(name, value)| format!("{name} = {}", plain(value)))
                .collect::<Vec<_>>()
                .join(", "),
            _ => String::new(),
        };
        for (what, value) in [
            (request.operation.clone(), settings),
            (
                String::new(),
                request.voltage_mv.map(level).unwrap_or_default(),
            ),
        ] {
            if !value.is_empty() && self.configuration.len() < ROWS {
                self.configuration
                    .insert((request.bus.clone(), what, value));
            }
        }
    }

    /// The values with a meaning that an operation gave.
    fn measure(&mut self, line: &Line, request: &Request, outcome: &Outcome) -> Vec<Measurement> {
        let one = |name: String, value: String, note| Measurement {
            name,
            value,
            bus: request.bus.clone(),
            note,
            quantity: None,
            records: vec![line.seq],
        };
        match request.operation.as_str() {
            "adc.read" => {
                let reading = serde_json::from_value::<AdcReading>(outcome.details.clone());
                let Ok(reading) = reading else {
                    return Vec::new();
                };
                self.loops.channel(line, request, &reading);
                let name = format!("ADC {}", reading.channel);
                let value = if reading.scale_known {
                    format!("{:.3} V", reading.millivolts / 1000.0)
                } else {
                    format!("{} / {}", reading.raw, reading.max_raw)
                };
                let note = if reading.saturated { "saturated" } else { "" };
                vec![one(name, value, note)]
            }
            "onewire.measure" => {
                let details = &outcome.details;
                let value = details.get("celsius").and_then(Value::as_f64);
                let bits = details.get("resolution_bits").and_then(Value::as_u64);
                let (Some(value), Some(bits)) = (value, bits) else {
                    return Vec::new();
                };
                let initial = details.get("may_be_initial").and_then(Value::as_bool);
                let note = if initial == Some(true) { "initial" } else { "" };
                let number = request.parameters["number"].as_str().unwrap_or_default();
                let bits = u8::try_from(bits).unwrap_or(u8::MAX);
                vec![one(format!("DS18B20 {number}"), celsius(value, bits), note)]
            }
            "gpio.get" => {
                let line = outcome.details.get("line").and_then(Value::as_u64);
                let high = outcome.details.get("high").and_then(Value::as_bool);
                match (line, high) {
                    (Some(line), Some(high)) => {
                        let value = u8::from(high).to_string();
                        vec![one(format!("GPIO {line}"), value, "")]
                    }
                    _ => Vec::new(),
                }
            }
            "modbus.read" => {
                let values = modbus_values(request, outcome);
                let device = request.address.unwrap_or_default();
                values
                    .into_iter()
                    .map(|(name, value)| one(format!("Modbus {device} · {name}"), value, "raw"))
                    .collect()
            }
            "i2c.chip" => {
                self.choose(request);
                Vec::new()
            }
            "i2c.read" => self.chip(line, request, outcome),
            _ => Vec::new(),
        }
    }

    /// The user said which chip it is. One with an identifier says it by itself.
    fn choose(&mut self, request: &Request) {
        let Some(address) = request.address else {
            return;
        };
        let place = (request.bus.clone(), address);
        self.chips.remove(&place);
        let name = request.parameters["chip"].as_str().unwrap_or_default();
        let given = request.parameters["settings"].as_object();
        let given = given.into_iter().flatten();
        let given: Vec<_> = given
            .filter_map(|(name, value)| Some((name.as_str(), value.as_str()?)))
            .collect();
        if let Some(profile) = profiles::find(name)
            && profile.unconfirmed().is_some()
            && let Ok(settings) = profile.settings(&given)
        {
            let chip = Chip {
                profile: Some(profile),
                settings,
                ..Chip::default()
            };
            self.chips.insert(place, chip);
        }
    }

    /// Calculates the values of a known chip once all its blocks were read.
    fn chip(&mut self, line: &Line, request: &Request, outcome: &Outcome) -> Vec<Measurement> {
        let register = match unhex(&request.written)[..] {
            [] => None,
            [register] => Some(register),
            _ => return Vec::new(),
        };
        let Some(address) = request.address else {
            return Vec::new();
        };
        let read = unhex(&outcome.read);
        let chip = self.chips.entry((request.bus.clone(), address));
        let chip = chip.or_default();
        let identified = PROFILES.into_iter().find(|profile| {
            let Recognition::Identifier(identity) = &profile.recognition else {
                return false;
            };
            Some(identity.register) == register && read == [identity.value]
        });
        if identified.is_some() {
            *chip = Chip {
                profile: identified,
                ..Chip::default()
            };
            return Vec::new();
        }
        let Some(profile) = chip.profile else {
            return Vec::new();
        };
        let steps = (profile.steps)(&chip.settings);
        let blocks: Vec<_> = steps.iter().filter_map(Step::block).collect();
        let known = |(_, own, length): &(_, Option<u8>, u8)| {
            *own == register && usize::from(*length) == read.len()
        };
        if !blocks.iter().any(known) {
            return Vec::new();
        }
        // The status of some chips is asked for several times. The last one counts.
        chip.blocks.insert(register, (line.clone(), read));
        if chip.blocks.len() < blocks.len() {
            return Vec::new();
        }
        let read = std::mem::take(&mut chip.blocks);
        let settings = chip.settings.clone();
        // The next bytes can be of another chip, if nobody says that they are not.
        if profile.unconfirmed().is_some() {
            chip.profile = None;
        }
        let bytes: Vec<_> = blocks
            .iter()
            .map(|(_, own, _)| read[own].1.clone())
            .collect();
        let mut records: Vec<_> = read.values().map(|(line, _)| line.seq).collect();
        records.sort_unstable();
        let values = profile.values(&bytes, &settings);
        let kept = self.measurements.kept.len() < ROWS;
        if kept {
            let lines = read.into_values().map(|(line, _)| (line.seq, line));
            self.shown.extend(lines);
        }
        let Ok(values) = values else {
            return vec![Measurement {
                name: profile.title.into(),
                value: "—".into(),
                bus: format!("{} 0x{address:02X}", request.bus),
                note: "rejected",
                quantity: None,
                records,
            }];
        };
        if profile.name == "ads1115" {
            self.loops.ads1115(line, request, &settings, &values);
        }
        if kept {
            let place = format!("{} · {} 0x{address:02X}", profile.title, request.bus);
            self.chip_values
                .push((place, profile, settings, values.clone()));
        }
        let quantities = values.quantities.into_iter();
        quantities
            .filter(|own| own.reading != Reading::Missing || own.mark.is_some())
            .map(|quantity| Measurement {
                name: format!("{} · {}", profile.title, quantity.name),
                value: quantity.value().map_or("—".into(), |value| {
                    format!("{value} {}", quantity.unit).trim_end().into()
                }),
                bus: format!("{} 0x{address:02X}", request.bus),
                note: "",
                quantity: Some((profile, quantity)),
                records: records.clone(),
            })
            .collect()
    }
}

/// What each Modbus function reads.
const KINDS: [&str; 4] = [
    "coil",
    "discrete input",
    "holding register",
    "input register",
];

/// The function and what follows, if the answer is whole and of the same device.
fn modbus_content(request: &Request, answer: &[u8]) -> Option<Vec<u8>> {
    if request.parameters.get("transport").and_then(Value::as_str) == Some("tcp") {
        let message = take_tcp(&mut answer.to_vec()).ok()??;
        let same = message.bytes() == answer
            && unhex(&request.written).starts_with(&message.transaction.to_be_bytes())
            && request.address == Some(message.unit.into());
        return same.then_some(message.content);
    }
    let (content, end) = answer.split_last_chunk::<2>()?;
    (crc(content) == *end).then(|| content.get(1..).unwrap_or_default().to_vec())
}

/// The registers or bits of a Modbus answer, only if it is whole and correct.
fn modbus_values(request: &Request, outcome: &Outcome) -> Vec<(String, String)> {
    let number = |name| request.parameters.get(name).and_then(Value::as_u64);
    let (Some(start), Some(count), Some(content)) = (
        number("start"),
        number("count"),
        modbus_content(request, &unhex(&outcome.read)),
    ) else {
        return Vec::new();
    };
    let [function @ 1..=4, length, data @ ..] = &*content else {
        return Vec::new();
    };
    if usize::from(*length) != data.len() || number("function") != Some((*function).into()) {
        return Vec::new();
    }
    match function {
        1 | 2 => (start..start + count)
            .zip(
                data.iter()
                    .flat_map(|byte| (0..8).map(move |bit| byte >> bit & 1)),
            )
            .map(|(at, bit)| {
                (
                    format!("{} {at}", KINDS[usize::from(*function - 1)]),
                    bit.to_string(),
                )
            })
            .collect(),
        _ => (start..start + count)
            .zip(data.as_chunks::<2>().0)
            .map(|(at, bytes)| {
                (
                    format!("{} {at}", KINDS[usize::from(*function - 1)]),
                    u16::from_be_bytes(*bytes).to_string(),
                )
            })
            .collect(),
    }
}

/// Each `#12` in a text: where it starts, where it ends and its number.
fn mentions(text: &str) -> impl Iterator<Item = (usize, usize, u64)> {
    text.match_indices('#').filter_map(move |(at, _)| {
        let digits = text[at + 1..]
            .bytes()
            .take_while(u8::is_ascii_digit)
            .count();
        let end = at + 1 + digits;
        Some((at, end, text[at + 1..end].parse().ok()?))
    })
}

fn unhex(text: &str) -> Vec<u8> {
    let digit = |byte: u8| char::from(byte).to_digit(16);
    let pair = |pair: &[u8; 2]| Some((digit(pair[0])? * 16 + digit(pair[1])?) as u8);
    text.as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .map_while(pair)
        .collect()
}

fn plain(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

fn level(millivolts: u32) -> String {
    match millivolts {
        RS232_MV => "RS-232".into(),
        RS485_MV => "RS-485".into(),
        millivolts => format!("{}\u{a0}V", f64::from(millivolts) / 1000.0),
    }
}

/// Text that a browser cannot take for anything else, not even for an order to
/// change the direction of the line.
fn escape(text: &str) -> String {
    let mut safe = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => safe.push_str("&amp;"),
            '<' => safe.push_str("&lt;"),
            '>' => safe.push_str("&gt;"),
            '"' => safe.push_str("&quot;"),
            '\'' => safe.push_str("&#39;"),
            '\n' => safe.push('\n'),
            '\u{0}'..='\u{1f}' => {
                safe.extend(char::from_u32(0x2400 + u32::from(character)));
            }
            '\u{7f}'..='\u{9f}'
            | '\u{200b}'..='\u{200f}'
            | '\u{2028}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}'
            | '\u{feff}' => {
                let _ = write!(safe, "\\u{{{:x}}}", u32::from(character));
            }
            _ => safe.push(character),
        }
    }
    safe
}

/// The text of a serial port. Bytes that are not text are written as `\xff`.
fn text_of(bytes: &[u8]) -> String {
    let mut text = String::new();
    for chunk in bytes.utf8_chunks() {
        text.push_str(chunk.valid());
        for byte in chunk.invalid() {
            let _ = write!(text, "\\x{byte:02x}");
        }
    }
    text.replace("\r\n", "\n")
}

fn hexadecimal(text: &str) -> String {
    let bytes = unhex(text);
    let shown: Vec<_> = bytes
        .iter()
        .take(BYTES)
        .map(|byte| format!("{byte:02X}"))
        .collect();
    let mut result = shown.join(" ");
    if bytes.len() > BYTES {
        let _ = write!(result, " … ({} bytes)", bytes.len());
    }
    result
}

struct Writer<'a> {
    options: &'a Options,
    data: &'a Collected,
    contents: &'a Contents,
}

impl Writer<'_> {
    fn t(&self, english: &'static str, spanish: &'static str) -> &'static str {
        self.options.language.pick(english, spanish)
    }

    fn has(&self, section: Section) -> bool {
        !self.options.excluded.contains(&section)
    }

    fn document(&self, today: &str) -> String {
        let title = self.t("Diagnostic report", "Informe de diagnóstico");
        let mut html = format!(
            "<!DOCTYPE html>\n<html lang=\"{}\">\n<head>\n<meta charset=\"utf-8\">\n<meta \
             http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src \
             'unsafe-inline'\">\n<meta name=\"viewport\" content=\"width=device-width\">\n\
             <title>{title} {}</title>\n<style>\n{}</style>\n</head>\n<body>\n<h1>{title}</h1>\n",
            self.t("en", "es"),
            escape(&self.contents.metadata.id),
            include_str!("report.css")
        );
        self.people(&mut html, today);
        self.summary(&mut html);
        self.problems(&mut html);
        self.comments(&mut html);
        for section in Section::ALL {
            if !self.has(section) {
                continue;
            }
            let mut content = String::new();
            match section {
                Section::Configuration => self.configuration(&mut content),
                Section::Measurements => self.measurements(&mut content),
                Section::Received => self.received(&mut content),
                Section::Writes => self.writes(&mut content),
                Section::Records => self.records(&mut content),
            }
            if !content.is_empty() {
                let title = section.title(self.options.language);
                let _ = write!(html, "<h2>{title}</h2>\n{content}");
            }
        }
        self.integrity(&mut html);
        html.push_str("</body>\n</html>\n");
        html
    }

    fn facts(&self, html: &mut String, facts: &[(&str, String)]) {
        html.push_str("<table class=\"facts\">\n");
        for (name, value) in facts.iter().filter(|(_, value)| !value.trim().is_empty()) {
            let value = escape(value);
            let _ = writeln!(
                html,
                "<tr><th scope=\"row\">{name}</th><td>{value}</td></tr>"
            );
        }
        html.push_str("</table>\n");
    }

    fn head(&self, html: &mut String, titles: &[&str]) {
        html.push_str("<table>\n<thead><tr>");
        for title in titles {
            let _ = write!(html, "<th scope=\"col\">{title}</th>");
        }
        html.push_str("</tr></thead>\n");
    }

    fn people(&self, html: &mut String, today: &str) {
        let options = self.options;
        self.facts(
            html,
            &[
                (self.t("Client", "Cliente"), options.client.clone()),
                (self.t("Equipment", "Equipo"), options.equipment.clone()),
                (self.t("Technician", "Técnico"), options.technician.clone()),
                (
                    self.t("Date of the report", "Fecha del informe"),
                    today.into(),
                ),
            ],
        );
    }

    fn summary(&self, html: &mut String) {
        let (metadata, data) = (&self.contents.metadata, self.data);
        let _ = writeln!(html, "<h2>{}</h2>", self.t("Summary", "Resumen"));
        let list = |set: &BTreeSet<String>| match set.len() {
            0 => self.t("None", "Ninguno").to_owned(),
            _ => set.iter().cloned().collect::<Vec<_>>().join(", "),
        };
        let kinds = data
            .operations
            .iter()
            .map(|(name, count)| format!("{name} × {count}"));
        let kinds = kinds.collect::<Vec<_>>().join(", ");
        let operations: u64 = data.operations.values().sum();
        let mut facts = vec![
            (self.t("Session", "Sesión"), self.session_name()),
            (self.t("Start", "Inicio"), readable(&metadata.started)),
            (
                self.t("End", "Fin"),
                metadata.ended.as_deref().map(readable).unwrap_or_default(),
            ),
            (self.t("Duration", "Duración"), self.duration()),
            (
                self.t("Time zone", "Zona horaria"),
                metadata.time_zone.clone(),
            ),
            (
                self.t("Bridges", "Puentes"),
                if metadata.describes_equipment() {
                    self.bridges(metadata)
                } else {
                    list(&data.bridges)
                },
            ),
            (self.t("Buses", "Buses"), list(&data.buses)),
            (
                self.t("Operations", "Operaciones"),
                if kinds.is_empty() {
                    "0".into()
                } else {
                    format!("{operations} ({kinds})")
                },
            ),
            (
                self.t("Writes", "Escrituras"),
                data.writes.total.to_string(),
            ),
            (
                self.t("Read requests sent", "Pedidos de lectura enviados"),
                match data.requests {
                    0 => String::new(),
                    count => count.to_string(),
                },
            ),
            (self.t("Failed", "Con falla"), data.failed.to_string()),
            (
                self.t("Result unknown", "Con resultado desconocido"),
                data.unknown.to_string(),
            ),
            (self.t("Losses", "Pérdidas"), data.losses.total.to_string()),
        ];
        for (name, frames) in &self.contents.frames {
            facts.push((
                self.t("CAN frames", "Tramas CAN"),
                format!("{} · {frames}", name.trim_end_matches(".log")),
            ));
        }
        for (_, file, details) in &data.memories.kept {
            facts.push((
                self.t("Memory copy", "Copia de memoria"),
                format!("{file} · {}", self.memory(details)),
            ));
        }
        for (_, file, details) in &data.captures.kept {
            let state = match details["complete"].as_bool() {
                Some(true) => self.t("complete", "completa"),
                _ => self.t("INCOMPLETE", "INCOMPLETA"),
            };
            let samples = plain(&details["samples"]);
            let unit = self.t("samples", "muestras");
            let hash = plain(&details["sha256"]);
            facts.push((
                self.t("Signal capture", "Captura de señales"),
                format!("{file} · {state} · {samples} {unit} · SHA-256 {hash}"),
            ));
        }
        for (_, file, details) in &data.traffic.kept {
            let count = |name: &str| plain(&details[name]);
            facts.push((
                self.t("Bluetooth traffic", "Tráfico Bluetooth"),
                format!(
                    "{file} · {} {} · {} {} · SHA-256 {}",
                    count("packets"),
                    self.t("packets", "paquetes"),
                    count("lost"),
                    self.t("lost", "perdidos"),
                    count("sha256")
                ),
            ));
        }
        for (_, asked, found) in &data.spectra.kept {
            facts.push((
                self.t("Radio spectrum", "Espectro de radio"),
                self.spectrum(asked, found),
            ));
            facts.push((
                self.t(
                    "Frequencies that stood out",
                    "Frecuencias que sobresalieron",
                ),
                self.peaks(found),
            ));
        }
        if data.spectra.total > 0 {
            facts.push((
                self.t("Limits of a spectrum", "Límites de un espectro"),
                self.t(
                    "Its levels are relative decibels that nothing calibrated. Only those of the \
                     same receiver, antenna and gain can be compared. The receiver does not \
                     listen to every frequency all the time, so a short or weak signal can be \
                     missing.",
                    "Sus niveles son decibeles relativos que nada calibró. Solo se pueden \
                     comparar los del mismo receptor, antena y ganancia. El receptor no escucha \
                     todas las frecuencias todo el tiempo, así que puede faltar una señal corta \
                     o débil.",
                )
                .into(),
            ));
        }
        for (_, asked, found) in &data.sensors.kept {
            facts.push((
                self.t("Radio sensors", "Sensores de radio"),
                self.reception(asked, found),
            ));
            for sensor in found["sensors"].as_array().into_iter().flatten() {
                facts.push((self.t("Sensor", "Sensor"), self.sensor(sensor)));
            }
        }
        if data.sensors.total > 0 {
            facts.push((
                self.t(
                    "Limits of radio sensors",
                    "Límites de los sensores de radio",
                ),
                self.t(
                    "A sensor says who it is, and nothing proves it: another one can have the \
                     same identifier. A sensor that was not heard can be working, since many \
                     transmit only every few minutes. Its values were not compared with an \
                     instrument.",
                    "Un sensor dice quién es, y nada lo prueba: otro puede tener el mismo \
                     identificador. Un sensor que no se escuchó puede estar funcionando, porque \
                     muchos transmiten solo cada algunos minutos. Sus valores no se compararon \
                     con un instrumento.",
                )
                .into(),
            ));
        }
        for (_, asked, found) in &data.nodes.kept {
            facts.push((self.t("LoRa nodes", "Nodos LoRa"), self.lora(asked, found)));
            facts.push((
                self.t("LoRa board", "Placa LoRa"),
                self.board(&found["board"]),
            ));
            for node in found["nodes"].as_array().into_iter().flatten() {
                facts.push((self.t("Node", "Nodo"), self.node(node)));
            }
        }
        if data.nodes.total > 0 {
            facts.push((
                self.t("Limits of LoRa nodes", "Límites de los nodos LoRa"),
                self.t(
                    "A node says who it is, and nothing proves it. A node that was not heard can \
                     be working: it may be far, use other settings or transmit only every some \
                     minutes. If others repeated a message, its signal is the one of the last of \
                     them. The values were not compared with an instrument.",
                    "Un nodo dice quién es, y nada lo prueba. Un nodo que no se escuchó puede \
                     estar funcionando: puede estar lejos, usar otros ajustes o transmitir solo \
                     cada algunos minutos. Si otros repitieron un mensaje, su señal es la del \
                     último de ellos. Los valores no se compararon con un instrumento.",
                )
                .into(),
            ));
        }
        for (_, asked, found) in &data.edges.kept {
            facts.push((
                self.t("Edges of GPIO lines", "Flancos de líneas GPIO"),
                self.edges(asked, found),
            ));
        }
        if data.edges.total > 0 {
            facts.push((
                self.t("Limits of the edges", "Límites de los flancos"),
                self.t(
                    "Their order is the one of the bridge, but their times are when they reached \
                     the computer, so they give neither a frequency nor the length of a pulse. \
                     The bridge says that it lost some only with the next one that arrives: the \
                     last ones may be missing without notice.",
                    "Su orden es el del puente, pero sus horas son las de llegada a la \
                     computadora, así que no dan ni una frecuencia ni el largo de un pulso. El \
                     puente avisa que perdió algunos recién con el siguiente que llega: los \
                     últimos pueden faltar sin aviso.",
                )
                .into(),
            ));
        }
        self.facts(html, &facts);
    }

    /// What each line did, and the three ways to lose some.
    fn edges(&self, asked: &Value, found: &Value) -> String {
        let count = |own: &Value| own.as_u64().unwrap_or_default();
        let mut parts = Vec::new();
        for own in found["lines"].as_array().into_iter().flatten() {
            let mut text = format!(
                "{} {}: {} {}, {} {}",
                self.t("line", "línea"),
                plain(&own["line"]),
                count(&own["rising"]),
                self.t("rising", "de subida"),
                count(&own["falling"]),
                self.t("falling", "de bajada"),
            );
            if count(&own["lost"]) > 0 {
                let lost = self.t("LOST BY LINUX", "PERDIDOS POR LINUX");
                text += &format!(", {} {lost}", count(&own["lost"]));
            }
            parts.push(text);
        }
        if count(&found["bridge_lost"]) > 0 {
            parts.push(format!(
                "{}: {} {}",
                self.t("LOST BY THE BRIDGE", "PERDIDOS POR EL PUENTE"),
                count(&found["bridge_lost"]),
                self.t(
                    "times, and how many edges is not known",
                    "veces, y no se sabe cuántos flancos"
                ),
            ));
        }
        if count(&found["not_stored"]) > 0 {
            let what = self.t("LOST BY THE DISK", "PERDIDOS POR EL DISCO");
            parts.push(format!("{what}: {}", count(&found["not_stored"])));
        }
        let hash = plain(&found["sha256"]);
        if !hash.is_empty() {
            parts.push(format!("{} · SHA-256 {hash}", plain(&asked["file"])));
        }
        parts.join(" · ")
    }

    /// Where and how long it listened, and what it did not save.
    fn reception(&self, asked: &Value, found: &Value) -> String {
        let state = match found["complete"].as_bool() {
            Some(true) => self.t("complete", "completo"),
            _ => self.t("INCOMPLETE", "INCOMPLETO"),
        };
        let mut text = format!(
            "{} · {} s · {} · {state} · {}: {}",
            megahertz(asked["frequency_hz"].as_u64().unwrap_or_default()),
            plain(&asked["seconds"]),
            plain(&found["tuner"]),
            self.t("messages saved", "mensajes guardados"),
            plain(&found["saved"]),
        );
        for (name, what) in [
            (
                "not_chosen",
                self.t(
                    "of sensors that nobody chose",
                    "de sensores que nadie eligió",
                ),
            ),
            (
                "others",
                self.t("not of a sensor", "que no son de un sensor"),
            ),
            ("not_understood", self.t("discarded", "descartados")),
            (
                "not_stored",
                self.t("lost by the disk", "perdidos por el disco"),
            ),
        ] {
            if found[name].as_u64().unwrap_or_default() > 0 {
                text += &format!(" · {what}: {}", plain(&found[name]));
            }
        }
        if found["saved"].as_u64().unwrap_or_default() > 0 {
            let (file, hash) = (plain(&asked["file"]), plain(&found["sha256"]));
            text += &format!(" · {file} · SHA-256 {hash}");
        }
        text
    }

    /// A chosen sensor, with the limits of what it measured.
    fn sensor(&self, sensor: &Value) -> String {
        let part = |name: &str| sensor[name].as_str().unwrap_or_default().to_owned();
        let mut text = key_text(&SensorKey {
            model: part("model"),
            id: part("id"),
            channel: part("channel"),
        });
        text += &format!(
            " · {}: {}",
            self.t("messages", "mensajes"),
            plain(&sensor["messages"])
        );
        text += &self.limits(&sensor["values"]);
        let unverified = sensor["unverified"].as_u64().unwrap_or_default();
        if unverified > 0 {
            text += &format!(
                " · {}: {unverified}",
                self.t(
                    "UNVERIFIED, since its messages have no check",
                    "SIN VERIFICAR, porque sus mensajes no tienen comprobación"
                )
            );
        }
        text
    }

    /// The first, last, lowest and highest value of each measurement.
    fn limits(&self, values: &Value) -> String {
        let mut text = String::new();
        for value in values.as_array().into_iter().flatten() {
            let show = |name: &str| {
                value_text(&SensorValue {
                    name: String::new(),
                    value: value[name].as_f64().unwrap_or_default(),
                    unit: plain(&value["unit"]),
                })
            };
            text += &format!(
                " · {}: {} {}, {} {}, {} {}, {} {}",
                self.measurement(&plain(&value["name"])),
                self.t("first", "primero"),
                show("first"),
                self.t("last", "último"),
                show("last"),
                self.t("lowest", "mínimo"),
                show("lowest"),
                self.t("highest", "máximo"),
                show("highest"),
            );
        }
        text
    }

    /// How long it listened to LoRa nodes, and what it did not save.
    fn lora(&self, asked: &Value, found: &Value) -> String {
        let state = match found["complete"].as_bool() {
            Some(true) => self.t("complete", "completo"),
            _ => self.t("INCOMPLETE", "INCOMPLETO"),
        };
        let mut text = format!(
            "{} s · {state} · {}: {}",
            plain(&asked["seconds"]),
            self.t("messages saved", "mensajes guardados"),
            plain(&found["saved"]),
        );
        for (name, what) in [
            (
                "not_chosen",
                self.t("of nodes that nobody chose", "de nodos que nadie eligió"),
            ),
            (
                "others",
                self.t("other traffic of the mesh", "otro tráfico de la malla"),
            ),
            ("damaged", self.t("discarded", "descartados")),
            (
                "not_stored",
                self.t("lost by the disk", "perdidos por el disco"),
            ),
        ] {
            if found[name].as_u64().unwrap_or_default() > 0 {
                text += &format!(" · {what}: {}", plain(&found[name]));
            }
        }
        if found["saved"].as_u64().unwrap_or_default() > 0 {
            let (file, hash) = (plain(&asked["file"]), plain(&found["sha256"]));
            text += &format!(" · {file} · SHA-256 {hash}");
        }
        text
    }

    /// The settings of a LoRa board, and whether it transmitted by itself.
    fn board(&self, board: &Value) -> String {
        let board: LoraBoard = serde_json::from_value(board.clone()).unwrap_or_default();
        let unknown = self.t("not known", "no se sabe");
        let known = |text: String| {
            if text.is_empty() {
                unknown.to_owned()
            } else {
                text
            }
        };
        let transmission = match board.transmission {
            LoraTransmission::On => self.t(
                "THE BOARD TRANSMITS BY ITSELF, as part of its mesh. Interpres did not ask it to",
                "LA PLACA TRANSMITE POR SU CUENTA, como parte de su malla. Interpres no se lo \
                 pidió",
            ),
            LoraTransmission::Off => self.t(
                "the board had its transmission off, by its settings",
                "la placa tenía la transmisión apagada, según sus ajustes",
            ),
            LoraTransmission::Unknown => self.t(
                "the board did not say whether it transmits",
                "la placa no dijo si transmite",
            ),
        };
        format!(
            "{} · {} {} · {}: {} · {} · {transmission}",
            known(board.node.clone()),
            self.t("firmware", "firmware"),
            known(board.firmware.clone()),
            self.t("region", "región"),
            known(board.region.clone()),
            known(radio_text(&board)),
        )
    }

    /// A chosen node, with the limits of what it measured.
    fn node(&self, node: &Value) -> String {
        let part = |name: &str| node[name].as_str().unwrap_or_default();
        let mut text = format!(
            "{} · {}: {}",
            node_text(part("node"), part("name")),
            self.t("messages", "mensajes"),
            plain(&node["messages"])
        );
        text += &self.limits(&node["values"]);
        let repeated = node["repeated"].as_u64().unwrap_or_default();
        if repeated > 0 {
            let what = self.t("repeated by other nodes", "repetidos por otros nodos");
            text += &format!(" · {what}: {repeated}");
        }
        text
    }

    /// The usual ones in the language of the report. The others are names of a chemical
    /// or numbered, and stay.
    fn measurement(&self, name: &str) -> String {
        let spanish = match name {
            "temperature" => "temperatura",
            "set temperature" => "temperatura fijada",
            "humidity" => "humedad",
            "moisture" => "humedad del suelo",
            "pressure" => "presión",
            "wind" => "viento",
            "wind gust" => "ráfaga",
            "wind direction" => "dirección del viento",
            "rain" => "lluvia",
            "rain rate" => "intensidad de lluvia",
            "light" => "luz",
            "depth" => "profundidad",
            "volume" => "volumen",
            "power" => "potencia",
            "energy" => "energía",
            "current" => "corriente",
            "voltage" => "tensión",
            "supply voltage" => "tensión de alimentación",
            "battery" => "batería",
            "voltage 1" => "tensión 1",
            "voltage 2" => "tensión 2",
            "voltage 3" => "tensión 3",
            "current 1" => "corriente 1",
            "current 2" => "corriente 2",
            "current 3" => "corriente 3",
            _ => name,
        };
        match self.options.language {
            Language::English => name.to_owned(),
            Language::Spanish => spanish.to_owned(),
        }
    }

    /// Range, gain, receiver and whether it is complete.
    fn spectrum(&self, asked: &Value, found: &Value) -> String {
        let hertz = |name: &str| megahertz(asked[name].as_u64().unwrap_or_default());
        let gain = match asked["gain_db"].as_f64() {
            Some(gain) => format!("{} {gain:.1} dB", self.t("gain", "ganancia")),
            None => self
                .t(
                    "automatic gain, so its levels cannot be compared with others",
                    "ganancia automática, así que sus niveles no se pueden comparar con otros",
                )
                .into(),
        };
        let tuner = match found["range_checked"].as_bool() {
            Some(true) => plain(&found["tuner"]),
            _ => format!(
                "{} ({})",
                plain(&found["tuner"]),
                self.t(
                    "it is not known whether it reaches this range",
                    "no se sabe si alcanza este rango"
                )
            ),
        };
        let state = match found["complete"].as_bool() {
            Some(true) => self.t("complete", "completo"),
            _ => self.t("INCOMPLETE", "INCOMPLETO"),
        };
        format!(
            "{} · {} – {} · {gain} · {tuner} · {state} · {} {} · SHA-256 {}",
            plain(&asked["file"]),
            hertz("low_hz"),
            hertz("high_hz"),
            plain(&found["sweeps"]),
            self.t("sweeps", "barridos"),
            plain(&found["sha256"])
        )
    }

    fn peaks(&self, found: &Value) -> String {
        let peaks = found["peaks"].as_array().map_or(&[][..], Vec::as_slice);
        if peaks.is_empty() {
            let none = self.t("No signal was observed", "No se observó ninguna señal");
            return none.into();
        }
        let doubt = self.t(
            "the receiver itself can have produced it",
            "la pudo producir el propio receptor",
        );
        let text = peaks.iter().map(|peak| {
            let hz = megahertz(peak["hz"].as_u64().unwrap_or_default());
            let level = peak["level_db"].as_f64().unwrap_or_default();
            match peak["doubtful"].as_bool() {
                Some(false) => format!("{hz} ({level:.1} dB)"),
                _ => format!("{hz} ({level:.1} dB, {doubt})"),
            }
        });
        text.collect::<Vec<_>>().join(" · ")
    }

    /// How much a copy can be trusted, and its hash.
    fn memory(&self, details: &Value) -> String {
        let valid = details["valid_bytes"].as_u64();
        let state = match (
            details["complete"].as_bool(),
            details["comparison"].as_str(),
        ) {
            (Some(true), Some("identical")) => self.t(
                "complete, two readings were identical",
                "completa, dos lecturas fueron idénticas",
            ),
            (Some(true), Some("different")) => self.t(
                "UNRELIABLE, two readings were different",
                "NO CONFIABLE, dos lecturas fueron distintas",
            ),
            (Some(true), _) => self.t("complete, read once", "completa, leída una vez"),
            _ => self.t("PARTIAL", "PARCIAL"),
        };
        let mut parts = vec![state.to_owned()];
        parts.extend(valid.map(|valid| format!("{valid} bytes")));
        parts.extend(
            details["sha256"]
                .as_str()
                .map(|hash| format!("SHA-256 {hash}")),
        );
        parts.join(" · ")
    }

    fn not_recorded(&self) -> String {
        self.t("Not recorded", "No registrado").into()
    }

    /// Each bridge with what identifies it. Nothing is said to be missing when it is
    /// only unknown.
    fn bridges(&self, metadata: &Metadata) -> String {
        let one = |bridge: &UsedBridge| {
            let model = bridge.model.clone();
            let usb = bridge.vendor.as_ref().zip(bridge.product.as_ref());
            let usb = usb.map(|(vendor, product)| format!("USB {vendor}:{product}"));
            let serial = match bridge.serial.as_deref() {
                None => self
                    .t(
                        "serial number not recorded",
                        "número de serie no registrado",
                    )
                    .into(),
                Some("") => self.t("no serial number", "sin número de serie").into(),
                Some(serial) => {
                    format!("{} {serial}", self.t("serial number", "número de serie"))
                }
            };
            let parts: Vec<_> = [model, usb, Some(serial)].into_iter().flatten().collect();
            format!("{} ({})", bridge.id, parts.join(", "))
        };
        if metadata.bridges.is_empty() {
            return self.t("None", "Ninguno").into();
        }
        let all: Vec<_> = metadata.bridges.iter().map(one).collect();
        all.join("; ")
    }

    /// With what computer and program the session was recorded.
    fn environment(&self, html: &mut String) {
        let metadata = &self.contents.metadata;
        let known = |text: Option<&String>| text.cloned().unwrap_or_else(|| self.not_recorded());
        let computer = metadata.computer.as_ref();
        let on: Vec<_> = metadata
            .flags
            .iter()
            .filter(|(_, state)| *state == "on")
            .map(|(name, _)| name.as_str())
            .collect();
        let flags = match (metadata.flags.is_empty(), on.is_empty()) {
            (true, _) => self.not_recorded(),
            (false, true) => self.t("None", "Ninguna").into(),
            (false, false) => on.join(", "),
        };
        self.facts(
            html,
            &[
                (
                    self.t("Computer", "Computadora"),
                    known(computer.and_then(|computer| computer.model.as_ref())),
                ),
                (
                    self.t("Linux kernel", "Núcleo Linux"),
                    known(computer.and_then(|computer| computer.kernel.as_ref())),
                ),
                (
                    self.t("Architecture", "Arquitectura"),
                    known(computer.and_then(|computer| computer.architecture.as_ref())),
                ),
                (
                    self.t("Interpres version", "Versión de Interpres"),
                    metadata.program_version.clone(),
                ),
                (
                    self.t("API version", "Versión de la API"),
                    known(metadata.api_version.as_ref()),
                ),
                (
                    self.t("Opened by", "Abierta por"),
                    known(metadata.client.as_ref()),
                ),
                (self.t("Active flags", "Opciones activas"), flags),
            ],
        );
    }

    fn session_name(&self) -> String {
        let metadata = &self.contents.metadata;
        let notes = metadata.notes.as_ref().map_or("", |notes| &notes.name);
        let name = if notes.trim().is_empty() {
            &metadata.name
        } else {
            notes
        };
        if name.trim().is_empty() {
            metadata.id.clone()
        } else {
            format!("{name} ({})", metadata.id)
        }
    }

    fn duration(&self) -> String {
        let metadata = &self.contents.metadata;
        let time = |text: &str| text.parse::<Timestamp>().ok();
        let seconds = metadata.ended.as_deref().and_then(time).and_then(|end| {
            let start = time(&metadata.started)?;
            u64::try_from((end.as_millisecond() - start.as_millisecond()) / 1000).ok()
        });
        seconds.map_or(String::new(), |seconds| {
            let (hours, minutes) = (seconds / 3600, seconds / 60 % 60);
            format!("{hours} h {minutes} min {} s", seconds % 60)
        })
    }

    /// A link to a record, if it is in this file.
    fn reference(&self, seq: u64) -> String {
        if self.has(Section::Records) && self.data.shown.contains_key(&seq) {
            format!("<a href=\"#r{seq}\">#{seq}</a>")
        } else {
            format!("#{seq}")
        }
    }

    fn references(&self, records: &[u64]) -> String {
        let records: Vec<_> = records.iter().map(|seq| self.reference(*seq)).collect();
        records.join(" ")
    }

    /// Says that a table does not have every row.
    fn rest<T>(&self, html: &mut String, rows: &Rows<T>) {
        if rows.total > rows.kept.len() {
            let _ = writeln!(
                html,
                "<p class=\"small\">{} {} {} {}.</p>",
                self.t("These are the first", "Estos son los primeros"),
                rows.kept.len(),
                self.t("of", "de"),
                rows.total
            );
        }
    }

    fn problems(&self, html: &mut String) {
        let data = self.data;
        let interrupted = self.contents.metadata.state == SessionState::Interrupted;
        let title = self.t("Failures and missing data", "Fallas y datos faltantes");
        let _ = writeln!(html, "<h2>{title}</h2>");
        for bus in &data.uncounted {
            let text = self.t(
                "This port does not report reception errors, so there may be some",
                "Este puerto no informa de errores de recepción, así que puede haberlos",
            );
            let _ = writeln!(html, "<p>{text}: {}</p>", escape(bus));
        }
        let none = data.failures.total
            + data.losses.total
            + data.reception_errors.total
            + data.overcurrents.total
            == 0;
        if none && !interrupted {
            let text = self.t(
                "No operation failed and no loss was recorded.",
                "Ninguna operación falló y no se registraron pérdidas.",
            );
            let _ = writeln!(html, "<p>{text}</p>");
            return;
        }
        html.push_str("<div class=\"warning\">\n");
        if interrupted {
            let text = self.t(
                "The recording was interrupted. Every complete record was kept.",
                "La grabación se interrumpió. Se conservaron todos los registros completos.",
            );
            let _ = writeln!(html, "<p>{text}</p>");
        }
        for (seq, reason) in &data.losses.kept {
            let _ = writeln!(
                html,
                "<p>{}: {} ({})</p>",
                self.t("Data is missing", "Faltan datos"),
                escape(&self.loss(reason)),
                self.reference(*seq)
            );
        }
        for seq in &data.reception_errors.kept {
            let _ = writeln!(
                html,
                "<p>{} ({})</p>",
                self.t(
                    "A serial port reported reception errors, so some bytes are wrong",
                    "Un puerto serie informó errores de recepción, así que hay bytes incorrectos",
                ),
                self.reference(*seq)
            );
        }
        for (seq, port) in &data.overcurrents.kept {
            let _ = writeln!(
                html,
                "<p>{} {} ({})</p>",
                self.t(
                    "The computer reported too much current in its USB port",
                    "La computadora informó demasiada corriente en su puerto USB",
                ),
                escape(port),
                self.reference(*seq)
            );
        }
        html.push_str("</div>\n");
        self.rest(html, &data.overcurrents);
        self.rest(html, &data.losses);
        self.rest(html, &data.reception_errors);
        self.operations(html, &data.failures);
    }

    fn loss(&self, reason: &str) -> String {
        match reason {
            "bridge_disconnected" => {
                self.t("the bridge was disconnected", "se desconectó el puente")
            }
            "daemon_stopped" => self.t(
                "the program stopped suddenly",
                "el programa se detuvo de golpe",
            ),
            "output_state_unknown" => self.t(
                "it is unknown how some outputs were left",
                "no se sabe cómo quedaron algunas salidas",
            ),
            "overrun" => self.t(
                "the computer did not read a port in time",
                "la computadora no leyó un puerto a tiempo",
            ),
            "adapter_overrun" => self.t(
                "the adapter received more than it could deliver",
                "el adaptador recibió más de lo que podía entregar",
            ),
            "disk_too_slow" => self.t("the disk was too slow", "el disco fue demasiado lento"),
            "kernel_queue_full" => self.t(
                "they arrived faster than the program read them",
                "llegaron más rápido de lo que el programa los leyó",
            ),
            "bridge_queue_full" => self.t(
                "the bridge had no room for some edges",
                "el puente no tuvo lugar para algunos flancos",
            ),
            other => return other.into(),
        }
        .into()
    }

    fn comments(&self, html: &mut String) {
        let options = self.options;
        let notes = self.contents.metadata.notes.as_ref();
        let texts = [
            options.comments.as_str(),
            notes.map_or("", |notes| notes.text.as_str()),
        ];
        if texts.iter().all(|text| text.trim().is_empty()) {
            return;
        }
        let title = self.t("Comments of the technician", "Comentarios del técnico");
        let _ = writeln!(html, "<h2>{title}</h2>\n<div class=\"person\">");
        for text in texts.iter().filter(|text| !text.trim().is_empty()) {
            let _ = writeln!(html, "<p class=\"text\">{}</p>", self.linked(text.trim()));
        }
        let author = if options.technician.trim().is_empty() {
            self.t("the technician", "el técnico").to_owned()
        } else {
            escape(options.technician.trim())
        };
        let _ = writeln!(
            html,
            "<p class=\"small\">{} {author}. {}</p>\n</div>",
            self.t("Written by", "Escrito por"),
            self.t(
                "It is an opinion of that person, and not data of the tool.",
                "Es una opinión de esa persona, y no un dato de la herramienta."
            )
        );
    }

    /// Escapes a text and links its mentions of records.
    fn linked(&self, text: &str) -> String {
        let (mut html, mut done) = (String::new(), 0);
        for (start, end, seq) in mentions(text) {
            html.push_str(&escape(&text[done..start]));
            if self.data.shown.contains_key(&seq) {
                html.push_str(&self.reference(seq));
            } else {
                html.push_str(&escape(&text[start..end]));
            }
            done = end;
        }
        html + &escape(&text[done..])
    }

    fn configuration(&self, html: &mut String) {
        self.environment(html);
        let rows = self.settings();
        if rows.is_empty() {
            return;
        }
        self.head(
            html,
            &["Bus", self.t("What", "Qué"), self.t("Value", "Valor")],
        );
        for (bus, what, value) in &rows {
            let what = match what.as_str() {
                "" => self.t(
                    "Level declared by the technician",
                    "Nivel declarado por el técnico",
                ),
                "clock_hz" => self.t("Bus clock", "Reloj del bus"),
                "reference" => self.t("Reference of the ADC", "Referencia del ADC"),
                other => other,
            };
            let _ = writeln!(
                html,
                "<tr><td>{}</td><td>{}</td><td>{}</td></tr>",
                escape(bus),
                escape(what),
                escape(value)
            );
        }
        html.push_str("</table>\n");
    }

    /// Every setting that the records have, and the ones that only the metadata do
    /// because no operation chooses them.
    fn settings(&self) -> BTreeSet<(String, String, String)> {
        let mut rows = self.data.configuration.clone();
        for bus in &self.contents.metadata.buses {
            if let Some(hertz) = bus.settings.get("clock_hz").and_then(Value::as_u64) {
                let value = format!("{}\u{a0}kHz", hertz as f64 / 1000.0);
                rows.insert((bus.id.clone(), "clock_hz".into(), value));
            }
            if let Some(reference) = bus.settings.get("reference") {
                rows.insert((bus.id.clone(), "reference".into(), plain(reference)));
            }
        }
        rows
    }

    fn measurements(&self, html: &mut String) {
        self.loops(html);
        let rows = &self.data.measurements;
        if rows.kept.is_empty() {
            return;
        }
        self.head(
            html,
            &[
                self.t("What", "Qué"),
                self.t("Value", "Valor"),
                "Bus",
                self.t("Record", "Registro"),
            ],
        );
        for row in &rows.kept {
            let note = match row.note {
                "saturated" => self.t(
                    " (end of the range: it may be higher)",
                    " (fin de escala: puede ser mayor)",
                ),
                "raw" => self.t(" (raw)", " (sin interpretar)"),
                "initial" => self.t(
                    " (doubtful: the thermometer also has this value when it did not measure)",
                    " (dudoso: el termómetro también tiene este valor cuando no midió)",
                ),
                "rejected" => self.t(
                    " (no value: the bytes are damaged, or are not of this chip)",
                    " (sin valor: los bytes están dañados, o no son de este chip)",
                ),
                _ => "",
            };
            let note = match &row.quantity {
                Some((profile, quantity)) => {
                    let note = quantity_note(profile, quantity, self.options.language);
                    let note = (!note.is_empty()).then(|| format!(" ({})", escape(&note)));
                    note.unwrap_or_default()
                }
                None => note.into(),
            };
            let _ = writeln!(
                html,
                "<tr><td>{}</td><td class=\"number\">{}{note}</td><td>{}</td><td>{}</td></tr>",
                escape(&self.quantity(&row.name)),
                escape(&row.value),
                escape(&row.bus),
                self.references(&row.records)
            );
        }
        html.push_str("</table>\n");
        self.rest(html, rows);
        // Once for each chip that was read in the same way.
        let mut said = BTreeSet::new();
        for (place, profile, settings, values) in &self.data.chip_values {
            let notices = chip_notices(profile, settings, values, self.options.language);
            if !notices.is_empty() {
                let text = format!("{place}: {}", notices.join(" "));
                if !said.contains(&text) {
                    let _ = writeln!(html, "<p>{}</p>", escape(&text));
                    said.insert(text);
                }
            }
        }
    }

    fn quantity(&self, name: &str) -> String {
        match (self.options.language, name.rsplit_once(" · ")) {
            (Language::Spanish, Some((device, register))) if device.starts_with("Modbus") => {
                let register = register
                    .replace("coil", "bobina")
                    .replace("discrete input", "entrada discreta")
                    .replace("holding register", "registro de retención")
                    .replace("input register", "registro de entrada");
                format!("{device} · {register}")
            }
            (Language::Spanish, Some((chip, quantity))) => {
                format!("{chip} · {}", chip_words(quantity, Language::Spanish))
            }
            _ => name.into(),
        }
    }

    fn received(&self, html: &mut String) {
        for (bus, (bytes, total, first)) in &self.data.received {
            let _ = writeln!(
                html,
                "<p>{} · {total} bytes · {} #{first}</p>\n<pre>{}</pre>",
                escape(bus),
                self.t("from record", "desde el registro"),
                escape(&text_of(bytes))
            );
            if *total > bytes.len() {
                let text = self.t(
                    "This is only the start. The session has all of it.",
                    "Este es solo el comienzo. La sesión tiene todo.",
                );
                let _ = writeln!(html, "<p class=\"small\">{text}</p>");
            }
        }
    }

    fn writes(&self, html: &mut String) {
        if self.data.writes.total == 0 {
            let text = self.t(
                "Nothing was written to the equipment.",
                "No se escribió nada en el equipo.",
            );
            let _ = writeln!(html, "<p>{text}</p>");
            return;
        }
        self.operations(html, &self.data.writes);
    }

    /// A table with the operations of some records.
    fn operations(&self, html: &mut String, rows: &Rows<u64>) {
        if rows.kept.is_empty() {
            return;
        }
        self.head(
            html,
            &[
                self.t("Record", "Registro"),
                self.t("Time", "Hora"),
                self.t("Operation", "Operación"),
                self.t("Result", "Resultado"),
            ],
        );
        for line in rows.kept.iter().filter_map(|seq| self.data.shown.get(seq)) {
            if let Record::Operation {
                request, outcome, ..
            } = &line.record
            {
                let _ = writeln!(
                    html,
                    "<tr><td class=\"key\">{}</td><td class=\"key\">{}</td><td>{}</td><td>{}</td></tr>",
                    self.reference(line.seq),
                    escape(time(&line.time)),
                    self.asked(request),
                    self.result(outcome)
                );
            }
        }
        html.push_str("</table>\n");
        self.rest(html, rows);
    }

    fn asked(&self, request: &Request) -> String {
        let mut text = format!("{} · {}", request.operation, request.bus);
        if let Some(address) = request.address {
            let _ = write!(text, " · 0x{address:02X}");
        }
        if let Some(millivolts) = request.voltage_mv {
            let _ = write!(text, " · {}", level(millivolts));
        }
        if request.operation == "pwm.set" {
            let _ = write!(text, " · {}", self.signal(&request.parameters));
        }
        let mut html = escape(&text);
        if !request.written.is_empty() {
            let bytes = escape(&hexadecimal(&request.written));
            let _ = write!(html, "<br><span class=\"bytes\">→ {bytes}</span>");
        }
        html
    }

    /// What was asked. The answer of the driver is in the result.
    fn signal(&self, parameters: &Value) -> String {
        let number = |name| parameters.get(name).and_then(Value::as_u64);
        let (Some(channel), Some(period), Some(pulse)) =
            (number("channel"), number("period_ns"), number("pulse_ns"))
        else {
            return String::new();
        };
        format!(
            "{} {channel} · {} {}",
            self.t("channel", "canal"),
            self.t("requested", "pedido:"),
            self.in_language(signal_text(period, pulse))
        )
    }

    fn in_language(&self, signal: String) -> String {
        signal.replace(" every ", self.t(" every ", " cada "))
    }

    fn result(&self, outcome: &Outcome) -> String {
        let number = |name| outcome.details.get(name).and_then(Value::as_u64);
        if let (Status::Ok, Some(period), Some(pulse)) =
            (&outcome.result, number("period_ns"), number("pulse_ns"))
        {
            return format!(
                "{} {}",
                self.t("Announced by the driver:", "Anunciado por el controlador:"),
                escape(&self.in_language(signal_text(period, pulse)))
            );
        }
        match outcome.result {
            Status::Ok if outcome.read.is_empty() => self.t("Done", "Hecho").into(),
            Status::Ok => format!(
                "<span class=\"bytes\">← {}</span>",
                escape(&hexadecimal(&outcome.read))
            ),
            Status::Unknown => self
                .t(
                    "<b>Unknown</b>: it may have happened or not",
                    "<b>Desconocido</b>: pudo haber ocurrido o no",
                )
                .into(),
            Status::Error => {
                let message = outcome.error.as_ref().map_or("", |error| &error.message);
                format!("<b>{}</b>: {}", self.t("Failed", "Falló"), escape(message))
            }
        }
    }

    fn records(&self, html: &mut String) {
        let data = self.data;
        let _ = writeln!(
            html,
            "<p class=\"small\">{} {} {} {}.</p>",
            self.t(
                "The records that this report refers to. The session has",
                "Los registros a los que se refiere este informe. La sesión tiene"
            ),
            data.total,
            self.t("in total, and here there are", "en total, y aquí hay"),
            data.shown.len()
        );
        if data.shown.is_empty() {
            return;
        }
        self.head(
            html,
            &[
                self.t("Record", "Registro"),
                self.t("Time", "Hora"),
                self.t("Content", "Contenido"),
                self.t("Result", "Resultado"),
            ],
        );
        for line in data.shown.values() {
            let (what, result) = match &line.record {
                Record::Intent(request) => (
                    self.asked(request),
                    self.t("About to write", "A punto de escribir").into(),
                ),
                Record::Operation {
                    request, outcome, ..
                } => (self.asked(request), self.result(outcome)),
                Record::Data {
                    bus, from, read, ..
                } => (
                    format!(
                        "{} · {}",
                        self.t("Received", "Recibido"),
                        escape(&sender(bus, from.as_deref()))
                    ),
                    format!("<span class=\"bytes\">{}</span>", hexadecimal(read)),
                ),
                Record::ReceptionErrors { bus, totals } => (
                    format!(
                        "{} · {}",
                        self.t("Reception errors", "Errores de recepción"),
                        escape(bus)
                    ),
                    escape(&serde_json::to_string(totals).unwrap_or_default()),
                ),
                Record::Overcurrent {
                    port,
                    events,
                    bridges,
                } => (
                    format!(
                        "{} · USB {}",
                        self.t("Too much current", "Demasiada corriente"),
                        escape(port)
                    ),
                    escape(&format!(
                        "× {events}. {}: {}",
                        self.t("May be affected", "Pueden estar afectados"),
                        bridges.join(", ")
                    )),
                ),
                Record::Loss {
                    source,
                    reason,
                    amount,
                } => (
                    format!(
                        "{} {}",
                        self.t("Missing data", "Datos faltantes"),
                        escape(source.as_deref().unwrap_or_default())
                    ),
                    escape(&format!(
                        "{} ({})",
                        self.loss(reason),
                        amount.map_or("?".into(), |amount| amount.to_string())
                    )),
                ),
            };
            let _ = writeln!(
                html,
                "<tr id=\"r{0}\"><td class=\"key\">#{0}</td><td class=\"key\">{1}</td><td>{what}</td><td>{result}</td></tr>",
                line.seq,
                escape(time(&line.time))
            );
        }
        html.push_str("</table>\n");
    }

    fn integrity(&self, html: &mut String) {
        let title = self.t("Where this comes from", "De dónde sale esto");
        let _ = writeln!(html, "<h2>{title}</h2>");
        if !self.options.excluded.is_empty() {
            let excluded = self.options.excluded.iter();
            let names: Vec<_> = excluded.map(|s| s.title(self.options.language)).collect();
            let _ = writeln!(
                html,
                "<p><b>{}: {}.</b></p>",
                self.t(
                    "The technician left these parts out",
                    "El técnico dejó afuera estas partes"
                ),
                names.join(", ")
            );
        }
        self.facts(
            html,
            &[
                (
                    self.t("Session", "Sesión"),
                    self.contents.metadata.id.clone(),
                ),
                (
                    self.t("SHA-256 of its file", "SHA-256 de su archivo"),
                    self.contents.hash.clone(),
                ),
                (
                    self.t("Recorded with", "Grabada con"),
                    format!("Interpres {}", self.contents.metadata.program_version),
                ),
            ],
        );
        let text = self.t(
            "Each number with # is a record of the session. Whoever has its file can check that \
             it did not change with `sha256sum`, and look for the record. That proves the \
             integrity of the file, and not who made it. The messages of errors stay in English, \
             as they were recorded.",
            "Cada número con # es un registro de la sesión. Quien tenga su archivo puede comprobar \
             con `sha256sum` que no cambió, y buscar el registro. Eso prueba la integridad del \
             archivo, y no quién lo hizo. Los mensajes de error quedan en inglés, como se grabaron.",
        );
        let _ = writeln!(html, "<p class=\"small\">{}</p>", escape(text));
    }
}

/// `2026-12-23 09:30:00 -03:00`, which is read in the same way everywhere.
fn readable(time: &str) -> String {
    match (time.get(..10), time.get(11..19), time.get(26..)) {
        (Some(day), Some(clock), Some(offset)) => format!("{day} {clock} {offset}"),
        _ => time.into(),
    }
}

fn time(time: &str) -> &str {
    time.get(11..23).unwrap_or(time)
}
/// Where something came from: the bus, and who sent it if it is known.
fn sender(bus: &str, from: Option<&str>) -> String {
    from.map_or_else(|| bus.into(), |from| format!("{bus} · {from}"))
}
