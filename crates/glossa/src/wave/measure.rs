// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Times and frequencies, never finer than the rate of the capture.

const UNITS: [(&str, u32); 4] = [("s", 0), ("ms", 3), ("µs", 6), ("ns", 9)];

/// The time of some samples, with the digits that the rate allows.
#[must_use]
pub fn time_text(samples: f64, rate_hz: u64) -> String {
    let seconds = samples / rate_hz as f64;
    // The largest unit that has something before the point.
    let unit = UNITS
        .iter()
        .find(|(_, power)| seconds.abs() * 10_f64.powi(power.cast_signed()) >= 1.0);
    let (name, power) = match unit {
        Some(unit) => *unit,
        None if samples == 0.0 => ("s", 0),
        None => ("ns", 9),
    };
    let digits = rate_hz
        .saturating_sub(1)
        .checked_ilog10()
        .map_or(0, |digits| digits + 1);
    let decimals = digits.saturating_sub(power) as usize;
    let value = seconds * 10_f64.powi(power.cast_signed());
    format!("{value:.decimals$} {name}")
}

/// A frequency with four digits.
#[must_use]
pub fn frequency_text(hz: f64) -> String {
    let (value, unit) = match hz {
        1e6.. => (hz / 1e6, "MHz"),
        1e3.. => (hz / 1e3, "kHz"),
        _ => (hz, "Hz"),
    };
    let decimals = match value {
        1000.0.. => 0,
        100.0.. => 1,
        10.0.. => 2,
        _ => 3,
    };
    format!("{value:.decimals$} {unit}")
}

/// Between which frequencies a period of some samples is. Each end can be up to one
/// sample away from its place.
#[must_use]
pub fn frequencies(samples: u64, rate_hz: u64) -> Option<(f64, f64)> {
    let rate = rate_hz as f64;
    (samples > 1).then(|| (rate / (samples + 1) as f64, rate / (samples - 1) as f64))
}

/// A distance between marks of the ruler that is easy to read: 1, 2 or 5 and zeros.
#[must_use]
pub fn step(least: f64) -> f64 {
    let power = 10_f64.powf(least.log10().floor());
    let steps = [1.0, 2.0, 5.0, 10.0].map(|step| step * power);
    steps
        .into_iter()
        .find(|step| *step >= least)
        .unwrap_or(steps[3])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_not_finer_than_a_sample() {
        assert_eq!(time_text(10.0, 1_000_000), "10 µs");
        assert_eq!(time_text(1500.0, 1_000_000), "1.500 ms");
        assert_eq!(time_text(1.0, 24_000_000), "42 ns");
        assert_eq!(time_text(24_000_000.0, 24_000_000), "1.00000000 s");
        assert_eq!(time_text(0.0, 1000), "0.000 s");
        assert_eq!(time_text(5.0, 1000), "5 ms");
    }

    #[test]
    fn a_frequency_has_its_doubt() {
        assert_eq!(frequency_text(100_000.0), "100.0 kHz");
        assert_eq!(frequency_text(2.5), "2.500 Hz");
        let (low, high) = frequencies(10, 1_000_000).expect("it is a period");
        assert_eq!(frequency_text(low), "90.91 kHz");
        assert_eq!(frequency_text(high), "111.1 kHz");
        assert_eq!(frequencies(1, 1000), None);
    }

    #[test]
    fn marks_are_easy_to_read() {
        for (least, expected) in [(0.9, 1.0), (1.1, 2.0), (30.0, 50.0), (51.0, 100.0)] {
            assert!((step(least) - expected).abs() < 1e-9, "{least}");
        }
    }
}
