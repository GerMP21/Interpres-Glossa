// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The samples of a capture, with summaries of blocks of 16, 256, 4096… samples. Each
//! block says which channels were low and which were high at some moment, so a pulse
//! of one sample is there at every zoom, and drawing costs the same with any length.

/// Blocks of a level in one of the next.
const FACTOR: usize = 16;
/// The last one has blocks of 16^7 samples, which is more than the most that is kept.
const LEVELS: usize = 7;
/// Most bytes of samples in memory. Longer captures are only shown in part.
pub const MOST_BYTES: usize = 256 << 20;

#[derive(Debug)]
pub struct Summary {
    /// Bytes of each sample.
    unit: usize,
    samples: Vec<u8>,
    /// For each block, the channels that were low, and then those that were high.
    levels: [Vec<u8>; LEVELS],
}

/// Up to eight bytes, with the first channel in the lowest bit.
fn bits(bytes: &[u8]) -> u64 {
    if let Ok(whole) = bytes.try_into() {
        return u64::from_le_bytes(whole);
    }
    let ordered = bytes.iter().rev();
    ordered.fold(0, |all, byte| all << 8 | u64::from(*byte))
}

/// What a channel does in some pixels.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Shape {
    Low,
    High,
    /// It changes more often than what can be drawn.
    Busy,
}

/// Pixels with the same shape.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Run {
    pub from: f32,
    pub to: f32,
    pub shape: Shape,
}

/// The part of the capture that is visible.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Window {
    /// First sample. It can be between two.
    pub start: f64,
    /// Samples in each pixel.
    pub per_pixel: f64,
}

impl Window {
    #[must_use]
    pub fn sample_at(self, x: f64) -> f64 {
        self.start + x * self.per_pixel
    }

    #[must_use]
    pub fn pixel_of(self, sample: f64) -> f64 {
        (sample - self.start) / self.per_pixel
    }
}

impl Summary {
    #[must_use]
    pub fn new(unit: usize) -> Self {
        Self {
            unit,
            samples: Vec::new(),
            levels: Default::default(),
        }
    }

    /// Samples that can be shown.
    #[must_use]
    pub fn len(&self) -> usize {
        self.samples.len() / self.unit
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }

    /// Bytes that it takes.
    #[must_use]
    pub fn memory(&self) -> usize {
        self.samples.capacity() + self.levels.iter().map(Vec::capacity).sum::<usize>()
    }

    /// Reserves the memory for some samples at once.
    pub fn reserve(&mut self, samples: usize) {
        let bytes = samples.saturating_mul(self.unit).min(MOST_BYTES);
        self.samples.reserve_exact(bytes);
        let mut blocks = bytes / self.unit;
        for level in &mut self.levels {
            blocks = blocks.div_ceil(FACTOR);
            level.reserve_exact(blocks * 2 * self.unit);
        }
    }

    /// Adds whole samples. Returns whether all of them fit.
    pub fn push(&mut self, data: &[u8]) -> bool {
        let unit = self.unit;
        let room = (MOST_BYTES - self.samples.len()) / unit * unit;
        let fits = data.len() <= room;
        let before = self.len();
        self.samples
            .extend_from_slice(&data[..data.len().min(room)]);
        // Blocks that were whole before do not change.
        let mut whole = before / FACTOR;
        self.levels[0].truncate(whole * 2 * unit);
        for block in self.samples[whole * FACTOR * unit..].chunks(FACTOR * unit) {
            // Several samples at once, if they fill the words.
            let size = if block.len().is_multiple_of(8) && unit.is_power_of_two() {
                8
            } else {
                unit
            };
            let (mut low, mut high) = (0, 0);
            for word in block.chunks_exact(size) {
                let word = bits(word);
                low |= !word;
                high |= word;
            }
            let mut rest = size;
            while rest > unit {
                rest /= 2;
                low |= low >> (8 * rest);
                high |= high >> (8 * rest);
            }
            self.levels[0].extend_from_slice(&low.to_le_bytes()[..unit]);
            self.levels[0].extend_from_slice(&high.to_le_bytes()[..unit]);
        }
        for level in 1..LEVELS {
            whole /= FACTOR;
            let (below, above) = self.levels.split_at_mut(level);
            let (below, above) = (&below[level - 1], &mut above[0]);
            above.truncate(whole * 2 * unit);
            for block in below[whole * FACTOR * 2 * unit..].chunks(FACTOR * 2 * unit) {
                let mut seen = [0_u8; 16];
                for part in block.chunks_exact(2 * unit) {
                    for (all, byte) in seen.iter_mut().zip(part) {
                        *all |= byte;
                    }
                }
                above.extend_from_slice(&seen[..2 * unit]);
            }
        }
        fits
    }

