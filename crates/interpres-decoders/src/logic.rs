// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! I2C, SPI and UART from the levels of their lines.
//!
//! A decoder receives each change of the lines, in order, and gives annotations with
//! the samples that support them. It does not know where the samples come from.

mod i2c;
mod spi;
mod uart;

pub use i2c::I2c;
pub use spi::{Spi, SpiSettings};
pub use uart::{Parity, Uart, UartSettings};

use serde::Serialize;

/// Changes when the same lines can give another result.
pub const VERSION: u32 = 1;

/// With fewer samples in each cycle of the clock, or in each bit without a clock, a
/// change can be lost.
pub const ENOUGH_SAMPLES: u64 = 4;

/// Something that was found in the lines.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Annotation {
    /// First sample.
    pub start: u64,
    /// Last sample.
    pub end: u64,
    #[serde(flatten)]
    pub what: What,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<Problem>,
    /// The capture may have started in the middle of a message, so it is not sure
    /// where this one starts.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub doubtful: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum What {
    Start,
    /// A start without a stop before it.
    Restart,
    Stop,
    Address {
        address: u16,
        ten_bits: bool,
        read: bool,
    },
    /// First byte of an address of 10 bits.
    AddressHigh {
        read: bool,
    },
    /// Read from an I2C device, written to one, or received by UART.
    Data {
        value: u16,
    },
    Ack,
    Nack,
    /// Bits that both lines of SPI had at the same time.
    Transfer {
        mosi: Option<u32>,
        miso: Option<u32>,
    },
    /// The line was low for more than a frame.
    Break,
    /// Too short to be a bit.
    Glitch,
    /// A piece of a message, with this many bits of its last part.
    Piece {
        bits: u8,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Problem {
    NotAcknowledged,
    Parity,
    /// There was no stop bit where there should be one.
    Framing,
    /// The capture or something else cut it off.
    Incomplete,
}

impl Annotation {
    fn new(start: u64, end: u64, what: What) -> Self {
        Self {
            start,
            end,
            what,
            problem: None,
            doubtful: false,
        }
    }

    fn piece(start: u64, end: u64, bits: u8) -> Self {
        Self {
            problem: Some(Problem::Incomplete),
            ..Self::new(start, end, What::Piece { bits })
        }
    }
}

/// Receives the levels of up to 64 channels, one in each bit.
pub trait Decoder {
    /// The channels have these levels from this sample on. The first call is for the
    /// sample 0, and later ones are for later samples.
    fn change(&mut self, at: u64, levels: u64);

    /// The capture has this many samples, and nothing else.
    fn end(&mut self, samples: u64);

    /// What was found since the last call.
    fn take(&mut self) -> Vec<Annotation>;

    /// The fewest samples that a cycle of the clock had, or a bit without a clock.
    fn shortest_cycle(&self) -> Option<u64>;
}

fn level(levels: u64, channel: u32) -> bool {
    levels >> channel & 1 == 1
}

/// Measures the cycles of a clock.
#[derive(Clone, Copy, Debug, Default)]
struct Cycles {
    last: Option<u64>,
    shortest: Option<u64>,
}

impl Cycles {
    fn edge(&mut self, at: u64) {
        if let Some(last) = self.last.replace(at) {
            let cycle = at - last;
            self.shortest = Some(self.shortest.map_or(cycle, |old| old.min(cycle)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Draws lines, and gives their changes to a decoder.
    pub struct Lines {
        pub at: u64,
        pub levels: u64,
        pub changes: Vec<(u64, u64)>,
    }

    impl Lines {
        pub fn new(levels: u64) -> Self {
            Self {
                at: 0,
                levels,
                changes: vec![(0, levels)],
            }
        }

        pub fn wait(&mut self, samples: u64) {
            self.at += samples;
        }

        pub fn set(&mut self, channel: u32, high: bool) {
            let levels = self.levels & !(1 << channel) | u64::from(high) << channel;
            if levels != self.levels {
                self.levels = levels;
                self.changes.push((self.at, levels));
            }
        }

        /// Decodes from a sample to another.
        pub fn decode(&self, decoder: &mut dyn Decoder, from: u64, to: u64) -> Vec<Annotation> {
            let before = self.changes.iter().rfind(|(at, _)| *at <= from);
            decoder.change(0, before.expect("there is a first one").1);
            for (at, levels) in &self.changes {
                if *at > from && *at < to {
                    decoder.change(at - from, *levels);
                }
            }
            decoder.end(to - from);
            let found = decoder.take();
            // Whatever the lines, every annotation is inside and in order.
            let mut last = 0;
            for annotation in &found {
                assert!(annotation.start <= annotation.end, "{annotation:?}");
                assert!(annotation.end < to - from, "{annotation:?}");
                assert!(annotation.start >= last, "{annotation:?}");
                last = annotation.start;
            }
            found
        }

        pub fn all(&self, decoder: &mut dyn Decoder) -> Vec<Annotation> {
            self.decode(decoder, 0, self.at)
        }
    }

    pub fn whats(annotations: &[Annotation]) -> Vec<What> {
        annotations.iter().map(|a| a.what).collect()
    }

    #[test]
    fn noise_never_stops_a_decoder() {
        let mut lines = Lines::new(0b1111);
        let mut noise = 1_u32;
        for _ in 0..20_000 {
            // Marsaglia's xorshift, which is enough to draw without a pattern.
            noise ^= noise << 13;
            noise ^= noise >> 17;
            noise ^= noise << 5;
            lines.wait(1 + u64::from(noise % 5));
            lines.set(noise >> 8 & 3, noise >> 12 & 1 == 1);
        }
        lines.wait(1);
        lines.all(&mut I2c::new(0, 1));
        for mode in 0..4 {
            let settings = SpiSettings {
                clock: 0,
                mosi: Some(1),
                miso: Some(2),
                select: Some(3),
                mode,
                ..SpiSettings::default()
            };
            lines.all(&mut Spi::new(settings));
        }
        for baud in [9600, 300_000, 3_000_000] {
            let settings = UartSettings {
                parity: Parity::Even,
                ..UartSettings::new(1, baud)
            };
            lines.all(&mut Uart::new(settings, 1_000_000));
        }
    }
}
