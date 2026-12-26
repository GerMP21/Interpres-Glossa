// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Spectra of radio: what `rtl_power` prints, what stood out, and the files of the
//! sessions. It touches no hardware.
//!
//! The levels are relative. `rtl_power` calls them dBm in its help, but nothing
//! calibrates them.

use std::io::{self, BufRead, Write};

use interpres_client::{SpectrumPart, SpectrumPeak, SpectrumSweep};
use jiff::{Timestamp, tz::TimeZone};

/// First line of a file.
pub const HEADER: &str = "sweep,part,parts,time,low_hz,step_hz,samples,levels_db";
/// How much a level must be over the median to be a peak.
pub const STANDS_OUT_DB: f32 = 6.0;
/// Most peaks that are listed.
pub const MAX_PEAKS: usize = 10;
/// Most levels of a sweep that are accepted. They have to fit in a packet of a stream.
const MAX_LEVELS: usize = 16_384;

/// Joins the lines of `rtl_power`, which prints one for each tuning, into sweeps.
#[derive(Debug)]
pub struct Assembler {
    low_hz: u64,
    high_hz: u64,
    /// Frequency where the next part must start.
    next_hz: u64,
    time: String,
    parts: Vec<SpectrumPart>,
    number: u32,
    cut: u32,
}

impl Assembler {
    #[must_use]
    pub fn new(low_hz: u64, high_hz: u64) -> Self {
        Self {
            low_hz,
            high_hz,
            next_hz: low_hz,
            time: String::new(),
            parts: Vec::new(),
            number: 0,
            cut: 0,
        }
    }

    /// Adds a line, and returns the sweep that it completes.
    ///
    /// # Errors
    ///
    /// Fails if the line is not understood or is not what was asked for.
    pub fn add(&mut self, line: &str) -> Result<Option<SpectrumSweep>, String> {
        let (time, part, end_hz) = parse(line)?;
        let near = |a: u64, b: u64| a.abs_diff(b) as f64 <= part.step_hz.max(10.0);
        // Another sweep started before the end of the last one.
        if !self.parts.is_empty() && time != self.time {
            self.discard();
        }
        if !near(part.low_hz, self.next_hz) {
            return Err(format!(
                "it gave {} Hz instead of {} Hz",
                part.low_hz, self.next_hz
            ));
        }
        let levels: usize = self.parts.iter().map(|part| part.levels.len()).sum();
        if levels + part.levels.len() > MAX_LEVELS {
            return Err("it gave too many levels".into());
        }
        let last = near(end_hz, self.high_hz);
        self.time = time;
        self.next_hz = end_hz;
        self.parts.push(part);
        if !last {
            return Ok(None);
        }
        self.number += 1;
        self.next_hz = self.low_hz;
        Ok(Some(SpectrumSweep {
            number: self.number,
            parts: std::mem::take(&mut self.parts),
        }))
    }

    /// Forgets a sweep that has only some parts, and counts it.
    pub fn discard(&mut self) {
        if !self.parts.is_empty() {
            self.parts.clear();
            self.cut += 1;
        }
        self.next_hz = self.low_hz;
    }

    /// Whole sweeps until now.
    #[must_use]
    pub fn number(&self) -> u32 {
        self.number
    }

    /// Sweeps without all their parts, with the one that is arriving.
    #[must_use]
    pub fn cut(&self) -> u32 {
        self.cut + u32::from(!self.parts.is_empty())
    }
}

/// The time, the levels and the last frequency of a line.
fn parse(line: &str) -> Result<(String, SpectrumPart, u64), String> {
    let wrong = || {
        let start: String = line.chars().filter(|c| !c.is_control()).take(60).collect();
        format!("its answer was not understood: {start}")
    };
    let mut fields = line.trim_end().split(',').map(str::trim);
    let mut next = || fields.next().ok_or_else(wrong);
    let time = format!("{} {}", next()?, next()?);
    let low_hz: u64 = next()?.parse().map_err(|_| wrong())?;
    let high_hz: u64 = next()?.parse().map_err(|_| wrong())?;
    let step_hz: f64 = next()?.parse().map_err(|_| wrong())?;
    let samples: u32 = next()?.parse().map_err(|_| wrong())?;
    if high_hz <= low_hz || !step_hz.is_finite() || step_hz < 1.0 {
        return Err(wrong());
    }
    let mut levels = Vec::new();
    for field in fields {
        let level: f32 = field.parse().map_err(|_| wrong())?;
        if !level.is_finite() {
            return Err(format!("it gave {field} as a level"));
        }
        levels.push(level);
    }
    let count = ((high_hz - low_hz) as f64 / step_hz).round() as usize;
    // It repeats the last one.
    if count == 0 || count > MAX_LEVELS || !(count..=count + 1).contains(&levels.len()) {
        return Err(wrong());
    }
    levels.truncate(count);
    let part = SpectrumPart {
        low_hz,
        step_hz,
        samples,
        levels,
    };
    Ok((time, part, high_hz))
}