    /// The level of a channel in a sample that exists.
    #[must_use]
    pub fn is_high(&self, channel: usize, sample: usize) -> bool {
        self.samples[sample * self.unit + channel / 8] >> (channel % 8) & 1 == 1
    }

    /// The channels that were low, and those that were high, in some samples that exist.
    /// Each channel is a bit.
    #[must_use]
    pub fn seen(&self, from: usize, to: usize) -> (u64, u64) {
        let unit = self.unit;
        let all = u64::MAX >> (64 - 8 * unit);
        let (mut low, mut high) = (0, 0);
        let mut at = from;
        while at < to && low & high != all {
            let (mut size, mut level) = (1, None);
            // The largest block that starts here and does not pass the end.
            while level != Some(LEVELS - 1)
                && at.is_multiple_of(size * FACTOR)
                && at + size * FACTOR <= to
            {
                size *= FACTOR;
                level = Some(level.map_or(0, |level| level + 1));
            }
            if let Some(level) = level {
                let place = at / size * 2 * unit;
                low |= bits(&self.levels[level][place..place + unit]);
                high |= bits(&self.levels[level][place + unit..place + 2 * unit]);
            } else {
                let sample = bits(&self.samples[at * unit..(at + 1) * unit]);
                low |= !sample & all;
                high |= sample;
            }
            at += size;
        }
        (low, high)
    }

    /// What to draw for some channels, from left to right and without holes, until the
    /// last sample or the last pixel.
    #[must_use]
    pub fn runs(&self, channels: &[usize], window: Window, width: u32) -> Vec<Vec<Run>> {
        let mut runs: Vec<Vec<Run>> = vec![Vec::new(); channels.len()];
        let mut add = |from: f64, to: f64, (low, high): (u64, u64)| {
            let (from, to) = (from.max(0.0) as f32, to.min(f64::from(width)) as f32);
            for (runs, channel) in runs.iter_mut().zip(channels) {
                let shape = match (low >> channel & 1, high >> channel & 1) {
                    (1, 1) => Shape::Busy,
                    (_, 1) => Shape::High,
                    _ => Shape::Low,
                };
                match runs.last_mut() {
                    Some(last) if last.shape == shape => last.to = to,
                    _ => runs.push(Run { from, to, shape }),
                }
            }
        };
        let length = self.len();
        if window.per_pixel <= 1.0 {
            let first = window.start.max(0.0) as usize;
            let end = window.sample_at(width.into()).ceil().max(0.0) as usize;
            for sample in first..end.min(length) {
                let place = window.pixel_of(sample as f64);
                let next = window.pixel_of((sample + 1) as f64);
                add(place, next, self.seen(sample, sample + 1));
            }
            return runs;
        }
        // Whole blocks are faster, and this is less than a tenth of a pixel.
        let mut block = 1;
        while (block * FACTOR * FACTOR) as f64 <= window.per_pixel {
            block *= FACTOR;
        }
        let edge = |pixel: u32| {
            let sample = window.sample_at(pixel.into()).max(0.0) as usize;
            if pixel == width || sample >= length {
                sample.min(length)
            } else {
                sample / block * block
            }
        };
        for pixel in 0..width {
            // The next pixel starts where this one ends, so no sample is skipped.
            let (from, to) = (edge(pixel), edge(pixel + 1));
            if from < to {
                add(pixel.into(), f64::from(pixel) + 1.0, self.seen(from, to));
            }
        }
        runs
    }

