// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! CAN frames: their form in live data and recordings, filters and statistics.
//!
//! ```
//! use interpres_decoders::can::{Filter, parse_candump};
//!
//! let line = "(1700000000.250000) can0 18FEEE00#6EFFFFFFFFFFFFFF";
//! let (time_ns, interface, frame) = parse_candump(line).expect("it is a frame");
//! assert_eq!((time_ns, interface), (1_700_000_000_250_000_000, "can0"));
//! assert!(frame.is_extended());
//! assert_eq!(frame.data()[0], 0x6e);
//!
//! let filter: Filter = "18FEEE00/1FFFFFFF".parse().expect("it is a filter");
//! assert!(filter.accepts(&frame));
//! ```

use alloc::collections::BTreeMap;
use alloc::{format, string::String, vec::Vec};
use core::fmt::Write as _;

const EXTENDED: u32 = 0x8000_0000;
const REMOTE: u32 = 0x4000_0000;
const ERROR: u32 = 0x2000_0000;
const EXTENDED_MASK: u32 = 0x1fff_ffff;
const STANDARD_MASK: u32 = 0x7ff;

/// A frame as the kernel delivers it.
#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd)]
pub struct Frame {
    /// Identifier with the flags of the kernel in its three upper bits.
    raw_id: u32,
    length: u8,
    data: [u8; 8],
}

impl Frame {
    /// Joins an identifier with its flags and up to eight bytes.
    #[must_use]
    pub fn new(raw_id: u32, bytes: &[u8]) -> Option<Self> {
        let mut data = [0; 8];
        data.get_mut(..bytes.len())?.copy_from_slice(bytes);
        let length = u8::try_from(bytes.len()).ok()?;
        Some(Self {
            raw_id,
            length,
            data,
        })
    }

    /// Reads the `can_frame` structure of the kernel.
    #[must_use]
    pub fn from_kernel(bytes: &[u8]) -> Option<Self> {
        let bytes: &[u8; 16] = bytes.try_into().ok()?;
        let (id, rest) = bytes.split_first_chunk::<4>()?;
        let raw_id = u32::from_ne_bytes(*id);
        let length = rest[0];
        if length > 8 {
            return None;
        }
        let mut data = [0; 8];
        // A remote frame has a length, but no data.
        if raw_id & (REMOTE | ERROR) != REMOTE {
            let used = usize::from(length);
            data[..used].copy_from_slice(&rest[4..4 + used]);
        }
        Some(Self {
            raw_id,
            length,
            data,
        })
    }

    /// The identifier, without the marks of its kind.
    #[must_use]
    pub fn id(&self) -> u32 {
        let mask = if self.is_extended() || self.is_error() {
            EXTENDED_MASK
        } else {
            STANDARD_MASK
        };
        self.raw_id & mask
    }

    /// Whether the identifier has 29 bits.
    #[must_use]
    pub fn is_extended(&self) -> bool {
        self.raw_id & EXTENDED != 0
    }

    /// Whether it asks for data instead of having it.
    #[must_use]
    pub fn is_remote(&self) -> bool {
        !self.is_error() && self.raw_id & REMOTE != 0
    }

    /// Whether it is a report of the controller, and not traffic.
    #[must_use]
    pub fn is_error(&self) -> bool {
        self.raw_id & ERROR != 0
    }

    /// Bytes of data, or the ones that a remote frame asks for.
    #[must_use]
    pub fn length(&self) -> u8 {
        self.length
    }

    /// The bytes. A remote frame has none.
    #[must_use]
    pub fn data(&self) -> &[u8] {
        if self.is_remote() {
            &[]
        } else {
            &self.data[..usize::from(self.length)]
        }
    }

