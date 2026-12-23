// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: GPL-3.0-or-later

//! Files of a session. The format is documented in `docs/sessions.md`.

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

use crate::{ApiError, RS232_MV, RS485_MV, ReceptionErrors, SessionNotes, SessionState};

/// Version of the format. Readers accept this one and the earlier ones.
pub const FORMAT: u32 = 1;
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
    pub operations: u64,
    pub losses: u64,
    /// Bytes of an incomplete last line that a crash left behind.
    #[serde(default)]
    pub discarded_bytes: u64,
    /// What the user added later, apart from what was recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<SessionNotes>,
    /// SHA-256 of every other file, only in an exported session.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub files: BTreeMap<String, String>,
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
        include_str!("../../../docs/sessions.md")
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
        assert_eq!(metadata.notes.as_ref().expect("it has").name, "Bomba 2");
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
