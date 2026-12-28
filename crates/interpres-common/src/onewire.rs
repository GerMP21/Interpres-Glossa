// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! How the temperatures of a DS18B20 are written, for every client and the report.

/// A temperature with the decimals that its resolution has: 0.5 °C with 9 bits, and half
/// of the step with each one more.
#[must_use]
pub fn celsius(value: f64, resolution_bits: u8) -> String {
    let decimals = usize::from(resolution_bits.saturating_sub(8)).clamp(1, 4);
    format!("{value:.decimals$} °C")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_decimals_are_those_of_the_resolution() {
        for (value, bits, text) in [
            (21.5, 9, "21.5 °C"),
            (21.25, 10, "21.25 °C"),
            (-10.125, 11, "-10.125 °C"),
            (25.0625, 12, "25.0625 °C"),
            (85.0, 12, "85.0000 °C"),
        ] {
            assert_eq!(celsius(value, bits), text);
        }
    }
}
