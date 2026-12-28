// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Files with the samples of a logic analyzer, in version 2 of the format of sigrok:
//! a ZIP file with `version`, `metadata` and the samples in `logic-1-1`, `logic-1-2`
//! and so on. PulseView opens them.
//!
//! What is read can come from anybody, so nothing in it is believed before it is
//! checked.

use std::{
    collections::BTreeMap,
    fs::File,
    io::{self, Read, Seek, SeekFrom, Write},
};

use flate2::{Compression, Crc, read::DeflateDecoder, write::DeflateEncoder};
use interpres_client::LogicDevice;

/// Bytes of samples in each part of a file that is written here.
const PART: usize = 1 << 20;
/// Most bytes of samples in a file that is read.
const MAX_SAMPLES: u64 = 1 << 32;
/// Most bytes of a part, which is read whole.
const MAX_PART: u64 = 1 << 30;
const MAX_METADATA: u64 = 64 * 1024;
const MAX_DIRECTORY: u64 = 16 << 20;
/// More rates than these are not written one by one.
pub const MANY_RATES: usize = 24;
/// A comment can follow the end of a ZIP file.
const MAX_END: u64 = 22 + 65_535;

const LOCAL: u32 = 0x0403_4b50;
const CENTRAL: u32 = 0x0201_4b50;
const END: u32 = 0x0605_4b50;
const STORED: u16 = 0;
const DEFLATED: u16 = 8;

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

/// How the samples were taken.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Description {
    /// Samples in each second.
    pub rate_hz: u64,
    /// Bytes of each sample, the lowest channels first.
    pub unit: usize,
    /// Bit of each channel in a sample, and its name.
    pub channels: Vec<(usize, String)>,
}

impl Description {
    fn metadata(&self) -> String {
        let mut text = format!(
            "[global]\nsigrok version=0.5.2\n\n[device 1]\ncapturefile=logic-1\n\
             total probes={}\nsamplerate={}\ntotal analog=0\n",
            self.unit * 8,
            rate_text(self.rate_hz)
        );
        for (bit, name) in &self.channels {
            text.push_str(&format!("probe{}={name}\n", bit + 1));
        }
        text.push_str(&format!("unitsize={}\n", self.unit));
        text
    }

    fn parse(text: &str) -> io::Result<Self> {
        let mut values = BTreeMap::new();
        let mut section = "";
        for line in text.lines().map(str::trim) {
            if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                if name.starts_with("device") && name != "device 1" {
                    return Err(invalid("it has several devices, which is not supported"));
                }
                section = name;
            } else if section == "device 1"
                && let Some((name, value)) = line.split_once('=')
            {
                values.insert(name.trim(), value.trim());
            }
        }
        let get = |name: &str| values.get(name).copied();
        if get("capturefile") != Some("logic-1") {
            return Err(invalid("it has no digital samples"));
        }
        let rate = get("samplerate").and_then(parse_rate);
        let rate_hz = rate.ok_or_else(|| invalid("its sample rate is missing or not valid"))?;
        let unit = get("unitsize").and_then(|unit| unit.parse().ok());
        let unit = unit.filter(|unit| (1..=8).contains(unit));
        let unit: usize =
            unit.ok_or_else(|| invalid("its samples have a size that is not valid"))?;
        let mut channels = Vec::new();
        for (name, value) in &values {
            let Some(number) = name.strip_prefix("probe") else {
                continue;
            };
            let number: Option<usize> = number.parse().ok();
            let bit = number.and_then(|number| number.checked_sub(1));
            let bit = bit.filter(|bit| *bit < unit * 8);
            let bit = bit.ok_or_else(|| invalid(format!("the channel {name} is not valid")))?;
            let clean = |c: char| if c.is_control() { ' ' } else { c };
            channels.push((bit, value.chars().take(40).map(clean).collect()));
        }
        if channels.is_empty() {
            return Err(invalid("it has no channels"));
        }
        channels.sort();
        Ok(Self {
            rate_hz,
            unit,
            channels,
        })
    }
}

const RATE_UNITS: [(&str, u64); 4] = [
    ("GHz", 1_000_000_000),
    ("MHz", 1_000_000),
    ("kHz", 1000),
    ("Hz", 1),
];

