// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Files of a session. The format is defined in `docs/session-format/README.md`.

use std::{
    collections::BTreeMap,
    fmt::Write as _,
    fs::{self, File},
    io::{self, BufRead, BufReader, Read as _},
    path::Path,
};

use jiff::ZonedDateTime;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use interpres_client::{ApiError, RS232_MV, RS485_MV, ReceptionErrors, SessionNotes, SessionState};

/// Version of the format. Readers accept this one and the earlier ones.
pub const FORMAT: u32 = 2;
pub const METADATA: &str = "sesion.toml";
pub const TRANSACTIONS: &str = "transacciones.jsonl";
pub const WRITES: &str = "escrituras.log";
/// Much more than any record, so that a foreign file cannot fill the memory.
const MAX_LINE: u64 = 64 * 1024 * 1024;

/// Content of `sesion.toml`.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Metadata {
    pub format: u32,
    pub id: String,
    pub name: String,
    /// Whether the daemon opened it because nobody had.
    pub automatic: bool,
    pub state: SessionState,
    pub started: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended: Option<String>,
    pub time_zone: String,
    pub program_version: String,
    /// Version of the D-Bus API. Format 1 did not record it, nor the others that
    /// can be missing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_version: Option<String>,
    /// The program that opened it, or the first one that used an automatic session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client: Option<String>,
    pub operations: u64,
    pub losses: u64,
    /// Operations that changed or could change a circuit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub writes: Option<u64>,
    /// Operations that only read, but had to transmit a request in a network.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requests: Option<u64>,
    /// Bytes of an incomplete last line that a crash left behind.
    #[serde(default)]
    pub discarded_bytes: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub computer: Option<Computer>,
    /// State of each flag, such as `on`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub flags: BTreeMap<String, String>,
    /// The bridges that were used, in the order of their first use.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bridges: Vec<UsedBridge>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub buses: Vec<UsedBus>,
    /// What the user added later, apart from what was recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<SessionNotes>,
    /// SHA-256 of every other file, only in an exported session.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub files: BTreeMap<String, String>,
}

/// Where the session was recorded. It has no name, which could be that of a person.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct Computer {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kernel: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub architecture: Option<String>,
}

/// A bridge that the session used. What is missing is not known, and an empty text
/// is something that the bridge does not have.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct UsedBridge {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// USB vendor and product, with four hexadecimal digits each.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vendor: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub product: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub serial: Option<String>,
}

/// A bus that the session used, with its last settings.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct UsedBus {
    pub id: String,
    pub bridge: String,
    /// The last one that a user declared to write.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voltage_mv: Option<u32>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub settings: BTreeMap<String, Value>,
}

impl Metadata {
    /// Whether it is of a format that says with which equipment it was made.
    #[must_use]
    pub fn describes_equipment(&self) -> bool {
        self.format >= 2
    }

    /// Adds what a record says about the equipment. `known` completes the bridges
    /// and buses that appear for the first time. Returns whether anything changed.
    pub fn learn(&mut self, record: &Record, known: &Equipment) -> bool {
        if !self.describes_equipment() {
            return false;
        }
        let (bus, request, outcome) = match record {
            Record::Intent(request) => (&request.bus, Some(request), None),
            Record::Operation {
                request, outcome, ..
            } => (&request.bus, Some(request), Some(outcome)),
            Record::Data { bus, .. } | Record::ReceptionErrors { bus, .. } => (bus, None, None),
            Record::Loss { .. } | Record::Overcurrent { .. } => return false,
        };
        let mut changed = false;
        if let Some(request) = request
            && self.client.is_none()
            && !request.client.is_empty()
        {
            self.client = Some(request.client.clone());
            changed = true;
        }
        if bus.is_empty() {
            return changed;
        }
        let bridge = bus.split('/').next().unwrap_or_default();
        if !self.bridges.iter().any(|used| used.id == bridge) {
            let used = known.bridges.get(bridge).cloned();
            self.bridges.push(used.unwrap_or_else(|| UsedBridge {
                id: bridge.into(),
                ..UsedBridge::default()
            }));
            changed = true;
        }
        let at = match self.buses.iter().position(|used| used.id == *bus) {
            Some(at) => at,
            None => {
                self.buses.push(UsedBus {
                    id: bus.clone(),
                    bridge: bridge.into(),
                    voltage_mv: None,
                    settings: known.settings.get(bus).cloned().unwrap_or_default(),
                });
                changed = true;
                self.buses.len() - 1
            }
        };
        let used = &mut self.buses[at];
        if let Some(request) = request {
            if request.voltage_mv.is_some() && used.voltage_mv != request.voltage_mv {
                used.voltage_mv = request.voltage_mv;
                changed = true;
            }
            if let Some(outcome) = outcome.filter(|outcome| outcome.result == Status::Ok) {
                for (name, value) in applied(request, outcome) {
                    if used.settings.get(&name) != Some(&value) {
                        used.settings.insert(name, value);
                        changed = true;
                    }
                }
            }
        }
        changed
    }
}