    /// The data of a stream record: identifier with flags, length and data.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut bytes = self.raw_id.to_le_bytes().to_vec();
        bytes.push(self.length);
        bytes.extend(self.data());
        bytes
    }

    /// Reads the data of a stream record.
    #[must_use]
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        let (id, rest) = bytes.split_first_chunk::<4>()?;
        let (length, data) = rest.split_first()?;
        let mut frame = Self::new(u32::from_le_bytes(*id), data)?;
        let expected = if frame.is_remote() { 0 } else { *length };
        if *length > 8 || frame.length != expected {
            return None;
        }
        frame.length = *length;
        Some(frame)
    }

    /// The identifier as `can-utils` writes it: its number of digits tells whether
    /// it is extended.
    #[must_use]
    pub fn id_text(&self) -> String {
        if self.is_error() {
            format!("{:08X}", ERROR | self.id())
        } else if self.is_extended() {
            format!("{:08X}", self.id())
        } else {
            format!("{:03X}", self.id())
        }
    }

    /// The frame as in a log of `candump`, such as `123#DEADBEEF`.
    #[must_use]
    pub fn text(&self) -> String {
        let mut text = self.id_text() + "#";
        if self.is_remote() {
            text.push('R');
            if self.length > 0 {
                text.push(char::from(b'0' + self.length));
            }
        }
        for byte in self.data() {
            // Writing to a `String` cannot fail.
            let _ = write!(text, "{byte:02X}");
        }
        text
    }

    /// What an error report says, from `linux/can/error.h`. Nothing if it is
    /// traffic.
    #[must_use]
    pub fn error_text(&self) -> Option<String> {
        const CLASSES: [(u32, &str); 9] = [
            (0x001, "a transmission took too long"),
            (0x002, "arbitration was lost"),
            (0x004, "the controller has a problem"),
            (0x008, "a frame is wrong"),
            (0x010, "the transceiver has a problem"),
            (0x020, "nobody acknowledged a frame"),
            (0x040, "the controller left the bus"),
            (0x080, "bus error"),
            (0x100, "the controller was restarted"),
        ];
        if !self.is_error() {
            return None;
        }
        let class = self.id();
        let mut parts: Vec<_> = CLASSES
            .iter()
            .filter(|(bit, _)| class & bit != 0)
            .map(|(_, text)| *text)
            .collect();
        if class & 0x004 != 0 && self.data[1] & 0x01 != 0 {
            parts.push("it lost frames");
        }
        if class & 0x008 != 0 && self.data[2] & 0x04 != 0 {
            parts.push("wrong bit stuffing, which a wrong speed causes");
        }
        if parts.is_empty() {
            parts.push("unknown error");
        }
        Some(parts.join(", "))
    }

    /// Whether the controller lost frames because nobody took them in time.
    #[must_use]
    pub fn controller_overflowed(&self) -> bool {
        self.is_error() && self.id() & 0x004 != 0 && self.data[1] & 0x01 != 0
    }
}

/// One line of a `candump` log. The format has microseconds.
#[must_use]
pub fn candump_line(time_ns: u64, interface: &str, frame: &Frame) -> String {
    let us = time_ns / 1000;
    let (seconds, rest) = (us / 1_000_000, us % 1_000_000);
    format!("({seconds:010}.{rest:06}) {interface} {}\n", frame.text())
}

/// Reads a line of a `candump` log: nanoseconds, interface and frame.
#[must_use]
pub fn parse_candump(line: &str) -> Option<(u64, &str, Frame)> {
    let mut parts = line.split_whitespace();
    let time = parts.next()?.strip_prefix('(')?.strip_suffix(')')?;
    let (seconds, us) = time.split_once('.')?;
    if us.len() != 6 {
        return None;
    }
    let us = seconds.parse::<u64>().ok()?.checked_mul(1_000_000)? + us.parse::<u64>().ok()?;
    let interface = parts.next()?;
    let (id, data) = parts.next()?.split_once('#')?;
    let number = u32::from_str_radix(id, 16).ok()?;
    let raw_id = match id.len() {
        3 if number <= STANDARD_MASK => number,
        8 if number & ERROR != 0 => number & (ERROR | EXTENDED_MASK),
        8 if number <= EXTENDED_MASK => number | EXTENDED,
        _ => return None,
    };
    let frame = if let Some(length) = data.strip_prefix('R') {
        let length = if length.is_empty() { "0" } else { length };
        let mut frame = Frame::new(raw_id | REMOTE, &[])?;
        frame.length = length.parse().ok().filter(|length| *length <= 8)?;
        frame
    } else {
        if data.len() % 2 != 0 || !data.is_ascii() {
            return None;
        }
        let bytes: Option<Vec<u8>> = (0..data.len())
            .step_by(2)
            .map(|at| u8::from_str_radix(&data[at..at + 2], 16).ok())
            .collect();
        Frame::new(raw_id, &bytes?)?
    };
    Some((us.checked_mul(1000)?, interface, frame))
}

/// Which identifiers to show.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Filter {
    id: u32,
    mask: u32,
    extended: bool,
}

impl core::str::FromStr for Filter {
    type Err = String;