/// The highest level of each frequency, without the first sweep.
#[derive(Clone, Debug, Default)]
pub struct Summary {
    highest: Vec<(u64, f32, bool)>,
}

impl Summary {
    /// Takes a sweep into account.
    ///
    /// # Errors
    ///
    /// Fails if its frequencies are not those of the others.
    pub fn add(&mut self, sweep: &SpectrumSweep) -> Result<(), String> {
        if sweep.number <= 1 {
            return Ok(());
        }
        if self.highest.is_empty() {
            self.highest = sweep.levels().collect();
            return Ok(());
        }
        let same = self.highest.len() == sweep.levels().count()
            && self
                .highest
                .iter()
                .zip(sweep.levels())
                .all(|(old, new)| old.0 == new.0);
        if !same {
            return Err("the frequencies changed between two sweeps".into());
        }
        for (old, (_, level, _)) in self.highest.iter_mut().zip(sweep.levels()) {
            old.1 = old.1.max(level);
        }
        Ok(())
    }

    /// Frequency, highest level and whether the receiver can have produced it.
    #[must_use]
    pub fn highest(&self) -> &[(u64, f32, bool)] {
        &self.highest
    }

    /// Median of the highest levels.
    #[must_use]
    pub fn floor(&self) -> Option<f32> {
        let mut levels: Vec<_> = self.highest.iter().map(|(_, level, _)| *level).collect();
        levels.sort_by(f32::total_cmp);
        levels.get(levels.len() / 2).copied()
    }

    /// What stands out, from the strongest. Neighbours that stand out together are one.
    #[must_use]
    pub fn peaks(&self) -> Vec<SpectrumPeak> {
        let Some(floor) = self.floor() else {
            return Vec::new();
        };
        let groups = self
            .highest
            .chunk_by(|a, b| a.1 - floor >= STANDS_OUT_DB && b.1 - floor >= STANDS_OUT_DB);
        let mut peaks: Vec<_> = groups
            .filter_map(|group| group.iter().max_by(|a, b| a.1.total_cmp(&b.1)))
            .filter(|top| top.1 - floor >= STANDS_OUT_DB)
            .map(|(hz, level, doubtful)| SpectrumPeak {
                hz: *hz,
                level_db: rounded(*level),
                doubtful: *doubtful,
            })
            .collect();
        peaks.sort_by(|a, b| b.level_db.total_cmp(&a.level_db));
        peaks.truncate(MAX_PEAKS);
        peaks
    }
}

/// Detail for a range when nobody chose one: 400 parts, inside what is accepted.
#[must_use]
pub fn usual_step(low_hz: u64, high_hz: u64) -> u32 {
    let step = (high_hz.saturating_sub(low_hz) / 400).clamp(500, 100_000);
    u32::try_from(step).unwrap_or(100_000)
}

/// With the two decimals that the program gives.
#[must_use]
pub fn rounded(level: f32) -> f64 {
    (f64::from(level) * 100.0).round() / 100.0
}

/// A frequency in MHz, for people, without zeros that say nothing.
#[must_use]
pub fn megahertz(hz: u64) -> String {
    let text = format!("{}.{:06}", hz / 1_000_000, hz % 1_000_000);
    format!("{} MHz", text.trim_end_matches('0').trim_end_matches('.'))
}

/// Writes one sweep.
///
/// # Errors
///
/// Fails if it cannot be written.
pub fn write_sweep(output: &mut impl Write, time_ns: u64, sweep: &SpectrumSweep) -> io::Result<()> {
    let time = Timestamp::from_nanosecond(time_ns.into()).map_err(io::Error::other)?;
    let time = time.to_zoned_datetime(TimeZone::system());
    let time = time.strftime("%Y-%m-%dT%H:%M:%S%.6f%:z").to_string();
    let parts = sweep.parts.len();
    let mut text = String::new();
    for (index, part) in sweep.parts.iter().enumerate() {
        let levels: Vec<_> = part.levels.iter().map(|l| format!("{l:.2}")).collect();
        text.push_str(&format!(
            "{},{},{parts},{time},{},{},{},{}\n",
            sweep.number,
            index + 1,
            part.low_hz,
            part.step_hz,
            part.samples,
            levels.join(" ")
        ));
    }
    output.write_all(text.as_bytes())
}