/// The settings that an operation left on its bus.
fn applied(request: &Request, outcome: &Outcome) -> Vec<(String, Value)> {
    if request.operation == "adc.read" {
        let reference = outcome.details.get("reference");
        return reference
            .map(|text| ("reference".into(), text.clone()))
            .into_iter()
            .collect();
    }
    match &request.parameters {
        Value::Object(settings) if request.operation.ends_with(".monitor") => settings
            .iter()
            // TOML has no null.
            .filter(|(_, value)| !value.is_null())
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect(),
        _ => Vec::new(),
    }
}

/// What is known about the connected equipment before anybody uses it.
#[derive(Clone, Debug, Default)]
pub struct Equipment {
    /// By the identifier of the bridge.
    pub bridges: BTreeMap<String, UsedBridge>,
    /// Settings that a bus always has, by its identifier.
    pub settings: BTreeMap<String, BTreeMap<String, Value>>,
}

/// Whether an operation that had an intent only asked for something.
#[must_use]
pub fn is_request(operation: &str) -> bool {
    [
        "modbus.read",
        "flash.identify",
        "flash.dump",
        "lora.open",
        "ble.subscribe",
        "onewire.search",
        "onewire.measure",
    ]
    .contains(&operation)
}

/// A line of `transacciones.jsonl`.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Line {
    /// Starts at 1 and never skips a number.
    pub seq: u64,
    /// Wall clock with its offset, for people.
    pub time: String,
    /// Microseconds since the session started, for intervals.
    pub elapsed_us: u64,
    #[serde(flatten)]
    pub record: Record,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Record {
    /// A write that is about to happen.
    Intent(Request),
    /// Something that was done, with its result.
    Operation {
        /// Line of its intent, only for writes.
        #[serde(skip_serializing_if = "Option::is_none")]
        intent: Option<u64>,
        #[serde(flatten)]
        request: Request,
        #[serde(flatten)]
        outcome: Outcome,
    },
    /// Bytes that arrived without asking for them.
    Data {
        bus: String,
        /// Who sent them, if the bus says it, such as `C4:11:22:33:44:55/000b`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<String>,
        /// When they arrived, which is before the time of the line.
        received: String,
        read: String,
    },
    /// Totals since a serial port was opened. Some bytes before are wrong.
    ReceptionErrors {
        bus: String,
        #[serde(flatten)]
        totals: ReceptionErrors,
    },
    /// Data that should be here and is not.
    Loss {
        #[serde(skip_serializing_if = "Option::is_none")]
        source: Option<String>,
        reason: String,
        /// Missing if it cannot be known.
        amount: Option<u64>,
    },
    /// The kernel reported overcurrent in a USB port.
    Overcurrent {
        port: String,
        events: u32,
        /// In the same hub. None is known to be the cause.
        bridges: Vec<String>,
    },
}