    /// Reads `123`, `18FEF100` or, with the bits to compare, `18FE0000/1FFF0000`.
    /// As in `candump`, eight digits mean an extended identifier.
    fn from_str(text: &str) -> Result<Self, String> {
        let (id, mask) = text.split_once('/').unwrap_or((text, "1FFFFFFF"));
        let number = |digits: &str| {
            u32::from_str_radix(digits, 16)
                .ok()
                .filter(|_| digits.len() <= 8)
                .ok_or_else(|| format!("`{digits}` is not hexadecimal"))
        };
        let extended = id.len() == 8;
        let filter = Self {
            id: number(id)?,
            mask: number(mask)?,
            extended,
        };
        let limit = if extended {
            EXTENDED_MASK
        } else {
            STANDARD_MASK
        };
        if filter.id > limit {
            return Err(format!(
                "`{id}` is not an identifier: write 3 digits, or 8 if it is extended"
            ));
        }
        Ok(filter)
    }
}

impl Filter {
    /// Error reports always pass, since they are about all the traffic.
    #[must_use]
    pub fn accepts(&self, frame: &Frame) -> bool {
        frame.is_error()
            || self.extended == frame.is_extended() && (frame.id() ^ self.id) & self.mask == 0
    }
}

/// Different extended identifiers with their own statistics.
const MAX_EXTENDED: usize = 4096;

/// Activity of one identifier.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Activity {
    /// Frames that were received.
    pub count: u64,
    /// When the first one arrived, in nanoseconds.
    pub first_ns: u64,
    /// When the last one arrived, in nanoseconds.
    pub last_ns: u64,
    /// The last one.
    pub last: Frame,
}

impl Activity {
    /// Average time between frames, once there are two.
    #[must_use]
    pub fn period_ns(&self) -> Option<u64> {
        let intervals = self.count.checked_sub(1).filter(|count| *count > 0)?;
        Some(self.last_ns.saturating_sub(self.first_ns) / intervals)
    }
}

/// What was received on a bus, by identifier.
#[derive(Clone, Debug, Default)]
pub struct Statistics {
    by_id: BTreeMap<(bool, u32), Activity>,
    extended: usize,
    frames: u64,
    errors: u64,
    unlisted: u64,
}

impl Statistics {
    /// Counts a frame that arrived at a time in nanoseconds.
    pub fn add(&mut self, time_ns: u64, frame: &Frame) {
        if frame.is_error() {
            self.errors += 1;
            return;
        }
        self.frames += 1;
        let key = (frame.is_extended(), frame.id());
        if let Some(activity) = self.by_id.get_mut(&key) {
            activity.count += 1;
            activity.last_ns = time_ns;
            activity.last = *frame;
            return;
        }
        if frame.is_extended() {
            if self.extended >= MAX_EXTENDED {
                self.unlisted += 1;
                return;
            }
            self.extended += 1;
        }
        let activity = Activity {
            count: 1,
            first_ns: time_ns,
            last_ns: time_ns,
            last: *frame,
        };
        self.by_id.insert(key, activity);
    }

    /// Identifiers in order, first the standard ones. They stay after they stop
    /// appearing.
    pub fn activities(&self) -> impl Iterator<Item = &Activity> {
        self.by_id.values()
    }

    /// Frames, without counting error reports.
    #[must_use]
    pub fn frames(&self) -> u64 {
        self.frames
    }

    /// Reports of errors, which are not frames.
    #[must_use]
    pub fn errors(&self) -> u64 {
        self.errors
    }