    /// The change of a channel that is nearest to a sample, not farther than `reach`.
    /// It is the first sample with the new level.
    #[must_use]
    pub fn change_near(&self, channel: usize, sample: usize, reach: usize) -> Option<usize> {
        let changes = |at: usize| {
            at > 0 && at < self.len() && self.is_high(channel, at) != self.is_high(channel, at - 1)
        };
        (0..=reach).find_map(|far| {
            let before = sample.checked_sub(far).filter(|at| changes(*at));
            before.or_else(|| Some(sample + far).filter(|at| changes(*at)))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn summary(samples: &[u8], piece: usize) -> Summary {
        let mut summary = Summary::new(1);
        for piece in samples.chunks(piece) {
            assert!(summary.push(piece));
        }
        summary
    }

    #[test]
    fn a_pulse_of_one_sample_is_seen_at_every_zoom() {
        const LENGTH: usize = 300_000;
        for place in [0, 1, 15, 16, 4095, 4096, 123_456, LENGTH - 1] {
            let mut samples = vec![0; LENGTH];
            samples[place] = 0b10;
            let summary = summary(&samples, 7001);
            for width in [1, 7, 360, 1200] {
                let whole = Window {
                    start: 0.0,
                    per_pixel: LENGTH as f64 / f64::from(width),
                };
                let all = summary.runs(&[0, 1], whole, width);
                let runs = &all[1];
                let busy = runs.iter().filter(|run| run.shape != Shape::Low);
                assert_eq!(busy.count(), 1, "{place} in {width}");
                // The other channels are quiet.
                assert_eq!(all[0].len(), 1);
            }
            let mut per_pixel = 0.01;
            while per_pixel < 20_000.0 {
                let window = Window {
                    start: place as f64 - 100.0 * per_pixel,
                    per_pixel,
                };
                let runs = &summary.runs(&[1], window, 360)[0];
                assert!(
                    runs.iter().any(|run| run.shape != Shape::Low),
                    "{place} with {per_pixel}"
                );
                per_pixel *= 1.7;
            }
        }
    }

    #[test]
    fn the_summary_says_the_same_as_the_samples() {
        let mut noise = 1_u32;
        let samples: Vec<u8> = (0..70_000)
            .map(|at: u32| {
                noise ^= noise << 13;
                noise ^= noise >> 17;
                noise ^= noise << 5;
                // Long quiet parts and some noise.
                if (at / 5000).is_multiple_of(3) {
                    noise as u8
                } else {
                    0x0f
                }
            })
            .collect();
        for piece in [1000, 70_000] {
            let summary = summary(&samples, piece);
            for (from, to) in [
                (0, 70_000),
                (5001, 14_999),
                (17, 18),
                (4999, 5001),
                (255, 4097),
            ] {
                let part = &samples[from..to];
                let low = part.iter().fold(0, |all, sample| all | !sample);
                let high = part.iter().fold(0, |all, sample| all | sample);
                assert_eq!(summary.seen(from, to), (low.into(), high.into()));
            }
        }
    }

    #[test]
    fn samples_of_two_bytes_have_sixteen_channels() {
        let mut summary = Summary::new(2);
        for _ in 0..100 {
            summary.push(&[0x01, 0x80]);
        }
        assert_eq!(summary.len(), 100);
        assert_eq!(summary.seen(0, 100), (0x7ffe, 0x8001));
    }

    #[test]
    fn changes_are_exact_when_they_fit() {
        let summary = summary(&[0, 0, 1, 1, 1, 0], 6);
        let window = Window {
            start: 1.0,
            per_pixel: 0.1,
        };
        let runs = &summary.runs(&[0], window, 100)[0];
        let places: Vec<_> = runs
            .iter()
            .map(|run| (run.from.round(), run.to.round()))
            .collect();
        // It ends with the last sample, before the last pixel.
        assert_eq!(places, [(0.0, 10.0), (10.0, 40.0), (40.0, 50.0)]);
        assert_eq!(summary.change_near(0, 4, 3), Some(5));
        assert_eq!(summary.change_near(0, 3, 3), Some(2));
        assert_eq!(summary.change_near(0, 0, 1), None);
    }
}
