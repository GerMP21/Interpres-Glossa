// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! I2C, from sections 3.1.1 to 3.1.12 of its specification.

use super::{Annotation, Cycles, Decoder, Problem, What, level};
use alloc::vec::Vec;

/// What the next byte is.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Next {
    Address,
    /// The rest of an address of 10 bits, whose first bits and start are these.
    AddressLow {
        high: u16,
        start: u64,
    },
    Data {
        read: bool,
    },
}

#[derive(Clone, Copy, Debug)]
struct Bit {
    value: bool,
    start: u64,
    end: u64,
}

/// Decodes the traffic of an I2C bus.
#[derive(Debug)]
pub struct I2c {
    scl: u32,
    sda: u32,
    lines: Option<(bool, bool)>,
    /// A message is open, since a start.
    open: bool,
    /// Where something without a start began.
    orphan: Option<u64>,
    next: Next,
    /// The clock is high and nothing says yet that it is not a bit.
    pending: Option<(u64, bool)>,
    bits: Vec<Bit>,
    /// The last address of 10 bits, which a repeated start does not send whole.
    ten_bits: Option<u16>,
    cycles: Cycles,
    last: u64,
    found: Vec<Annotation>,
}

impl I2c {
    /// Listens to these two channels, numbered from 0.
    #[must_use]
    pub fn new(scl: u32, sda: u32) -> Self {
        Self {
            scl,
            sda,
            lines: None,
            open: false,
            orphan: None,
            next: Next::Address,
            pending: None,
            bits: Vec::new(),
            ten_bits: None,
            cycles: Cycles::default(),
            last: 0,
            found: Vec::new(),
        }
    }

    fn add(&mut self, start: u64, end: u64, what: What) {
        self.found.push(Annotation::new(start, end, what));
    }

    /// Something ended before `at`, and what was not whole is only a piece.
    fn cut(&mut self, at: u64) {
        if let Some(start) = self.orphan.take() {
            self.found.push(Annotation::piece(start, at - 1, 0));
        }
        if let Some(first) = self.bits.first() {
            let (start, bits) = (first.start, self.bits.len() as u8);
            self.found.push(Annotation::piece(start, at - 1, bits));
        } else if let Next::AddressLow { start, .. } = self.next
            && self.open
        {
            // Only the first byte of the address was there.
            let end = self.found.last().map_or(at - 1, |last| last.end);
            self.found
                .push(Annotation::piece(end.max(start), at - 1, 0));
        }
        self.bits.clear();
        self.pending = None;
    }

    fn condition(&mut self, at: u64, start: bool) {
        self.cut(at);
        if start {
            let what = if self.open {
                What::Restart
            } else {
                What::Start
            };
            if !self.open {
                self.ten_bits = None;
            }
            self.add(at, at, what);
            self.next = Next::Address;
        } else {
            self.add(at, at, What::Stop);
        }
        self.open = start;
        // The clock stops between messages.
        self.cycles.last = None;
    }

    fn bit(&mut self, bit: Bit) {
        if !self.open {
            self.orphan.get_or_insert(bit.start);
            return;
        }
        self.bits.push(bit);
        if self.bits.len() < 9 {
            return;
        }
        let bits = core::mem::take(&mut self.bits);
        let join = |value, bit: &Bit| value << 1 | u16::from(bit.value);
        let byte = bits[..8].iter().fold(0, join);
        let (start, end) = (bits[0].start, bits[7].end);
        let wrote = self.byte(byte, start, end);
        let answer = bits[8];
        let what = if answer.value { What::Nack } else { What::Ack };
        let mut annotation = Annotation::new(answer.start, answer.end, what);
        // The one that reads refuses the last byte to say that it is enough.
        if answer.value && wrote {
            annotation.problem = Some(Problem::NotAcknowledged);
        }
        self.found.push(annotation);
    }

