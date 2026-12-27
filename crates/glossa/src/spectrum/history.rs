// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What a chart of a spectrum needs, without drawing: the last sweep, the highest
//! levels and a bounded history.

use std::collections::VecDeque;

use interpres_client::{SpectrumPeak, SpectrumSweep};
use interpres_common::spectrum::Summary;

/// Sweeps that are kept. The file has all of them.
pub const MOST_SWEEPS: usize = 600;
/// Columns of the history. More would not fit in the screen.
const MOST_COLUMNS: usize = 1024;
/// The levels never fill less than this.
const LEAST_RANGE_DB: f32 = 30.0;

#[derive(Clone, Debug, Default)]
pub struct History {
    summary: Summary,
    last: Vec<f32>,
    lowest: f32,
    /// Number of each sweep and its levels in columns, from the oldest.
    rows: VecDeque<(u32, Vec<f32>)>,
    /// Number of the last sweep.
    number: u32,
}

/// The highest of the levels that fall in each column, so that a narrow signal never
/// disappears.
#[must_use]
pub fn columns(levels: &[f32], count: usize) -> Vec<f32> {
    let count = count.clamp(1, levels.len().max(1));
    (0..count)
        .map(|column| {
            let from = column * levels.len() / count;
            let to = (column + 1) * levels.len() / count;
            let part = levels.get(from..to).unwrap_or_default();
            part.iter().copied().fold(f32::NEG_INFINITY, f32::max)
        })
        .collect()
}

impl History {
    /// Adds a sweep. The first one is only counted, because the receiver was settling.
    pub fn add(&mut self, sweep: &SpectrumSweep) {
        self.number = sweep.number;
        if sweep.number <= 1 {
            return;
        }
        if self.summary.add(sweep).is_err() {
            // Another range. The daemon does not do it, but another computer may.
            *self = Self {
                number: sweep.number,
                ..Self::default()
            };
            let _ = self.summary.add(sweep);
        }
        let first = self.last.is_empty();
        self.last = sweep.levels().map(|(_, level, _)| level).collect();
        let lowest = self.last.iter().copied().fold(f32::INFINITY, f32::min);
        self.lowest = if first {
            lowest
        } else {
            self.lowest.min(lowest)
        };
        self.rows
            .push_back((sweep.number, columns(&self.last, MOST_COLUMNS)));
        if self.rows.len() > MOST_SWEEPS {
            self.rows.pop_front();
        }
    }

    #[must_use]
    pub fn number(&self) -> u32 {
        self.number
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.last.is_empty()
    }

    /// Levels of each sweep.
    #[must_use]
    pub fn len(&self) -> usize {
        self.last.len()
    }

    /// Sweeps that can be seen.
    #[must_use]
    pub fn sweeps(&self) -> usize {
        self.rows.len()
    }

    #[must_use]
    pub fn last(&self) -> &[f32] {
        &self.last
    }

    /// Frequency, highest level and whether the receiver can have produced it.
    #[must_use]
    pub fn highest(&self) -> &[(u64, f32, bool)] {
        self.summary.highest()
    }

    #[must_use]
    pub fn peaks(&self) -> Vec<SpectrumPeak> {
        self.summary.peaks()
    }

    /// The level that is nearest to a frequency.
    #[must_use]
    pub fn nearest(&self, hz: u64) -> Option<usize> {
        let levels = self.highest().iter().enumerate();
        let near = levels.min_by_key(|(_, (own, _, _))| own.abs_diff(hz));
        near.map(|(index, _)| index)
    }

    /// Lowest and highest level of the scale, in tens of decibels.
    #[must_use]
    pub fn scale(&self) -> (f32, f32) {
        let highest = self.highest().iter().map(|own| own.1);
        let highest = highest.fold(f32::NEG_INFINITY, f32::max);
        if self.is_empty() {
            return (-LEAST_RANGE_DB, 0.0);
        }
        // With some room, so that no line is over an edge.
        let low = ((self.lowest - 2.0) / 10.0).floor() * 10.0;
        let high = ((highest + 2.0) / 10.0).ceil() * 10.0;
        (low, high.max(low + LEAST_RANGE_DB))
    }

    /// A picture of the history with three bytes for each point, and its size. The
    /// newest sweep is at the top. Sweeps that do not fit are joined by their highest
    /// level, so that a short signal never disappears.
    #[must_use]
    pub fn picture(&self, width: usize, height: usize) -> (Vec<u8>, usize, usize) {
        let columns_of = |row: &[f32]| columns(row, width);
        let Some((_, any)) = self.rows.back() else {
            return (Vec::new(), 0, 0);
        };
        let wide = columns_of(any).len();
        let joined = self.rows.len().div_ceil(height.max(1)).max(1) as u32;
        let (low, high) = self.scale();
        let mut picture = Vec::with_capacity(wide * height * 3);
        let mut high_rows = 0;
        let rows: Vec<_> = self.rows.iter().rev().collect();
        // By their number, so that the same sweeps stay together when others arrive.
        for group in rows.chunk_by(|a, b| a.0 / joined == b.0 / joined) {
            let mut levels = vec![f32::NEG_INFINITY; wide];
            for (_, row) in group {
                for (level, new) in levels.iter_mut().zip(columns_of(row)) {
                    *level = level.max(new);
                }
            }
            for level in levels {
                picture.extend(color((level - low) / (high - low)));
            }
            high_rows += 1;
        }
        (picture, wide, high_rows)
    }
}

