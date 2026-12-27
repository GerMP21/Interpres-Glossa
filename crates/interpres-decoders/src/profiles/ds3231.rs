// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Maxim DS3231: a clock with its battery, and its temperature. It is only read.

use alloc::{format, string::String, vec, vec::Vec};

use super::{Block, Mark, Profile, Quantity, Reading, Recognition, Settings, Step, Values};

/// The name of its date, to compare it with another clock.
pub const DATE: &str = "Date and time";

/// Maxim DS3231: date, time and temperature.
pub static DS3231: Profile = Profile {
    name: "ds3231",
    title: "DS3231",
    recognition: Recognition::Content {
        reason: "Other clocks and motion sensors use its address, 0x68",
        check: |blocks, _| Clock::new(&blocks[0]).map(|_| ()),
    },
    settings: &[],
    steps: |_| {
        // Together, so that they are of the same moment.
        vec![Step::Read(Block {
            name: "registers",
            register: 0,
            length: 19,
        })]
    },
    warning: None,
    calculate,
};

struct Clock {
    year: u8,
    month: u8,
    day: u8,
    hour: u8,
    minute: u8,
    second: u8,
    century: bool,
    stopped: bool,
    /// Units of 0.25 °C.
    temperature: i16,
}

/// Two digits, if the bits that do not belong to them are 0.
fn digits(byte: u8, mask: u8, range: core::ops::RangeInclusive<u8>) -> Option<u8> {
    let (tens, ones) = (byte >> 4, byte & 0x0f);
    let value = tens * 10 + ones;
    (byte & !mask == 0 && ones <= 9 && tens <= 9 && range.contains(&value)).then_some(value)
}

fn days_of(month: u8, year: u8) -> u8 {
    match month {
        4 | 6 | 9 | 11 => 30,
        // From 2000 to 2099 there is no exception.
        2 if year.is_multiple_of(4) => 29,
        2 => 28,
        _ => 31,
    }
}

impl Clock {
    /// Says what a DS3231 cannot have.
    fn new(registers: &[u8]) -> Result<Self, String> {
        let wrong = |what: &str| format!("its {what} is not possible");
        let time = |byte, what| digits(byte, 0x7f, 0..=59).ok_or_else(|| wrong(what));
        let (second, minute) = (time(registers[0], "second")?, time(registers[1], "minute")?);
        let hour = registers[2];
        let hour = if hour & 0x40 == 0 {
            digits(hour, 0x3f, 0..=23)
        } else {
            let afternoon = if hour & 0x20 == 0 { 0 } else { 12 };
            // Bit 7 is always 0.
            let twelve = digits(hour & !0x60, 0x1f, 1..=12);
            twelve.map(|hour| hour % 12 + afternoon)
        };
        let hour = hour.ok_or_else(|| wrong("hour"))?;
        if !(1..=7).contains(&registers[3]) {
            return Err(wrong("day of the week"));
        }
        let month = digits(registers[5] & 0x7f, 0x1f, 1..=12).ok_or_else(|| wrong("month"))?;
        let year = digits(registers[6], 0xff, 0..=99).ok_or_else(|| wrong("year"))?;
        let day = digits(registers[4], 0x3f, 1..=days_of(month, year));
        let day = day.ok_or_else(|| wrong("date"))?;
        let status = registers[0x0f];
        if status & 0x70 != 0 || registers[0x12] & 0x3f != 0 {
            return Err("it has a 1 in bits that are always 0".into());
        }
        let temperature = i16::from_be_bytes([registers[0x11], registers[0x12]]) >> 6;
        Ok(Self {
            year,
            month,
            day,
            hour,
            minute,
            second,
            century: registers[5] & 0x80 != 0,
            stopped: status & 0x80 != 0,
            temperature,
        })
    }
}