fn invalid(line: usize) -> io::Error {
    let message = format!("line {line} of the spectrum is not valid");
    io::Error::new(io::ErrorKind::InvalidData, message)
}

/// Reads the whole sweeps of a file and gives each one with its time. Returns the bytes
/// until the end of the last one: what follows was cut.
///
/// # Errors
///
/// Fails if it cannot be read, is not a spectrum or has something wrong before its end.
pub fn read(mut input: impl BufRead, mut each: impl FnMut(&str, SpectrumSweep)) -> io::Result<u64> {
    // Longer than any line that this program writes.
    const LONGEST: u64 = 1024 * 1024;
    let mut line = String::new();
    let mut take = |line: &mut String| {
        line.clear();
        io::Read::take(&mut input, LONGEST).read_line(line)
    };
    take(&mut line)?;
    if line.trim_end() != HEADER {
        return Err(invalid(1));
    }
    let mut position = line.len() as u64;
    let mut whole = position;
    let mut sweep = SpectrumSweep::default();
    for number in 2.. {
        if take(&mut line)? == 0 || !line.ends_with('\n') {
            break;
        }
        position += line.len() as u64;
        let (index, of, time, part) = parse_stored(&line).ok_or_else(|| invalid(number))?;
        if index.1 == 1 {
            sweep = SpectrumSweep {
                number: index.0,
                parts: Vec::new(),
            };
        }
        if index.0 != sweep.number || index.1 != sweep.parts.len() + 1 || index.1 > of {
            return Err(invalid(number));
        }
        sweep.parts.push(part);
        if index.1 == of {
            whole = position;
            each(&time, std::mem::take(&mut sweep));
        }
    }
    Ok(whole)
}

type Stored = ((u32, usize), usize, String, SpectrumPart);

