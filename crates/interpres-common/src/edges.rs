// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Edges of GPIO lines: the files of the sessions, and what they add up to. It touches
//! no hardware.
//!
//! The time of an edge is when it reached the computer, so nothing here calculates a
//! duration or a frequency.

use std::{
    collections::BTreeMap,
    io::{self, BufRead, Write},
};

use interpres_client::{EdgeEvent, EdgeRecord};
use jiff::{Timestamp, tz::TimeZone};

/// First line of a file.
pub const HEADER: &str = "time,line,event,lost";

/// One line of a file.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Stored {
    Edge {
        /// When it reached the computer.
        time: String,
        line: u32,
        rising: bool,
        /// Edges of the same line that Linux dropped before this one.
        lost: u64,
    },
    /// Times that the bridge had no room since the last time that it was asked.
    BridgeLost { time: String, times: u64 },
    /// Edges that the disk had no time for.
    NotStored { time: String, edges: u64 },
}

fn date(time_ns: u64) -> io::Result<String> {
    let time = Timestamp::from_nanosecond(time_ns.into()).map_err(io::Error::other)?;
    let time = time.to_zoned_datetime(TimeZone::system());
    Ok(crate::session::timestamp(&time))
}

/// Writes a record that arrived at `time_ns`, nanoseconds since 1970.
///
/// # Errors
///
/// Fails if it cannot be written.
pub fn write(output: &mut impl Write, time_ns: u64, record: &EdgeRecord) -> io::Result<()> {
    let time = date(time_ns)?;
    let EdgeRecord { event, line, lost } = record;
    match event {
        EdgeEvent::Rising => writeln!(output, "{time},{line},rising,{lost}"),
        EdgeEvent::Falling => writeln!(output, "{time},{line},falling,{lost}"),
        EdgeEvent::BridgeLost => writeln!(output, "{time},,bridge_lost,{lost}"),
    }
}

/// Writes that some edges before `time_ns` could not wait for the disk.
///
/// # Errors
///
/// Fails if it cannot be written.
pub fn write_not_stored(output: &mut impl Write, time_ns: u64, edges: u64) -> io::Result<()> {
    writeln!(output, "{},,not_stored,{edges}", date(time_ns)?)
}

fn parse(line: &str) -> Option<Stored> {
    let mut fields = line.split(',');
    let time = fields.next().filter(|time| !time.is_empty())?.to_owned();
    let (number, event) = (fields.next()?, fields.next()?);
    let lost = fields.next()?.parse().ok()?;
    if fields.next().is_some() {
        return None;
    }
    Some(match event {
        "rising" | "falling" => Stored::Edge {
            time,
            line: number.parse().ok()?,
            rising: event == "rising",
            lost,
        },
        "bridge_lost" if number.is_empty() => Stored::BridgeLost { time, times: lost },
        "not_stored" if number.is_empty() => Stored::NotStored { time, edges: lost },
        _ => return None,
    })
}

/// Reads the whole lines of a file and gives each one. Returns the bytes until the end
/// of the last one: what follows was cut.
///
/// # Errors
///
/// Fails if it cannot be read or a whole line is not valid.
pub fn read(mut input: impl BufRead, mut each: impl FnMut(Stored)) -> io::Result<u64> {
    // Longer than any line that this program writes.
    const LONGEST: u64 = 256;
    let mut line = String::new();
    let mut whole = 0;
    for number in 1.. {
        line.clear();
        io::Read::take(&mut input, LONGEST).read_line(&mut line)?;
        let Some(text) = line.strip_suffix('\n') else {
            // One that is too long is not valid, instead of cut.
            if line.len() as u64 == LONGEST {
                return Err(invalid(number));
            }
            break;
        };
        if number == 1 {
            if text != HEADER {
                return Err(invalid(number));
            }
        } else {
            each(parse(text).ok_or_else(|| invalid(number))?);
        }
        whole += line.len() as u64;
    }
    Ok(whole)
}

fn invalid(number: u64) -> io::Error {
    let message = format!("line {number} of the edges is not valid");
    io::Error::new(io::ErrorKind::InvalidData, message)
}

/// The edges of one line.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct LineEdges {
    pub rising: u64,
    pub falling: u64,
    /// Edges that Linux dropped.
    pub lost: u64,
}