fn calculate(blocks: &[Vec<u8>], _: &Settings) -> Result<Values, String> {
    let clock = Clock::new(&blocks[0])?;
    let date = format!(
        "20{:02}-{:02}-{:02} {:02}:{:02}:{:02}",
        clock.year, clock.month, clock.day, clock.hour, clock.minute, clock.second
    );
    let mut notices = vec!["It keeps two digits of the year, and no time zone"];
    if clock.stopped {
        notices.push("The clock stopped at some moment, so its date is not reliable");
    }
    Ok(Values {
        quantities: vec![
            Quantity {
                name: DATE,
                unit: "",
                reading: Reading::Text(date),
                range: (0.0, 0.0),
                decimals: 0,
                mark: clock
                    .stopped
                    .then_some(Mark::Unreliable("the clock stopped")),
                source: "0x00-0x06, 0x0f",
            },
            Quantity {
                name: "Century bit",
                unit: "",
                reading: Reading::Text(if clock.century { "1" } else { "0" }.into()),
                range: (0.0, 0.0),
                decimals: 0,
                mark: None,
                source: "0x05",
            },
            Quantity {
                name: "Temperature",
                unit: "°C",
                reading: Reading::Number(f64::from(clock.temperature) / 4.0),
                range: (-40.0, 85.0),
                decimals: 2,
                mark: None,
                source: "0x11-0x12",
            },
        ],
        notices,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2026-12-26 22:10:05, a Saturday, with 25.25 °C.
    const GOOD: [u8; 19] = [
        0x05, 0x10, 0x22, 7, 0x26, 0x12, 0x26, 0, 0, 0, 0, 0, 0, 0, 0x1c, 0, 0, 0x19, 0x40,
    ];

    fn values(registers: [u8; 19]) -> Result<Values, String> {
        let settings = DS3231.settings(&[]).expect("none");
        DS3231.values(&[registers.to_vec()], &settings)
    }

    fn with(changes: &[(usize, u8)]) -> [u8; 19] {
        let mut registers = GOOD;
        for (at, value) in changes {
            registers[*at] = *value;
        }
        registers
    }

    fn date(registers: [u8; 19]) -> String {
        let values = values(registers).expect("it is valid");
        let Reading::Text(date) = &values.quantities[0].reading else {
            panic!("it is a text");
        };
        date.clone()
    }

    #[test]
    fn the_date_is_the_same_with_12_and_24_hours() {
        assert_eq!(date(GOOD), "2026-12-26 22:10:05");
        for (byte, hour) in [
            (0x00, "00"),
            (0x23, "23"),
            // 12 AM, 1 AM, 12 PM, 10 PM and 11 PM.
            (0x52, "00"),
            (0x41, "01"),
            (0x72, "12"),
            (0x70, "22"),
            (0x71, "23"),
        ] {
            let shown = date(with(&[(2, byte)]));
            assert_eq!(shown, format!("2026-12-26 {hour}:10:05"), "{byte:02x}");
        }
        assert_eq!(
            date(with(&[(4, 0x29), (5, 0x02), (6, 0x28)])),
            "2028-02-29 22:10:05"
        );
    }

    #[test]
    fn a_stopped_clock_and_the_century_are_said() {
        let good = values(GOOD).expect("valid");
        assert_eq!(good.quantities[0].mark, None);
        assert_eq!(good.quantities[1].reading, Reading::Text("0".into()));
        let stopped = values(with(&[(0x0f, 0x88)])).expect("valid");
        assert!(matches!(
            stopped.quantities[0].mark,
            Some(Mark::Unreliable(_))
        ));
        assert_eq!(stopped.notices.len(), good.notices.len() + 1);
        let century = values(with(&[(5, 0x92)])).expect("valid");
        assert_eq!(century.quantities[1].reading, Reading::Text("1".into()));
        assert_eq!(date(with(&[(5, 0x92)])), "2026-12-26 22:10:05");
    }

    #[test]
    fn negative_temperatures_have_their_quarters() {
        for (high, low, expected) in [
            (0x19, 0x40, 25.25),
            (0, 0, 0.0),
            (0xff, 0xc0, -0.25),
            (0xf5, 0x80, -10.5),
        ] {
            let values = values(with(&[(0x11, high), (0x12, low)])).expect("valid");
            assert_eq!(values.quantities[2].reading.number(), Some(expected));
        }
    }

    #[test]
    fn what_a_clock_cannot_have_gives_no_date() {
        for (at, byte) in [
            (0, 0x60),
            (0, 0x0a),
            (0, 0x85),
            (1, 0x7f),
            (2, 0x24),
            (2, 0x53),
            (2, 0x40),
            (2, 0x92),
            (3, 0),
            (3, 8),
            (4, 0),
            (4, 0x32),
            (4, 0x66),
            (5, 0),
            (5, 0x13),
            (5, 0x32),
            (6, 0xa0),
            (0x0f, 0x10),
            (0x12, 0x41),
        ] {
            let error = values(with(&[(at, byte)])).expect_err("it is not possible");
            assert!(error.contains("does not look like a DS3231"), "{error}");
        }
        // The 29th of February of a common year, and the 31st of April.
        assert!(values(with(&[(4, 0x29), (5, 0x02)])).is_err());
        assert!(values(with(&[(4, 0x31), (5, 0x04)])).is_err());
        assert!(values([0xff; 19]).is_err() && values([0; 19]).is_err());
    }
}