    /// Frames of identifiers that did not fit in the table.
    #[must_use]
    pub fn unlisted(&self) -> u64 {
        self.unlisted
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(raw_id: u32, data: &[u8]) -> Frame {
        Frame::new(raw_id, data).expect("it is valid")
    }

    /// The structure of `linux/can.h`.
    fn kernel(id: u32, length: u8, data: [u8; 8]) -> Vec<u8> {
        let mut bytes = id.to_ne_bytes().to_vec();
        bytes.extend([length, 0xaa, 0xbb, 0]);
        bytes.extend(data);
        bytes
    }

    #[test]
    fn frames_of_the_kernel_are_written_like_candump() {
        let data = [0xde, 0xad, 0xbe, 0xef, 5, 6, 7, 8];
        for (id, length, text) in [
            (0x123, 4, "123#DEADBEEF"),
            (0x001, 0, "001#"),
            (0x98fe_f100, 8, "18FEF100#DEADBEEF05060708"),
            // The same number is another identifier when it is extended.
            (0x8000_0123, 1, "00000123#DE"),
            (0x4000_0123, 0, "123#R"),
            (0xc000_0123, 8, "00000123#R8"),
            (0x2000_0088, 8, "20000088#DEADBEEF05060708"),
        ] {
            let frame = Frame::from_kernel(&kernel(id, length, data)).expect("it is valid");
            assert_eq!(frame.text(), text);
            assert_eq!(Frame::decode(&frame.encode()), Some(frame), "{text}");
            let line = candump_line(1_436_509_052_249_713_999, "can0", &frame);
            assert_eq!(line, format!("(1436509052.249713) can0 {text}\n"));
            let parsed = parse_candump(&line).expect("it is its own format");
            assert_eq!(parsed, (1_436_509_052_249_713_000, "can0", frame));
        }
        assert_eq!(Frame::from_kernel(&kernel(1, 9, data)), None);
        assert_eq!(Frame::from_kernel(&[0; 72]), None, "that is CAN FD");
    }

    #[test]
    fn damaged_lines_and_records_are_not_frames() {
        for line in [
            "",
            "(1.5) can0 123#00",
            "(1.000000) can0",
            "(1.000000) can0 123",
            "(1.000000) can0 123#0",
            "(1.000000) can0 1234#00",
            "(1.000000) can0 800#00",
            "(1.000000) can0 123#000000000000000000",
            "(1.000000) can0 123#R9",
            "(1.000000) can0 123##100",
        ] {
            assert_eq!(parse_candump(line), None, "{line}");
        }
        for bytes in [
            &[][..],
            &[1, 0, 0, 0],
            &[1, 0, 0, 0, 2, 5],
            &[1, 0, 0, 0, 0, 5],
        ] {
            assert_eq!(Frame::decode(bytes), None);
        }
    }

    #[test]
    fn filters_separate_standard_and_extended() {
        let filter = |text: &str| text.parse::<Filter>().expect("it is valid");
        let (standard, extended) = (frame(0x123, &[]), frame(0x8000_0123, &[]));
        assert!(filter("123").accepts(&standard) && !filter("123").accepts(&extended));
        assert!(!filter("00000123").accepts(&standard) && filter("00000123").accepts(&extended));
        let family = filter("18FE0000/1FFF0000");
        assert!(family.accepts(&frame(0x98fe_f100, &[])));
        assert!(!family.accepts(&frame(0x98ff_f100, &[])));
        assert!(filter("123").accepts(&frame(0x2000_0080, &[0; 8])));
        for wrong in ["", "xyz", "800", "123456789", "FFFFFFFF", "123/xyz"] {
            assert!(wrong.parse::<Filter>().is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_silent_identifier_stays_in_the_statistics() {
        let mut statistics = Statistics::default();
        for number in 0..5 {
            statistics.add(number * 100_000_000, &frame(0x100, &[number as u8]));
        }
        statistics.add(900_000_000, &frame(0x200, &[]));
        statistics.add(900_000_001, &frame(0x2000_0080, &[0; 8]));
        let all: Vec<_> = statistics.activities().collect();
        assert_eq!(
            (statistics.frames(), statistics.errors(), all.len()),
            (6, 1, 2)
        );
        assert_eq!((all[0].count, all[0].last_ns), (5, 400_000_000));
        assert_eq!(all[0].period_ns(), Some(100_000_000));
        assert_eq!(all[0].last.data(), [4]);
        assert_eq!(all[1].period_ns(), None);
    }

    #[test]
    fn too_many_extended_identifiers_are_counted_apart() {
        let mut statistics = Statistics::default();
        for id in 0..5000 {
            statistics.add(1, &frame(0x8000_0000 | id, &[]));
        }
        for id in 0..=0x7ff {
            statistics.add(1, &frame(id, &[]));
        }
        assert_eq!(statistics.activities().count(), MAX_EXTENDED + 0x800);
        assert_eq!(statistics.unlisted(), 5000 - MAX_EXTENDED as u64);
        assert_eq!(statistics.frames(), 5000 + 0x800);
    }

    #[test]
    fn error_reports_are_explained() {
        let error = frame(0x2000_0008, &[0, 0, 4, 0, 0, 0, 0, 0]);
        let text = error.error_text().expect("it is an error");
        assert!(text.contains("wrong speed"), "{text}");
        assert!(!error.controller_overflowed() && !error.is_remote());
        assert!(frame(0x2000_0004, &[0, 1, 0, 0, 0, 0, 0, 0]).controller_overflowed());
        assert_eq!(frame(0x123, &[]).error_text(), None);
    }
}