/// What some edges add up to.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Totals {
    pub lines: BTreeMap<u32, LineEdges>,
    /// Times that the bridge lost some. Nobody knows how many.
    pub bridge_lost: u64,
}

impl Totals {
    /// Of these lines, without any edge yet.
    #[must_use]
    pub fn of(lines: &[u32]) -> Self {
        Self {
            lines: lines
                .iter()
                .map(|line| (*line, LineEdges::default()))
                .collect(),
            bridge_lost: 0,
        }
    }

    pub fn add(&mut self, record: &EdgeRecord) {
        if record.event == EdgeEvent::BridgeLost {
            self.bridge_lost += record.lost;
            return;
        }
        let own = self.lines.entry(record.line).or_default();
        own.lost += record.lost;
        match record.event {
            EdgeEvent::Rising => own.rising += 1,
            _ => own.falling += 1,
        }
    }

    /// Edges that arrived.
    #[must_use]
    pub fn edges(&self) -> u64 {
        self.lines
            .values()
            .map(|own| own.rising + own.falling)
            .sum()
    }

    /// Edges that Linux dropped.
    #[must_use]
    pub fn lost(&self) -> u64 {
        self.lines.values().map(|own| own.lost).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(event: EdgeEvent, line: u32, lost: u64) -> EdgeRecord {
        EdgeRecord { event, line, lost }
    }

    fn file() -> Vec<u8> {
        let mut file = format!("{HEADER}\n").into_bytes();
        let time = 1_798_000_000_123_456_789;
        for record in [
            record(EdgeEvent::Rising, 2, 0),
            record(EdgeEvent::BridgeLost, 0, 3),
            record(EdgeEvent::Falling, 21, 20),
        ] {
            write(&mut file, time, &record).expect("it is written");
        }
        write_not_stored(&mut file, time, 7).expect("it is written");
        file
    }

    #[test]
    fn a_file_is_read_as_it_was_written() {
        let file = file();
        let mut found = Vec::new();
        let whole = read(&*file, |stored| found.push(stored)).expect("it is valid");
        assert_eq!(whole, file.len() as u64);
        assert_eq!(found.len(), 4);
        let Stored::Edge { time, .. } = &found[0] else {
            panic!("{found:?}");
        };
        assert!(time.contains(".123456"), "{time}");
        let time = time.clone();
        assert_eq!(
            found,
            [
                Stored::Edge {
                    time: time.clone(),
                    line: 2,
                    rising: true,
                    lost: 0
                },
                Stored::BridgeLost {
                    time: time.clone(),
                    times: 3
                },
                Stored::Edge {
                    time: time.clone(),
                    line: 21,
                    rising: false,
                    lost: 20
                },
                Stored::NotStored { time, edges: 7 },
            ]
        );
    }

    #[test]
    fn only_whole_lines_count() {
        let file = file();
        let last = file[..file.len() - 1]
            .iter()
            .rposition(|byte| *byte == b'\n')
            .expect("it has lines");
        for cut in last + 1..file.len() {
            let mut count = 0;
            let whole = read(&file[..cut], |_| count += 1).expect("it is cut");
            assert_eq!((whole, count), (last as u64 + 1, 3));
        }
        assert_eq!(read(&b""[..], |_| {}).expect("it is empty"), 0);
    }

    #[test]
    fn what_is_not_an_edge_is_rejected() {
        for wrong in [
            "",
            "a,2,rising",
            "a,2,up,0",
            "a,,rising,0",
            "a,2,bridge_lost,1",
            ",2,rising,0",
        ] {
            let text = format!("{HEADER}\n{wrong}\n");
            let error = read(text.as_bytes(), |_| {}).expect_err("it is not valid");
            assert!(error.to_string().contains("line 2"), "{wrong}: {error}");
        }
        assert!(read(&b"sweep,part\n"[..], |_| {}).is_err());
        assert!(read(&[b'x'; 1000][..], |_| {}).is_err());
    }

    #[test]
    fn each_loss_has_its_own_total() {
        let mut totals = Totals::of(&[2, 3]);
        totals.add(&record(EdgeEvent::Rising, 2, 0));
        totals.add(&record(EdgeEvent::Falling, 2, 5));
        totals.add(&record(EdgeEvent::BridgeLost, 0, 2));
        assert_eq!(
            (totals.edges(), totals.lost(), totals.bridge_lost),
            (2, 5, 2)
        );
        assert_eq!(totals.lines[&3], LineEdges::default());
    }
}