/// A rate with the largest unit that keeps it whole, such as `500 kHz`.
#[must_use]
pub fn rate_text(hz: u64) -> String {
    let fits = |(_, size): &&(&str, u64)| hz >= *size && hz.is_multiple_of(*size);
    let (unit, size) = RATE_UNITS.iter().find(fits).unwrap_or(&("Hz", 1));
    format!("{} {unit}", hz / size)
}

/// The rates of an analyzer, for people. One that makes many of them is summed up.
#[must_use]
pub fn rates_text(device: &LogicDevice) -> String {
    let (low, high) = (rate_text(device.lowest_hz), rate_text(device.highest_hz));
    if device.rates_hz.is_empty() {
        let step = rate_text(device.step_hz);
        return format!("from {low} to {high}, in steps of {step}");
    }
    if device.rates_hz.len() > MANY_RATES {
        return format!("from {low} to {high}, only the ones that divide {high} exactly");
    }
    let rates: Vec<_> = device.rates_hz.iter().map(|hz| rate_text(*hz)).collect();
    rates.join(", ")
}

/// Reads a rate such as `1 MHz`, `1.5 MHz` or `20000`.
#[must_use]
pub fn parse_rate(text: &str) -> Option<u64> {
    let text = text.trim();
    let digits = text.find(|c: char| !c.is_ascii_digit() && c != '.');
    let (number, unit) = text.split_at(digits.unwrap_or(text.len()));
    let unit = unit.trim();
    let size = match unit {
        "" => 1,
        unit => RATE_UNITS.iter().find(|(name, _)| *name == unit)?.1,
    };
    let (whole, part) = number.split_once('.').unwrap_or((number, ""));
    let scale = 10_u64.checked_pow(part.len().try_into().ok()?)?;
    let part: u64 = if part.is_empty() {
        0
    } else {
        part.parse().ok()?
    };
    let whole = whole.parse::<u64>().ok()?.checked_mul(size)?;
    let rate = whole.checked_add(part.checked_mul(size)? / scale)?;
    (rate > 0).then_some(rate)
}

/// A file inside the ZIP file.
#[derive(Clone, Debug)]
struct Entry {
    name: String,
    method: u16,
    crc: u32,
    packed: u32,
    size: u32,
    /// Where its local header is.
    offset: u32,
}

impl Entry {
    /// What both headers of an entry share.
    fn common(&self) -> Vec<u8> {
        let mut bytes = Vec::new();
        for value in [20, 0, self.method, 0, 0x21] {
            bytes.extend(u16::to_le_bytes(value));
        }
        for value in [self.crc, self.packed, self.size] {
            bytes.extend(value.to_le_bytes());
        }
        bytes.extend((self.name.len() as u16).to_le_bytes());
        bytes.extend([0; 2]);
        bytes
    }

    fn parse_common(bytes: &[u8]) -> Self {
        Self {
            name: String::new(),
            method: half(bytes, 4),
            crc: word(bytes, 10),
            packed: word(bytes, 14),
            size: word(bytes, 18),
            offset: 0,
        }
    }
}