fn parse_stored(line: &str) -> Option<Stored> {
    let mut fields = line.trim_end().split(',');
    let sweep = fields.next()?.parse().ok()?;
    let part = fields.next()?.parse().ok()?;
    let parts = fields.next()?.parse().ok()?;
    let time = fields.next()?.to_owned();
    let read = SpectrumPart {
        low_hz: fields.next()?.parse().ok()?,
        step_hz: fields.next()?.parse().ok()?,
        samples: fields.next()?.parse().ok()?,
        levels: {
            let levels = fields.next()?.split(' ').map(str::parse);
            levels.collect::<Result<_, _>>().ok()?
        },
    };
    let good = fields.next().is_none() && read.step_hz.is_finite() && read.step_hz > 0.0;
    good.then_some(((sweep, part), parts, time, read))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOW: u64 = 433_000_000;

    fn line(time: &str, low: u64, high: u64, levels: &str) -> String {
        format!("2026-12-26, {time}, {low}, {high}, 250000.00, 128, {levels}\n")
    }

    /// Two parts of four levels each, with the last one repeated.
    fn both(time: &str, first: &str, second: &str) -> [String; 2] {
        [
            line(time, LOW, LOW + 1_000_000, first),
            line(time, LOW + 1_000_002, LOW + 2_000_000, second),
        ]
    }

    fn assembler() -> Assembler {
        Assembler::new(LOW, LOW + 2_000_000)
    }

    #[test]
    fn lines_are_joined_in_sweeps() {
        let mut assembler = assembler();
        let [first, second] = both("10:00:00", "1, 2, 3, 4, 4", "5, 6, 7, 8, 8");
        assert_eq!(assembler.add(&first), Ok(None));
        let sweep = assembler.add(&second).expect("valid").expect("complete");
        assert_eq!(sweep.number, 1);
        let levels: Vec<_> = sweep.levels().map(|(_, level, _)| level).collect();
        assert_eq!(levels, [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0]);
        assert_eq!(sweep.parts[0].frequency(2), LOW + 500_000);
        assert_eq!(SpectrumSweep::decode(&sweep.encode()), Ok(sweep.clone()));
        assert!(SpectrumSweep::decode(&sweep.encode()[..30]).is_err());
    }

    #[test]
    fn a_cut_sweep_is_counted_and_not_mixed() {
        let mut assembler = assembler();
        let [first, _] = both("10:00:00", "1, 1, 1, 1", "1, 1, 1, 1");
        assert_eq!(assembler.add(&first), Ok(None));
        let [first, second] = both("10:00:01", "2, 2, 2, 2", "2, 2, 2, 2");
        assert_eq!(assembler.add(&first), Ok(None));
        let sweep = assembler.add(&second).expect("valid").expect("complete");
        assert!(sweep.levels().all(|(_, level, _)| level == 2.0));
        assert_eq!((sweep.number, assembler.cut()), (1, 1));
        assembler.add(&first).expect("valid");
        assembler.discard();
        assembler.discard();
        assert_eq!(assembler.cut(), 2);
    }

    #[test]
    fn what_is_not_a_level_is_never_accepted() {
        let good = line("10:00:00", LOW, LOW + 1_000_000, "1, 2, 3, 4");
        for wrong in [
            String::new(),
            "Found 1 device(s):".into(),
            good.replace("3, 4", "3"),
            good.replace("3, 4", "3, 4, 5, 6"),
            good.replace("3, 4", "nan, 4"),
            good.replace("3, 4", "-inf, 4"),
            good.replace("250000.00", "0"),
            good.replace("250000.00", "0.0001"),
            // Other frequencies, a repeated part and one out of order.
            good.replace("433000000", "430000000"),
            line("10:00:00", LOW + 1_000_000, LOW + 2_000_000, "1, 2, 3, 4"),
        ] {
            assert!(assembler().add(&wrong).is_err(), "{wrong}");
        }
        let mut assembler = assembler();
        assembler.add(&good).expect("valid");
        assert!(assembler.add(&good).is_err());
    }

    fn sweep(number: u32, levels: &[f32]) -> SpectrumSweep {
        let part = |start: usize| SpectrumPart {
            low_hz: LOW + start as u64 * 1000,
            step_hz: 1000.0,
            samples: 10,
            levels: levels[start..start + levels.len() / 2].to_vec(),
        };
        SpectrumSweep {
            number,
            parts: vec![part(0), part(levels.len() / 2)],
        }
    }

    #[test]
    fn peaks_are_marked_and_the_first_sweep_does_not_count() {
        let mut summary = Summary::default();
        let quiet = [-20.0; 40];
        let mut first = quiet;
        first[3] = 30.0;
        summary.add(&sweep(1, &first)).expect("the same");
        assert_eq!((summary.floor(), summary.peaks()), (None, Vec::new()));

        let mut levels = quiet;
        // The centers of the parts are 10 and 30.
        levels[10] = -5.0;
        levels[25] = -8.0;
        levels[26] = -7.0;
        levels[35] = -15.0;
        summary.add(&sweep(2, &levels)).expect("the same");
        summary.add(&sweep(3, &quiet)).expect("the same");
        assert_eq!(summary.floor(), Some(-20.0));
        let peak = |index: u64, level_db, doubtful| SpectrumPeak {
            hz: LOW + index * 1000,
            level_db,
            doubtful,
        };
        assert_eq!(
            summary.peaks(),
            [peak(10, -5.0, true), peak(26, -7.0, false)]
        );
        assert!(summary.add(&sweep(4, &quiet[..20])).is_err());
    }

    #[test]
    fn a_file_keeps_its_whole_sweeps() {
        let mut file = format!("{HEADER}\n").into_bytes();
        let sweeps = [sweep(1, &[-1.5; 8]), sweep(2, &[2.25; 8])];
        for (time, sweep) in [1, 2].into_iter().zip(&sweeps) {
            write_sweep(&mut file, time * 1_000_000_000, sweep).expect("it fits");
        }
        let all = |file: &[u8]| {
            let mut found = Vec::new();
            let whole = read(file, |_, sweep| found.push(sweep));
            whole.map(|whole| (whole, found))
        };
        let (whole, found) = all(&file).expect("it is valid");
        assert_eq!((whole, &found[..]), (file.len() as u64, &sweeps[..]));
        // Any cut leaves what was whole.
        let start = HEADER.len() + 1;
        for length in start..file.len() {
            let (whole, found) = all(&file[..length]).expect("only its end is missing");
            assert!(whole <= length as u64);
            assert_eq!(found, sweeps[..found.len()]);
            let (again, _) = all(&file[..whole as usize]).expect("it is valid");
            assert_eq!(again, whole);
        }
        assert!(all(b"time,level\n").is_err());
        let text = String::from_utf8(file).expect("it is text");
        assert!(all(text.replace("1,2,2", "7,2,2").as_bytes()).is_err());
        assert!(all(text.replace("2.25", "x").as_bytes()).is_err());
    }

    #[test]
    fn frequencies_are_written_without_useless_zeros() {
        assert_eq!(megahertz(433_920_000), "433.92 MHz");
        assert_eq!(megahertz(100_000_000), "100 MHz");
        assert_eq!(megahertz(433_007_813), "433.007813 MHz");
    }
}