    /// Returns whether a device had to acknowledge it.
    fn byte(&mut self, byte: u16, start: u64, end: u64) -> bool {
        let read = byte & 1 == 1;
        match self.next {
            Next::Address if byte >> 3 == 0b11110 => {
                let high = byte >> 1 & 0b11;
                let known = self.ten_bits.filter(|known| known >> 8 == high);
                if read {
                    let what = known.map_or(What::AddressHigh { read }, |address| What::Address {
                        address,
                        ten_bits: true,
                        read,
                    });
                    self.add(start, end, what);
                    self.next = Next::Data { read };
                } else {
                    self.add(start, end, What::AddressHigh { read });
                    self.next = Next::AddressLow { high, start };
                }
                true
            }
            Next::Address => {
                self.add(
                    start,
                    end,
                    What::Address {
                        address: byte >> 1,
                        ten_bits: false,
                        read,
                    },
                );
                self.next = Next::Data { read };
                true
            }
            Next::AddressLow { high, .. } => {
                let address = high << 8 | byte;
                self.ten_bits = Some(address);
                self.add(
                    start,
                    end,
                    What::Address {
                        address,
                        ten_bits: true,
                        read: false,
                    },
                );
                self.next = Next::Data { read: false };
                true
            }
            Next::Data { read } => {
                self.add(start, end, What::Data { value: byte });
                !read
            }
        }
    }
}

impl Decoder for I2c {
    fn change(&mut self, at: u64, levels: u64) {
        self.last = at;
        let (scl, sda) = (level(levels, self.scl), level(levels, self.sda));
        let Some((old_scl, old_sda)) = self.lines.replace((scl, sda)) else {
            return;
        };
        match (old_scl, scl) {
            (true, true) if old_sda != sda => self.condition(at, !sda),
            (false, true) => {
                self.cycles.edge(at);
                // If both changed together, the data was before the clock.
                self.pending = Some((at, sda));
            }
            // The data may change as soon as the clock falls.
            (true, false) => {
                if let Some((start, value)) = self.pending.take() {
                    self.bit(Bit {
                        value,
                        start,
                        end: at - 1,
                    });
                }
            }
            _ => {}
        }
    }

    fn end(&mut self, samples: u64) {
        if samples == 0 {
            return;
        }
        let whole = self.bits.is_empty() && self.orphan.is_none();
        let low = matches!(self.next, Next::AddressLow { .. });
        if whole && self.open && !low {
            // Between two bytes, without a stop.
            let start = self.found.last().map_or(0, |last| last.end);
            let start = (start + 1).min(samples - 1);
            self.found.push(Annotation::piece(start, samples - 1, 0));
        } else {
            self.cut(samples);
        }
        self.open = false;
    }

    fn take(&mut self) -> Vec<Annotation> {
        core::mem::take(&mut self.found)
    }

    fn shortest_cycle(&self) -> Option<u64> {
        self.cycles.shortest
    }
}

#[cfg(test)]
mod tests {
    use super::{super::tests::*, *};

    const SCL: u32 = 0;
    const SDA: u32 = 1;

    /// A bus with a clock of 8 samples.
    struct Bus(Lines);

    impl Bus {
        fn new() -> Self {
            let mut lines = Lines::new(0b11);
            lines.wait(10);
            Self(lines)
        }

        fn start(&mut self) {
            let lines = &mut self.0;
            lines.set(SDA, true);
            lines.wait(4);
            lines.set(SCL, true);
            lines.wait(4);
            lines.set(SDA, false);
            lines.wait(2);
            lines.set(SCL, false);
        }

        fn stop(&mut self) {
            let lines = &mut self.0;
            lines.wait(1);
            lines.set(SDA, false);
            lines.wait(3);
            lines.set(SCL, true);
            lines.wait(4);
            lines.set(SDA, true);
            lines.wait(10);
        }

        fn bit(&mut self, value: bool) {
            let lines = &mut self.0;
            lines.wait(1);
            lines.set(SDA, value);
            lines.wait(3);
            lines.set(SCL, true);
            lines.wait(4);
            lines.set(SCL, false);
        }

        fn byte(&mut self, value: u8, acknowledged: bool) {
            for bit in (0..8).rev() {
                self.bit(value >> bit & 1 == 1);
            }
            self.bit(!acknowledged);
        }

        fn decode(&self) -> Vec<Annotation> {
            self.0.all(&mut I2c::new(SCL, SDA))
        }
    }

    fn address(address: u16, read: bool) -> What {
        What::Address {
            address,
            ten_bits: address > 0x7f,
            read,
        }
    }

