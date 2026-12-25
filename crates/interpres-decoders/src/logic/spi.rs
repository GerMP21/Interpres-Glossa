// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! SPI in its four modes, which say the level of the idle clock and the edge that
//! samples.

use super::{Annotation, Cycles, Decoder, What, level};
use alloc::vec::Vec;

/// Which channels SPI uses, numbered from 0, and how.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SpiSettings {
    /// The one with the clock.
    pub clock: u32,
    /// The one with what the controller sends.
    pub mosi: Option<u32>,
    /// The one with what the chip sends.
    pub miso: Option<u32>,
    /// Without it, the first edge of the capture is taken as the start of a word.
    pub select: Option<u32>,
    /// Whether the chip is selected with a high level.
    pub select_high: bool,
    /// From 0 to 3.
    pub mode: u8,
    /// Bits of each word, 32 at most.
    pub bits: u8,
    /// Whether the lowest bit goes first. The highest is usual.
    pub lowest_first: bool,
}

impl Default for SpiSettings {
    fn default() -> Self {
        Self {
            clock: 0,
            mosi: None,
            miso: None,
            select: None,
            select_high: false,
            mode: 0,
            bits: 8,
            lowest_first: false,
        }
    }
}

/// Decodes the traffic of an SPI bus.
#[derive(Debug)]
pub struct Spi {
    settings: SpiSettings,
    levels: Option<u64>,
    /// The capture started with the chip selected.
    doubtful: bool,
    word: [u32; 2],
    count: u8,
    start: u64,
    last_edge: u64,
    cycles: Cycles,
    found: Vec<Annotation>,
}

impl Spi {
    /// Decodes with these settings.
    #[must_use]
    pub fn new(mut settings: SpiSettings) -> Self {
        settings.bits = settings.bits.clamp(1, 32);
        Self {
            settings,
            levels: None,
            doubtful: false,
            word: [0; 2],
            count: 0,
            start: 0,
            last_edge: 0,
            cycles: Cycles::default(),
            found: Vec::new(),
        }
    }

    fn selected(&self, levels: u64) -> bool {
        let select = self.settings.select;
        select.is_none_or(|select| level(levels, select) == self.settings.select_high)
    }

    fn cut(&mut self, end: u64) {
        if self.count > 0 {
            let mut piece = Annotation::piece(self.start, end, self.count);
            piece.doubtful = self.doubtful;
            self.found.push(piece);
        }
        self.count = 0;
        self.word = [0; 2];
        self.cycles.last = None;
    }

    fn sample(&mut self, at: u64, levels: u64) {
        let SpiSettings {
            mosi,
            miso,
            bits,
            lowest_first,
            ..
        } = self.settings;
        if self.count == 0 {
            self.start = at;
        }
        for (word, line) in self.word.iter_mut().zip([mosi, miso]) {
            let bit = u32::from(line.is_some_and(|line| level(levels, line)));
            if lowest_first {
                *word |= bit << self.count;
            } else {
                *word = *word << 1 | bit;
            }
        }
        self.count += 1;
        self.last_edge = at;
        if self.count == bits {
            let what = What::Transfer {
                mosi: mosi.map(|_| self.word[0]),
                miso: miso.map(|_| self.word[1]),
            };
            let mut annotation = Annotation::new(self.start, at, what);
            annotation.doubtful = self.doubtful;
            self.found.push(annotation);
            self.count = 0;
            self.word = [0; 2];
        }
    }
}

impl Decoder for Spi {
    fn change(&mut self, at: u64, levels: u64) {
        let Some(old) = self.levels.replace(levels) else {
            self.doubtful = self.settings.select.is_some() && self.selected(levels);
            return;
        };
        let (was, is) = (self.selected(old), self.selected(levels));
        let clock = level(levels, self.settings.clock);
        if was && is && level(old, self.settings.clock) != clock {
            // Modes 0 and 3 sample when the clock rises, and 1 and 2 when it falls.
            if clock == matches!(self.settings.mode, 0 | 3) {
                self.cycles.edge(at);
                // If the data changed in the same sample, it was after the edge.
                self.sample(at, old);
            }
        }
        if was && !is {
            self.cut(at - 1);
            self.doubtful = false;
        }
    }