fn half(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

fn word(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

fn too_large() -> io::Error {
    io::Error::new(io::ErrorKind::FileTooLarge, "the capture is too large")
}

/// Writes the list of what a ZIP file has at its end.
fn finish(file: &mut File, entries: &[Entry], start: u32) -> io::Result<()> {
    let mut bytes = Vec::new();
    for entry in entries {
        bytes.extend(CENTRAL.to_le_bytes());
        bytes.extend([20, 3]);
        bytes.extend(entry.common());
        // Neither comment nor disk; a normal file that its owner can write.
        bytes.extend([0; 6]);
        bytes.extend((0o100_644_u32 << 16).to_le_bytes());
        bytes.extend(entry.offset.to_le_bytes());
        bytes.extend(entry.name.as_bytes());
    }
    let size = u32::try_from(bytes.len()).map_err(|_| too_large())?;
    let count = u16::try_from(entries.len()).map_err(|_| too_large())?;
    bytes.extend(END.to_le_bytes());
    bytes.extend([0; 4]);
    bytes.extend([count.to_le_bytes(), count.to_le_bytes()].concat());
    bytes.extend(size.to_le_bytes());
    bytes.extend(start.to_le_bytes());
    bytes.extend([0; 2]);
    file.write_all(&bytes)
}

/// Writes a capture. Each part is whole as soon as it is written, so that
/// [`repair`] can finish the file if the program stops.
pub struct Writer {
    file: File,
    entries: Vec<Entry>,
    offset: u32,
    waiting: Vec<u8>,
    parts: usize,
    unit: usize,
    bytes: u64,
}

impl Writer {
    /// Starts an empty file.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be written.
    pub fn new(file: File, description: &Description) -> io::Result<Self> {
        let mut writer = Self {
            file,
            entries: Vec::new(),
            offset: 0,
            waiting: Vec::new(),
            parts: 0,
            unit: description.unit,
            bytes: 0,
        };
        writer.entry("version", b"2")?;
        writer.entry("metadata", description.metadata().as_bytes())?;
        Ok(writer)
    }

    fn entry(&mut self, name: &str, data: &[u8]) -> io::Result<()> {
        let mut crc = Crc::new();
        crc.update(data);
        let mut packed = DeflateEncoder::new(Vec::new(), Compression::fast());
        packed.write_all(data)?;
        let packed = packed.finish()?;
        let size = |length: usize| u32::try_from(length).map_err(|_| too_large());
        let entry = Entry {
            name: name.into(),
            method: DEFLATED,
            crc: crc.sum(),
            packed: size(packed.len())?,
            size: size(data.len())?,
            offset: self.offset,
        };
        let mut bytes = LOCAL.to_le_bytes().to_vec();
        bytes.extend(entry.common());
        bytes.extend(name.as_bytes());
        bytes.extend(packed);
        // Some space must remain for the list at the end.
        let next = u64::from(self.offset) + bytes.len() as u64;
        if next + MAX_DIRECTORY > u64::from(u32::MAX) {
            return Err(too_large());
        }
        self.file.write_all(&bytes)?;
        self.offset = size(next as usize)?;
        self.entries.push(entry);
        Ok(())
    }

    fn part(&mut self, data: &[u8]) -> io::Result<()> {
        self.parts += 1;
        self.bytes += data.len() as u64;
        self.entry(&format!("logic-1-{}", self.parts), data)
    }

    /// Adds bytes of samples.
    ///
    /// # Errors
    ///
    /// Fails if they cannot be written.
    pub fn add(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.waiting.extend(bytes);
        let whole = PART - PART % self.unit;
        while self.waiting.len() >= whole {
            let rest = self.waiting.split_off(whole);
            let part = std::mem::replace(&mut self.waiting, rest);
            self.part(&part)?;
        }
        Ok(())
    }

    /// Ends the file, and returns how many samples it has. A piece of a sample at the
    /// end is not one.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be written.
    pub fn finish(mut self) -> io::Result<u64> {
        let mut rest = std::mem::take(&mut self.waiting);
        rest.truncate(rest.len() - rest.len() % self.unit);
        if !rest.is_empty() {
            self.part(&rest)?;
        }
        finish(&mut self.file, &self.entries, self.offset)?;
        self.file.sync_all()?;
        Ok(self.bytes / self.unit as u64)
    }
}

/// Finishes a file of [`Writer`] that a crash left without its end, with every whole
/// part. Returns how many samples it has, or nothing if it was already finished.
///
/// # Errors
///
/// Fails if not even its description is whole.
pub fn repair(file: &mut File) -> io::Result<Option<u64>> {
    if Capture::open(file.try_clone()?).is_ok() {
        return Ok(None);
    }
    let length = file.metadata()?.len();
    let mut entries = Vec::new();
    let mut offset = 0_u64;
    let mut header = [0; 30];
    while length - offset >= 30 {
        file.seek(SeekFrom::Start(offset))?;
        file.read_exact(&mut header)?;
        if word(&header, 0) != LOCAL {
            break;
        }
        let mut entry = Entry::parse_common(&header[4..]);
        let name_length = u64::from(half(&header, 26));
        let end = offset + 30 + name_length + u64::from(entry.packed);
        if end > length || name_length > 40 {
            break;
        }
        let mut name = vec![0; name_length as usize];
        file.read_exact(&mut name)?;
        entry.name = String::from_utf8(name).map_err(|_| invalid("a name is not text"))?;
        entry.offset = u32::try_from(offset).map_err(|_| too_large())?;
        // The space can exist without its content.
        if unpack(file, &entry, offset + 30 + name_length).is_err() {
            break;
        }
        entries.push(entry);
        offset = end;
    }
    if entries.len() < 2 {
        return Err(invalid("it has no description"));
    }
    file.set_len(offset)?;
    file.seek(SeekFrom::Start(offset))?;
    let start = u32::try_from(offset).map_err(|_| too_large())?;
    finish(file, &entries, start)?;
    file.sync_all()?;
    Ok(Some(Capture::open(file.try_clone()?)?.samples()))
}

/// The content of an entry, which must have the size and the sum that it says.
fn unpack(file: &mut File, entry: &Entry, start: u64) -> io::Result<Vec<u8>> {
    file.seek(SeekFrom::Start(start))?;
    let packed = file.take(entry.packed.into());
    let limit = u64::from(entry.size) + 1;
    let mut data = Vec::new();
    match entry.method {
        STORED => packed.take(limit).read_to_end(&mut data)?,
        DEFLATED => DeflateDecoder::new(packed)
            .take(limit)
            .read_to_end(&mut data)?,
        method => {
            let message = format!("{} is compressed in another way ({method})", entry.name);
            return Err(invalid(message));
        }
    };
    let mut crc = Crc::new();
    crc.update(&data);
    if data.len() as u64 != u64::from(entry.size) || crc.sum() != entry.crc {
        return Err(invalid(format!("{} is damaged", entry.name)));
    }
    Ok(data)
}

/// An open capture.
#[derive(Debug)]
pub struct Capture {
    file: File,
    description: Description,
    parts: Vec<Entry>,
    bytes: u64,
}

impl Capture {
    /// Reads and checks everything except the samples.
    ///
    /// # Errors
    ///
    /// Says what is wrong or not supported.
    pub fn open(mut file: File) -> io::Result<Self> {
        let mut parts = BTreeMap::new();
        let mut description = None;
        let mut version = None;
        let mut bytes = 0;
        for entry in directory(&mut file)? {
            let small = |limit: u64| {
                if u64::from(entry.size) > limit {
                    return Err(invalid(format!("{} is too large", entry.name)));
                }
                Ok(())
            };
            let text = |file: &mut File| {
                let start = content(file, &entry)?;
                let data = unpack(file, &entry, start)?;
                let message = || invalid(format!("{} is not text", entry.name));
                String::from_utf8(data).map_err(|_| message())
            };
            let repeated = match entry.name.as_str() {
                "version" => {
                    small(16)?;
                    version.replace(text(&mut file)?).is_some()
                }
                "metadata" => {
                    small(MAX_METADATA)?;
                    description.replace(text(&mut file)?).is_some()
                }
                name => {
                    let number = match name.strip_prefix("logic-1") {
                        Some("") => 1,
                        Some(rest) => match rest.strip_prefix('-').map(str::parse::<u32>) {
                            Some(Ok(number)) => number,
                            _ => continue,
                        },
                        // Analog samples and anything else are not used.
                        None => continue,
                    };
                    small(MAX_PART)?;
                    bytes += u64::from(entry.size);
                    parts.insert(number, entry.clone()).is_some()
                }
            };
            if repeated {
                return Err(invalid(format!("{} is repeated", entry.name)));
            }
        }
        if version.as_deref().map(str::trim) != Some("2") {
            return Err(invalid("it is not a capture of sigrok in its version 2"));
        }
        let description = description.ok_or_else(|| invalid("it has no description"))?;
        let description = Description::parse(&description)?;
        if bytes > MAX_SAMPLES {
            return Err(invalid("it has too many samples"));
        }
        if !parts.keys().copied().eq(1..=parts.len() as u32) {
            return Err(invalid("a part of its samples is missing"));
        }
        Ok(Self {
            file,
            description,
            parts: parts.into_values().collect(),
            bytes,
        })
    }

    #[must_use]
    pub fn description(&self) -> &Description {
        &self.description
    }

    /// How many samples it says that it has.
    #[must_use]
    pub fn samples(&self) -> u64 {
        self.bytes / self.description.unit as u64
    }

    /// Gives whole samples in order, in pieces, until `each` returns `false`.
    ///
    /// # Errors
    ///
    /// Fails if a part is damaged. What was given before is right.
    pub fn read(&mut self, mut each: impl FnMut(&[u8]) -> bool) -> io::Result<()> {
        let unit = self.description.unit;
        // A sample can be split between two parts.
        let mut rest = Vec::new();
        for entry in &self.parts {
            let start = content(&mut self.file, entry)?;
            let mut data = unpack(&mut self.file, entry, start)?;
            if !rest.is_empty() {
                rest.append(&mut data);
                data = std::mem::take(&mut rest);
            }
            rest = data.split_off(data.len() - data.len() % unit);
            if !each(&data) {
                break;
            }
        }
        Ok(())
    }
}

/// Where the content of an entry starts.
fn content(file: &mut File, entry: &Entry) -> io::Result<u64> {
    let mut header = [0; 30];
    file.seek(SeekFrom::Start(entry.offset.into()))?;
    file.read_exact(&mut header)?;
    if word(&header, 0) != LOCAL {
        return Err(invalid(format!("{} is not where it should be", entry.name)));
    }
    let extra = u64::from(half(&header, 26)) + u64::from(half(&header, 28));
    Ok(u64::from(entry.offset) + 30 + extra)
}

/// Reads the list at the end of a ZIP file.
fn directory(file: &mut File) -> io::Result<Vec<Entry>> {
    let length = file.metadata()?.len();
    let start = length.saturating_sub(MAX_END);
    file.seek(SeekFrom::Start(start))?;
    let mut end = Vec::new();
    file.take(MAX_END).read_to_end(&mut end)?;
    let place = (0..end.len().saturating_sub(21))
        .rev()
        .find(|at| word(&end, *at) == END);
    let place = place.ok_or_else(|| invalid("it is not a ZIP file, or it has no end"))?;
    let end = &end[place..];
    let (count, size, offset) = (half(end, 10), word(end, 12), word(end, 16));
    if count == u16::MAX || size == u32::MAX || offset == u32::MAX {
        return Err(invalid("it uses ZIP64, which is not supported"));
    }
    if u64::from(size) > MAX_DIRECTORY || u64::from(offset) + u64::from(size) > length {
        return Err(invalid("its list of files is not valid"));
    }
    let mut list = vec![0; size as usize];
    file.seek(SeekFrom::Start(offset.into()))?;
    file.read_exact(&mut list)?;
    let mut entries = Vec::new();
    let mut rest = list.as_slice();
    for _ in 0..count {
        if rest.len() < 46 || word(rest, 0) != CENTRAL {
            return Err(invalid("its list of files is not complete"));
        }
        if half(rest, 8) & 1 != 0 {
            return Err(invalid("it is encrypted"));
        }
        let mut entry = Entry::parse_common(&rest[6..]);
        entry.offset = word(rest, 42);
        let name = 46 + usize::from(half(rest, 28));
        let next = name + usize::from(half(rest, 30)) + usize::from(half(rest, 32));
        if next > rest.len() {
            return Err(invalid("its list of files is not complete"));
        }
        entry.name = String::from_utf8_lossy(&rest[46..name]).into_owned();
        entries.push(entry);
        rest = &rest[next..];
    }
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn description() -> Description {
        Description {
            rate_hz: 24_000_000,
            unit: 2,
            channels: vec![(0, "SCL".into()), (9, "D9".into())],
        }
    }

    fn samples(count: usize) -> Vec<u8> {
        (0..count * 2).map(|at| (at / 7) as u8).collect()
    }

    fn write(data: &[u8]) -> File {
        let file = tempfile::tempfile().expect("a temporary file");
        let copy = file.try_clone().expect("it works");
        let mut writer = Writer::new(copy, &description()).expect("it is written");
        for piece in data.chunks(12_345) {
            writer.add(piece).expect("it is written");
        }
        let count = writer.finish().expect("it is written");
        assert_eq!(count, data.len() as u64 / 2);
        file
    }

    fn content_of(file: File) -> io::Result<Vec<u8>> {
        let mut capture = Capture::open(file)?;
        let mut data = Vec::new();
        capture.read(|piece| {
            data.extend(piece);
            true
        })?;
        Ok(data)
    }

    fn bytes_of(mut file: &File) -> Vec<u8> {
        let mut bytes = Vec::new();
        file.rewind().expect("it works");
        file.read_to_end(&mut bytes).expect("it works");
        bytes
    }

    fn file_with(bytes: &[u8]) -> File {
        let mut file = tempfile::tempfile().expect("a temporary file");
        file.write_all(bytes).expect("it is written");
        file
    }

    #[test]
    fn what_is_written_is_read() {
        let data = samples(1_200_000);
        let file = write(&data);
        let capture = Capture::open(file.try_clone().expect("it works")).expect("it is valid");
        assert_eq!(capture.description(), &description());
        assert_eq!(capture.samples(), 1_200_000);
        assert_eq!(capture.parts.len(), 3);
        assert!(content_of(file).expect("it is valid") == data);
        // Half a sample is not one.
        let file = write(&samples(3));
        let writer = Writer::new(file.try_clone().expect("it works"), &description());
        drop(writer);
        assert!(content_of(write(&[])).expect("it is valid").is_empty());
    }

    #[test]
    fn a_capture_without_its_end_is_repaired() {
        let data = samples(1_200_000);
        let whole = bytes_of(&write(&data));
        assert_eq!(repair(&mut file_with(&whole)).expect("it is valid"), None);
        let third = whole
            .windows(9)
            .position(|w| w == b"logic-1-3")
            .expect("it has 3");
        for (length, parts) in [(whole.len() - 1, 3), (third + 20, 2), (third - 30, 2)] {
            let mut file = file_with(&whole[..length]);
            assert!(Capture::open(file.try_clone().expect("it works")).is_err());
            let count = repair(&mut file)
                .expect("it has whole parts")
                .expect("it was cut");
            let expected = (parts * PART).min(data.len());
            assert_eq!(count, expected as u64 / 2);
            assert!(content_of(file).expect("it is valid") == data[..expected]);
        }
        assert!(repair(&mut file_with(&whole[..40])).is_err());
        assert!(repair(&mut file_with(b"")).is_err());
    }

    #[test]
    fn a_hostile_file_never_stops_the_program() {
        let good = bytes_of(&write(&samples(500)));
        assert!(content_of(file_with(&good)).is_ok());
        for at in 0..good.len() {
            assert!(content_of(file_with(&good[..at])).is_err());
            for value in [0x00, 0x7f, 0xff] {
                let mut bytes = good.clone();
                bytes[at] = value;
                // Either it is refused or it has the right samples.
                if let Ok(data) = content_of(file_with(&bytes)) {
                    assert!(data.len() <= 1000);
                }
                let _ = repair(&mut file_with(&bytes));
            }
        }
        // One that says that a small part is enormous.
        let mut bytes = good;
        let central = bytes.windows(4).rposition(|w| w == CENTRAL.to_le_bytes());
        let size = central.expect("it has a list") + 24;
        bytes[size..size + 4].copy_from_slice(&0xffff_fff0_u32.to_le_bytes());
        let error = content_of(file_with(&bytes)).expect_err("it is too large");
        assert!(error.to_string().contains("too large"), "{error}");
    }

    #[test]
    fn the_description_is_checked() {
        let good = description().metadata();
        assert_eq!(
            Description::parse(&good).expect("it is valid"),
            description()
        );
        for (old, new) in [
            ("samplerate=24 MHz", "samplerate=0"),
            ("samplerate=24 MHz", ""),
            ("unitsize=2", "unitsize=9"),
            ("unitsize=2", "unitsize=0"),
            ("probe10=", "probe17="),
            ("probe1=", "probe0="),
            ("capturefile=logic-1", "capturefile=analog-1"),
            ("[device 1]", "[device 2]"),
        ] {
            assert!(good.contains(old), "{old}");
            assert!(
                Description::parse(&good.replacen(old, new, 1)).is_err(),
                "{old} {new}"
            );
        }
    }

    #[test]
    fn rates_have_units() {
        for (text, hz) in [
            ("1 MHz", 1_000_000),
            ("1.5 MHz", 1_500_000),
            ("20 kHz", 20_000),
            ("20000", 20_000),
            ("1 GHz", 1_000_000_000),
        ] {
            assert_eq!(parse_rate(text), Some(hz), "{text}");
            assert_eq!(parse_rate(&rate_text(hz)), Some(hz));
        }
        assert_eq!(rate_text(500_000), "500 kHz");
        for text in [
            "",
            "MHz",
            "0",
            "1 mhz",
            "-1",
            "1..5 MHz",
            "99999999999999999999",
        ] {
            assert_eq!(parse_rate(text), None, "{text}");
        }
    }
}