    /// Reads the identity of a BME280.
    fn read_identity() -> Bus {
        let mut bus = Bus::new();
        bus.start();
        bus.byte(0xec, true);
        bus.byte(0xd0, true);
        bus.start();
        bus.byte(0xed, true);
        bus.byte(0x60, false);
        bus.stop();
        bus
    }

    #[test]
    fn a_read_shows_everything() {
        use What::{Ack, Data, Nack, Restart, Start, Stop};
        let bus = read_identity();
        let mut decoder = I2c::new(SCL, SDA);
        let found = bus.0.all(&mut decoder);
        assert_eq!(
            whats(&found),
            [
                Start,
                address(0x76, false),
                Ack,
                Data { value: 0xd0 },
                Ack,
                Restart,
                address(0x76, true),
                Ack,
                Data { value: 0x60 },
                Nack,
                Stop
            ]
        );
        assert!(found.iter().all(|a| a.problem.is_none() && !a.doubtful));
        assert_eq!(decoder.shortest_cycle(), Some(8));
    }

    #[test]
    fn a_missing_acknowledgment_points_to_its_bit() {
        let mut bus = Bus::new();
        bus.start();
        let before = bus.0.at;
        bus.byte(0x84, false);
        bus.stop();
        let found = bus.decode();
        let nack = &found[2];
        assert_eq!(nack.problem, Some(Problem::NotAcknowledged));
        // The ninth pulse of the clock, of 4 samples.
        let start = before + 8 * 8 + 4;
        assert_eq!((nack.start, nack.end), (start, start + 3));
        assert_eq!((found[1].start, found[1].end), (before + 4, before + 63));
    }

    #[test]
    fn what_was_cut_is_not_shown_as_whole() {
        let bus = read_identity();
        // The capture starts in the middle of the first address.
        let from = bus.0.changes[8].0 + 1;
        let found = bus.0.decode(&mut I2c::new(SCL, SDA), from, bus.0.at);
        assert_eq!(found[0].what, What::Piece { bits: 0 });
        assert_eq!(found[1].what, What::Start);
        assert_eq!(found[2].what, address(0x76, true));
        // It ends anywhere: there is always a piece, except outside of the message.
        for to in 1..bus.0.at {
            let found = bus.0.decode(&mut I2c::new(SCL, SDA), 0, to);
            let last = found.last().map(|a| (a.what, a.problem));
            let open = !matches!(last, None | Some((What::Stop, _)));
            let cut = matches!(last, Some((What::Piece { .. }, Some(Problem::Incomplete))));
            assert_eq!(open, cut, "{to}: {last:?}");
        }
        // A stop in the middle of a byte.
        let mut bus = Bus::new();
        bus.start();
        bus.bit(true);
        bus.bit(false);
        bus.stop();
        let found = whats(&bus.decode());
        assert_eq!(found, [What::Start, What::Piece { bits: 2 }, What::Stop]);
    }

    #[test]
    fn an_address_can_have_10_bits() {
        let mut bus = Bus::new();
        bus.start();
        bus.byte(0b1111_0100, true);
        bus.byte(0x5a, true);
        bus.start();
        bus.byte(0b1111_0101, true);
        bus.byte(0x11, false);
        bus.stop();
        let found = whats(&bus.decode());
        assert_eq!(found[1], What::AddressHigh { read: false });
        assert_eq!(found[3], address(0x25a, false));
        assert_eq!(found[6], address(0x25a, true));
        assert_eq!(found[8], What::Data { value: 0x11 });
    }

    #[test]
    fn a_stretched_clock_and_simultaneous_changes_are_understood() {
        let mut bus = Bus::new();
        bus.start();
        for bit in (0..8).rev() {
            let lines = &mut bus.0;
            // The data changes in the same sample in which the clock falls.
            lines.set(SDA, 0xec >> bit & 1 == 1);
            lines.wait(if bit == 3 { 500 } else { 4 });
            lines.set(SCL, true);
            lines.wait(4);
            lines.levels &= !(1 << SCL);
            if bit > 0 {
                lines.levels &= !(1 << SDA);
                lines.levels |= (0xec >> (bit - 1) & 1) << SDA;
            }
            lines.changes.push((lines.at, lines.levels));
        }
        bus.bit(false);
        bus.stop();
        let found = whats(&bus.decode());
        assert_eq!(found[1], address(0x76, false));
    }
}