/// What a client asked for.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct Request {
    pub client: String,
    pub bus: String,
    pub bridge: String,
    /// Such as `i2c.read`.
    pub operation: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<u16>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub written: String,
    /// What the user declared about the circuit, only for writes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voltage_mv: Option<u32>,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub parameters: Value,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Ok,
    Error,
    /// It may have happened or not.
    Unknown,
}

/// How it ended.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Outcome {
    pub result: Status,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub read: String,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub details: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<ErrorRecord>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_us: Option<u64>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct ErrorRecord {
    pub code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub errno: Option<i32>,
}

impl From<&ApiError> for ErrorRecord {
    fn from(error: &ApiError) -> Self {
        Self {
            code: error.code.as_str().into(),
            message: error.message.clone(),
            errno: error.errno,
        }
    }
}

/// The line of `escrituras.log` for the result of a write.
#[must_use]
pub fn write_entry(line: &Line) -> Option<String> {
    let Record::Operation {
        intent: Some(intent),
        request,
        outcome,
    } = &line.record
    else {
        return None;
    };
    let mut text = format!(
        "{} #{intent} client=\"{}\" {} {}",
        line.time, request.client, request.bus, request.operation
    );
    // Writing to a `String` cannot fail.
    if let Some(address) = request.address {
        let _ = write!(text, " address=0x{address:02x}");
    }
    if !request.written.is_empty() {
        let _ = write!(text, " data={}", request.written);
    }
    match request.voltage_mv {
        None => {}
        Some(RS232_MV) => text.push_str(" level=RS-232"),
        Some(RS485_MV) => text.push_str(" level=RS-485"),
        Some(millivolts) => {
            let _ = write!(text, " voltage={}V", f64::from(millivolts) / 1000.0);
        }
    }
    text.push_str(match outcome.result {
        Status::Ok => " result=ok",
        Status::Error => " result=error",
        Status::Unknown => " result=unknown",
    });
    if let Some(error) = &outcome.error {
        let _ = write!(text, " {}", error.code);
        if let Some(errno) = error.errno {
            let _ = write!(text, " errno={errno}");
        }
    }
    text.push('\n');
    Some(text)
}

/// Bytes as lowercase hexadecimal, two digits each.
#[must_use]
pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Time with microseconds and offset, as in `2026-12-23T09:30:00.123456-03:00`.
#[must_use]
pub fn timestamp(time: &ZonedDateTime) -> String {
    time.strftime("%Y-%m-%dT%H:%M:%S%.6f%:z").to_string()
}

