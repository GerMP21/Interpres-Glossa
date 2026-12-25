// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The usual asynchronous frame: a low bit, the data from its lowest bit, a parity
//! bit if there is one, and high bits at the end. Each bit is read in its middle.

use super::{Annotation, Decoder, Problem, What, level};
use alloc::vec::Vec;

/// The bit that checks each word.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Parity {
    /// There is none.
    #[default]
    None,
    /// The number of ones, with this bit, is even.
    Even,
    /// The number of ones, with this bit, is odd.
    Odd,
}

/// How a serial line sends.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct UartSettings {
    /// Its channel, numbered from 0.
    pub line: u32,
    /// Bits per second.
    pub baud: u32,
    /// Bits of data, from 5 to 9.
    pub bits: u8,
    /// Whether each word has one more bit to check it.
    pub parity: Parity,
    /// 1 or 2.
    pub stop_bits: u8,
    /// Whether an idle line is low, as in RS-232.
    pub inverted: bool,
}

impl UartSettings {
    /// With 8 bits, no parity and one stop bit.
    #[must_use]
    pub fn new(line: u32, baud: u32) -> Self {
        Self {
            line,
            baud,
            bits: 8,
            parity: Parity::None,
            stop_bits: 1,
            inverted: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum State {
    /// The line was low when the capture started.
    Unknown,
    Idle,
    /// A frame that started here, with the bits that were read.
    Frame {
        start: u64,
        read: u8,
        value: u16,
    },
    /// There was no stop bit, so it waits for a high line.
    Broken {
        start: u64,
        zero: bool,
        place: usize,
    },
}

/// Decodes one line of a serial port.
#[derive(Debug)]
pub struct Uart {
    settings: UartSettings,
    rate_hz: u64,
    state: State,
    high: Option<bool>,
    /// Since when the line has its level.
    since: u64,
    /// Whether the line was idle for a whole frame at some time.
    certain: bool,
    found: Vec<Annotation>,
}

impl Uart {
    /// `rate_hz` is the number of samples in each second.
    #[must_use]
    pub fn new(mut settings: UartSettings, rate_hz: u64) -> Self {
        settings.baud = settings.baud.max(1);
        settings.bits = settings.bits.clamp(5, 9);
        settings.stop_bits = settings.stop_bits.clamp(1, 2);
        Self {
            settings,
            rate_hz,
            state: State::Unknown,
            high: None,
            since: 0,
            certain: false,
            found: Vec::new(),
        }
    }

    /// Bits of a frame, with the first and the last ones.
    fn length(&self) -> u8 {
        let parity = u8::from(self.settings.parity != Parity::None);
        1 + self.settings.bits + parity + self.settings.stop_bits
    }

    /// Samples in a number of half bits.
    fn halves(&self, count: u64) -> u64 {
        count * self.rate_hz / (2 * u64::from(self.settings.baud))
    }

    fn add(&mut self, start: u64, end: u64, what: What, problem: Option<Problem>) {
        self.found.push(Annotation {
            problem,
            doubtful: !self.certain,
            ..Annotation::new(start, end.max(start), what)
        });
    }

    /// Reads every bit whose middle is before `at`. The line did not change until then.
    fn advance(&mut self, at: u64) {
        let high = self.high.unwrap_or(true);
        while let State::Frame { start, read, value } = self.state {
            let middle = start + self.halves(2 * u64::from(read) + 1);
            if middle >= at {
                return;
            }
            self.bit(start, read, value, high, middle);
        }
        if self.state == State::Idle
            && high
            && at - self.since > self.halves(2 * u64::from(self.length()))
        {
            self.certain = true;
        }
    }

    fn bit(&mut self, start: u64, read: u8, value: u16, high: bool, middle: u64) {
        let UartSettings { bits, parity, .. } = self.settings;
        if read == 0 {
            if high {
                self.add(start, middle, What::Glitch, None);
                self.state = State::Idle;
                return;
            }
        } else if read > bits + u8::from(parity != Parity::None) {
            let data = value & ((1 << bits) - 1);
            let end = start + self.halves(2 * u64::from(self.length())) - 1;
            if !high {
                self.state = State::Broken {
                    start,
                    zero: value == 0,
                    place: self.found.len(),
                };
                let what = What::Data { value: data };
                self.add(start, middle, what, Some(Problem::Framing));
                return;
            }
            if read + 1 == self.length() {
                let odd = value.count_ones() % 2 == 1;
                let wrong = match parity {
                    Parity::None => false,
                    Parity::Even => odd,
                    Parity::Odd => !odd,
                };
                let problem = wrong.then_some(Problem::Parity);
                // The next one can start a little before, with another clock.
                self.add(start, end.min(middle), What::Data { value: data }, problem);
                self.state = State::Idle;
                return;
            }
        }
        // The first bit is not data, and the last ones are always high.
        let place = u32::from(read).wrapping_sub(1);
        let is_value = read > 0 && read <= bits + u8::from(parity != Parity::None);
        self.state = State::Frame {
            start,
            read: read + 1,
            value: if is_value {
                value | u16::from(high) << place
            } else {
                value
            },
        };
    }
}

impl Decoder for Uart {
    fn change(&mut self, at: u64, levels: u64) {
        let high = level(levels, self.settings.line) != self.settings.inverted;
        if self.high == Some(high) {
            return;
        }
        if self.high.is_none() {
            self.high = Some(high);
            if high {
                self.state = State::Idle;
            }
            return;
        }
        self.advance(at);
        match (self.state, high) {
            (State::Unknown, true) => {
                self.found.push(Annotation::piece(0, at - 1, 0));
                self.state = State::Idle;
            }
            (State::Broken { start, zero, place }, true) => {
                // A line that was low for longer than a frame says something else.
                if zero && at - start > self.halves(2 * u64::from(self.length())) {
                    self.found[place].what = What::Break;
                    self.found[place].problem = None;
                    self.found[place].end = at - 1;
                }
                self.state = State::Idle;
            }
            (State::Idle, false) => {
                self.state = State::Frame {
                    start: at,
                    read: 0,
                    value: 0,
                };
            }
            _ => {}
        }
        self.high = Some(high);
        self.since = at;
    }

    fn end(&mut self, samples: u64) {
        if samples == 0 {
            return;
        }
        self.advance(samples);
        match self.state {
            State::Frame { start, read, .. } => {
                let bits = read.saturating_sub(1);
                self.found.push(Annotation::piece(start, samples - 1, bits));
            }
            State::Unknown => self.found.push(Annotation::piece(0, samples - 1, 0)),
            State::Idle | State::Broken { .. } => {}
        }
        self.state = State::Idle;
    }

    /// Whatever comes from a line that is still low can change, so it waits.
    fn take(&mut self) -> Vec<Annotation> {
        if let State::Broken { place, .. } = &mut self.state {
            let rest = self.found.split_off(*place);
            *place = 0;
            return core::mem::replace(&mut self.found, rest);
        }
        core::mem::take(&mut self.found)
    }

    fn shortest_cycle(&self) -> Option<u64> {
        Some(self.rate_hz / u64::from(self.settings.baud))
    }
}

#[cfg(test)]
mod tests {
    use super::{super::tests::*, *};

    const RATE: u64 = 1_000_000;

    struct Port {
        lines: Lines,
        baud: f64,
        exact: f64,
    }

    impl Port {
        fn new(baud: f64) -> Self {
            Self {
                lines: Lines::new(1),
                baud,
                exact: 0.0,
            }
        }

        fn hold(&mut self, high: bool, bits: f64) {
            self.lines.set(0, high);
            self.exact += bits * RATE as f64 / self.baud;
            self.lines.at = self.exact.round() as u64;
        }

        fn send(&mut self, value: u16, bits: u8, more: &[bool]) {
            self.hold(false, 1.0);
            for bit in 0..bits {
                self.hold(value >> bit & 1 == 1, 1.0);
            }
            for high in more {
                self.hold(*high, 1.0);
            }
        }

        fn decode(&self, settings: UartSettings) -> Vec<Annotation> {
            self.lines.all(&mut Uart::new(settings, RATE))
        }
    }

    fn values(found: &[Annotation]) -> Vec<u16> {
        let value = |a: &Annotation| match a.what {
            What::Data { value } if a.problem.is_none() => value,
            _ => panic!("{a:?}"),
        };
        found.iter().map(value).collect()
    }

    #[test]
    fn text_is_read_also_with_a_slightly_wrong_clock() {
        for speed in [0.97, 1.0, 1.03] {
            let mut port = Port::new(115_200.0 * speed);
            port.hold(true, 20.0);
            for byte in b"boot ok\r\n\0\xff" {
                port.send((*byte).into(), 8, &[true]);
            }
            port.hold(true, 3.0);
            let found = port.decode(UartSettings::new(0, 115_200));
            let expected: Vec<u16> = b"boot ok\r\n\0\xff".iter().map(|b| (*b).into()).collect();
            assert_eq!(values(&found), expected, "{speed}");
            assert!(found.iter().all(|a| !a.doubtful));
        }
    }

    #[test]
    fn parity_and_stop_bits_are_checked() {
        let settings = UartSettings {
            parity: Parity::Even,
            stop_bits: 2,
            bits: 7,
            ..UartSettings::new(0, 9600)
        };
        let mut port = Port::new(9600.0);
        port.hold(true, 20.0);
        port.send(0x41, 7, &[false, true, true]);
        port.send(0x43, 7, &[false, true, true]);
        port.send(0x41, 7, &[false, true, false]);
        port.hold(true, 20.0);
        let found = port.decode(settings);
        let problems: Vec<_> = found.iter().map(|a| a.problem).collect();
        let (parity, framing) = (Some(Problem::Parity), Some(Problem::Framing));
        assert_eq!(problems, [None, parity, framing]);
        assert_eq!(found[1].what, What::Data { value: 0x43 });
    }

    #[test]
    fn breaks_glitches_and_pieces_are_not_data() {
        let settings = UartSettings::new(0, 9600);
        let mut port = Port::new(9600.0);
        port.hold(true, 20.0);
        port.hold(false, 0.1);
        port.hold(true, 5.0);
        port.hold(false, 30.0);
        port.hold(true, 5.0);
        port.send(0x55, 4, &[]);
        let found = port.decode(settings);
        let expected = [What::Glitch, What::Break, What::Piece { bits: 4 }];
        assert_eq!(whats(&found), expected);
        assert_eq!(found[1].end - found[1].start, 3124);
    }

    #[test]
    fn a_late_start_is_doubtful_until_the_line_rests() {
        let mut port = Port::new(9600.0);
        port.hold(true, 1.0);
        port.send(0x41, 8, &[true]);
        port.hold(true, 20.0);
        port.send(0x42, 8, &[true]);
        port.hold(true, 1.0);
        let found = port.decode(UartSettings::new(0, 9600));
        let doubts: Vec<_> = found.iter().map(|a| a.doubtful).collect();
        assert_eq!(doubts, [true, false]);
        // In the middle of a low bit there is only a piece.
        let from = port.lines.changes[1].0 + 10;
        let mut decoder = Uart::new(UartSettings::new(0, 9600), RATE);
        let found = port.lines.decode(&mut decoder, from, port.lines.at);
        assert_eq!(found[0].what, What::Piece { bits: 0 });
    }

    #[test]
    fn an_inverted_line_is_the_same() {
        let mut port = Port::new(9600.0);
        port.hold(true, 20.0);
        port.send(0x35, 8, &[true]);
        port.hold(true, 2.0);
        for change in &mut port.lines.changes {
            change.1 ^= 1;
        }
        let settings = UartSettings {
            inverted: true,
            ..UartSettings::new(0, 9600)
        };
        assert_eq!(values(&port.decode(settings)), [0x35]);
    }
}