    fn end(&mut self, samples: u64) {
        if samples > 0 {
            self.cut(samples - 1);
        }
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
    use super::{
        super::{Problem, tests::*},
        *,
    };

    const CLOCK: u32 = 0;
    const MOSI: u32 = 1;
    const MISO: u32 = 2;
    const SELECT: u32 = 3;

    fn settings(mode: u8) -> SpiSettings {
        SpiSettings {
            clock: CLOCK,
            mosi: Some(MOSI),
            miso: Some(MISO),
            select: Some(SELECT),
            mode,
            ..SpiSettings::default()
        }
    }

    /// Sends bits with a clock of 6 samples.
    fn draw(mode: u8, words: &[(u8, u8)], bits: usize) -> Lines {
        let idle = mode >= 2;
        let mut lines = Lines::new(1 << SELECT | u64::from(idle));
        lines.wait(10);
        lines.set(SELECT, false);
        lines.wait(5);
        let all = words.iter().flat_map(|(mosi, miso)| {
            (0..8)
                .rev()
                .map(move |bit| (mosi >> bit & 1 == 1, miso >> bit & 1 == 1))
        });
        for (mosi, miso) in all.take(bits) {
            // With an odd mode, the data changes in the first edge and not before it.
            for clock in if mode.is_multiple_of(2) {
                [idle, !idle]
            } else {
                [!idle, idle]
            } {
                lines.set(CLOCK, clock);
                if clock == (idle ^ (mode % 2 == 1)) {
                    lines.set(MOSI, mosi);
                    lines.set(MISO, miso);
                }
                lines.wait(3);
            }
        }
        lines.set(CLOCK, idle);
        lines.wait(5);
        lines.set(SELECT, true);
        lines.wait(10);
        lines
    }

    fn transfer(mosi: u32, miso: u32) -> What {
        What::Transfer {
            mosi: Some(mosi),
            miso: Some(miso),
        }
    }

    #[test]
    fn every_mode_reads_the_identity_of_a_memory() {
        let words = [(0x9f, 0xff), (0xff, 0xef), (0x00, 0x40), (0xa5, 0x18)];
        let expected = words.map(|(mosi, miso)| transfer(mosi.into(), miso.into()));
        for mode in 0..4 {
            let lines = draw(mode, &words, 32);
            let mut decoder = Spi::new(settings(mode));
            let found = lines.all(&mut decoder);
            assert_eq!(whats(&found), expected, "mode {mode}");
            assert!(found.iter().all(|a| !a.doubtful && a.problem.is_none()));
            assert_eq!(decoder.shortest_cycle(), Some(6));
        }
    }

    #[test]
    fn a_word_that_was_cut_is_a_piece() {
        let found = draw(0, &[(0x9f, 0xff), (0x80, 0)], 11);
        let found = found.all(&mut Spi::new(settings(0)));
        assert_eq!(
            whats(&found),
            [transfer(0x9f, 0xff), What::Piece { bits: 3 }]
        );
        assert_eq!(found[1].problem, Some(Problem::Incomplete));
    }

    #[test]
    fn a_late_start_is_doubtful() {
        let lines = draw(0, &[(0x9f, 0xff), (0x55, 0xaa)], 16);
        let found = lines.decode(&mut Spi::new(settings(0)), 40, lines.at);
        assert!(!found.is_empty() && found.iter().all(|a| a.doubtful));
    }

    #[test]
    fn words_can_have_another_size_and_order() {
        let lines = draw(0, &[(0x12, 0x34), (0x56, 0x78)], 16);
        let wide = SpiSettings {
            bits: 16,
            miso: None,
            ..settings(0)
        };
        let what = What::Transfer {
            mosi: Some(0x1256),
            miso: None,
        };
        assert_eq!(whats(&lines.all(&mut Spi::new(wide))), [what]);
        let reversed = SpiSettings {
            lowest_first: true,
            select: None,
            ..settings(0)
        };
        let found = whats(&lines.all(&mut Spi::new(reversed)));
        assert_eq!(found[0], transfer(0x48, 0x2c));
    }
}