fn invalid(message: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

/// Reads `sesion.toml`.
///
/// # Errors
///
/// Fails if it cannot be read or comes from a later version of the format.
pub fn read_metadata(directory: &Path) -> io::Result<Metadata> {
    let path = directory.join(METADATA);
    parse_metadata(&fs::read_to_string(&path)?, &path.display().to_string())
}

/// The same, from its text. `name` is only for the errors.
///
/// # Errors
///
/// Fails if it is not valid or comes from a later version of the format.
pub fn parse_metadata(text: &str, name: &str) -> io::Result<Metadata> {
    #[derive(Deserialize)]
    struct Version {
        format: u32,
    }
    let explain = |error| invalid(format!("{name}: {error}"));
    let Version { format } = toml::from_str(text).map_err(explain)?;
    if format == 0 || format > FORMAT {
        return Err(invalid(format!(
            "{name} uses format {format}, but this program reads up to {FORMAT}"
        )));
    }
    toml::from_str(text).map_err(explain)
}

/// Complete lines of `transacciones.jsonl` and the size of what follows them.
///
/// # Errors
///
/// Fails if it cannot be read, or if a complete line is not valid.
pub fn read_transactions(directory: &Path) -> io::Result<(Vec<Line>, u64)> {
    let mut lines = Vec::new();
    let rest = scan(directory, |line| {
        lines.push(line);
        true
    })?;
    Ok((lines, rest))
}

/// Reads the lines one by one, since a session can be larger than the memory,
/// until `each` returns false. Returns the size of an incomplete last line.
///
/// # Errors
///
/// Fails if it cannot be read, or if a complete line is not valid.
pub fn scan(directory: &Path, each: impl FnMut(Line) -> bool) -> io::Result<u64> {
    let path = directory.join(TRANSACTIONS);
    let file = match File::open(&path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(0),
        Err(error) => return Err(error),
    };
    read_lines(BufReader::new(file), &path.display().to_string(), each)
}

/// The same, from anywhere. `name` is only for the errors.
///
/// # Errors
///
/// Fails if it cannot be read, or if a complete line is not valid.
pub fn read_lines(
    mut file: impl BufRead,
    name: &str,
    mut each: impl FnMut(Line) -> bool,
) -> io::Result<u64> {
    let mut text = Vec::new();
    let mut number = 0;
    loop {
        text.clear();
        (&mut file).take(MAX_LINE).read_until(b'\n', &mut text)?;
        if text.len() as u64 == MAX_LINE {
            let message = format!("{name} line {}: it is too long", number + 1);
            return Err(invalid(message));
        }
        if text.last() != Some(&b'\n') {
            return Ok(text.len() as u64);
        }
        if text.len() == 1 {
            continue;
        }
        number += 1;
        let line: Line = serde_json::from_slice(&text)
            .map_err(|error| invalid(format!("{name} line {number}: {error}")))?;
        if line.seq != number {
            let message = format!("{name} line {number}: its number is {}", line.seq);
            return Err(invalid(message));
        }
        if !each(line) {
            return Ok(0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Code blocks of the document with the given language.
    fn examples(language: &str) -> Vec<&'static str> {
        include_str!("../../../docs/session-format/README.md")
            .split("```")
            .skip(1)
            .step_by(2)
            .filter_map(|block| block.strip_prefix(language))
            .collect()
    }

    #[test]
    fn the_documented_metadata_is_exact() {
        let example = examples("toml\n")[0];
        let metadata: Metadata = toml::from_str(example).expect("it is valid");
        assert_eq!(metadata.format, FORMAT);
        assert_eq!(
            toml::to_string(&metadata).expect("it serializes"),
            example,
            "the document shows exactly what is written"
        );
    }

    #[test]
    fn the_documented_notes_are_exact() {
        let example = examples("toml\n").concat();
        let metadata: Metadata = toml::from_str(&example).expect("it is valid");
        assert_eq!(metadata.notes.as_ref().expect("it has").name, "Pump 2");
        assert_eq!(toml::to_string(&metadata).expect("it serializes"), example);
    }

    #[test]
    fn the_documented_lines_are_exact() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let example = examples("json\n")[0];
        fs::write(directory.path().join(TRANSACTIONS), example).expect("it is written");
        let (lines, rest) = read_transactions(directory.path()).expect("it is valid");
        assert_eq!(rest, 0);
        let written: String = lines
            .iter()
            .map(|line| serde_json::to_string(line).expect("it serializes") + "\n")
            .collect();
        assert_eq!(
            written, example,
            "the document shows exactly what is written"
        );
    }

    #[test]
    fn the_documented_write_log_is_exact() {
        let lines = examples("json\n")[0].lines();
        let entries: String = lines
            .filter_map(|line| write_entry(&serde_json::from_str(line).expect("it is valid")))
            .collect();
        assert_eq!(entries, examples("text\n")[0]);
    }

    #[test]
    fn a_future_format_is_refused_by_its_number() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let text = "format = 99\nsomething_new = [1, 2]\n";
        fs::write(directory.path().join(METADATA), text).expect("it is written");
        let error = read_metadata(directory.path()).expect_err("it is too new");
        assert!(error.to_string().contains("format 99"), "{error}");
    }

    #[test]
    fn damage_in_a_complete_line_is_never_ignored() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let example = examples("json\n")[0].replacen("\"seq\":2", "\"seq\":7", 1);
        fs::write(directory.path().join(TRANSACTIONS), example).expect("it is written");
        let error = read_transactions(directory.path()).expect_err("a line is missing");
        assert!(error.to_string().contains("line 2"), "{error}");
    }
}