/// From dark to light, so that the hue is not needed. `part` goes from 0 to 1.
#[must_use]
pub fn color(part: f32) -> [u8; 3] {
    const STEPS: [[f32; 3]; 5] = [
        [6.0, 8.0, 32.0],
        [58.0, 28.0, 112.0],
        [176.0, 56.0, 96.0],
        [244.0, 152.0, 60.0],
        [255.0, 250.0, 214.0],
    ];
    let place = part.clamp(0.0, 1.0) * (STEPS.len() - 1) as f32;
    let index = (place as usize).min(STEPS.len() - 2);
    let rest = place - index as f32;
    std::array::from_fn(|own| {
        let (from, to) = (STEPS[index][own], STEPS[index + 1][own]);
        (from + (to - from) * rest).round() as u8
    })
}

#[cfg(test)]
mod tests {
    use interpres_client::SpectrumPart;

    use super::*;

    fn sweep(number: u32, levels: Vec<f32>) -> SpectrumSweep {
        SpectrumSweep {
            number,
            parts: vec![SpectrumPart {
                low_hz: 433_000_000,
                step_hz: 1000.0,
                samples: 100,
                levels,
            }],
        }
    }

    #[test]
    fn a_narrow_signal_stays_when_there_is_less_room() {
        let mut levels = vec![-20.0; 5000];
        levels[3333] = 5.0;
        for count in [1, 7, 300, 4999, 5000, 9000] {
            let columns = columns(&levels, count);
            assert_eq!(columns.len(), count.min(5000));
            assert_eq!(columns.iter().filter(|own| **own == 5.0).count(), 1);
        }
        assert_eq!(columns(&[], 10).len(), 1);
    }

    #[test]
    fn the_first_sweep_does_not_count() {
        let mut history = History::default();
        history.add(&sweep(1, vec![40.0; 8]));
        assert!(history.is_empty() && history.highest().is_empty());
        assert_eq!(history.number(), 1);
        history.add(&sweep(2, vec![-20.0; 8]));
        assert_eq!(history.scale(), (-30.0, 0.0));
        assert_eq!(history.sweeps(), 1);
    }

    #[test]
    fn a_short_signal_stays_in_the_highest_levels_and_in_the_picture() {
        let mut history = History::default();
        for number in 1..=500 {
            let mut levels = vec![-20.0; 64];
            if number == 100 {
                levels[10] = 15.0;
            }
            history.add(&sweep(number, levels));
        }
        assert_eq!(history.highest()[10].1, 15.0);
        assert_eq!(history.last()[10], -20.0);
        assert_eq!(history.peaks()[0].hz, 433_010_000);
        // 499 sweeps in 100 rows.
        let (picture, width, height) = history.picture(32, 100);
        assert!(width == 32 && height <= 101, "{width} {height}");
        assert_eq!(picture.len(), width * height * 3);
        let (points, _) = picture.as_chunks::<3>();
        let (dark, light) = (color(10.0 / 50.0), color(45.0 / 50.0));
        assert_eq!(points.iter().filter(|own| **own == light).count(), 1);
        assert_eq!(points.iter().filter(|own| **own != dark).count(), 1);
    }

    /// The longest capture has 3600 sweeps, of up to 8192 levels.
    #[test]
    fn the_longest_capture_does_not_fill_the_memory() {
        let mut history = History::default();
        for number in 1..=3600 {
            history.add(&sweep(number, vec![-20.0; 8192]));
        }
        assert_eq!(history.number(), 3600);
        assert_eq!(history.sweeps(), MOST_SWEEPS);
        assert!(history.rows.iter().all(|row| row.1.len() == MOST_COLUMNS));
        assert_eq!(history.rows[0].0, 3001);
    }

    #[test]
    fn a_stronger_level_is_always_lighter() {
        let light = |part: f32| {
            let [red, green, blue] = color(part).map(f32::from);
            0.2126 * red + 0.7152 * green + 0.0722 * blue
        };
        let steps: Vec<_> = (0..=50_u8).map(|n| light(f32::from(n) / 50.0)).collect();
        assert!(steps.is_sorted_by(|a, b| a < b), "{steps:?}");
        assert_eq!(color(f32::NEG_INFINITY), color(0.0));
        assert_eq!(color(7.0), color(1.0));
    }

    #[test]
    fn a_frequency_finds_its_level() {
        let mut history = History::default();
        assert_eq!(history.nearest(1), None);
        history.add(&sweep(2, vec![-20.0; 8]));
        assert_eq!(history.nearest(433_002_400), Some(2));
        assert_eq!(history.nearest(u64::MAX), Some(7));
    }
}
