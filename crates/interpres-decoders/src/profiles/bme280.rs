// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Bosch BME280: temperature, pressure and humidity.
//!
//! The formulas are those of the datasheet, in floating point.

use alloc::{string::String, vec, vec::Vec};

use super::{
    Block, Identity, Profile, Quantity, Reading, Ready, Recognition, Settings, Step, Values, Write,
};

/// Bosch BME280: temperature, pressure and humidity.
pub static BME280: Profile = Profile {
    name: "bme280",
    title: "BME280",
    recognition: Recognition::Identifier(Identity {
        register: 0xd0,
        value: 0x60,
        others: &[
            (0x58, "BMP280, which has no humidity"),
            (0x56, "BMP280 sample, which has no humidity"),
            (0x57, "BMP280 sample, which has no humidity"),
            (0x61, "BME680"),
        ],
    }),
    settings: &[],
    steps,
    warning: None,
    calculate,
};

fn steps(_: &Settings) -> Vec<Step> {
    let block = |name, register, length| {
        Step::Read(Block {
            name,
            register,
            length,
        })
    };
    vec![
        Step::Write(Write {
            only_if: Some((0xf4, 0b11)),
            // Pairs of register and value: one sample of each quantity, once.
            bytes: vec![0xf2, 0x01, 0xf4, 0x25],
            explanation: "takes one measurement, after which the chip sleeps again",
        }),
        Step::Wait(Ready {
            wait_ms: 10,
            register: 0xf3,
            length: 1,
            mask: 0b1001,
            value: 0,
        }),
        block("calibration", 0x88, 26),
        block("humidity calibration", 0xe1, 7),
        block("measurement", 0xf7, 8),
    ]
}

/// What the chip returns for a quantity that it did not measure.
const SKIPPED_20_BITS: u32 = 0x8_0000;
const SKIPPED_16_BITS: u16 = 0x8000;

fn calculate(blocks: &[Vec<u8>], _: &Settings) -> Result<Values, String> {
    let [calibration, humidity, measurement] = blocks else {
        return Err("There must be three blocks".into());
    };
    let unsigned = |index: usize| u16::from_le_bytes([calibration[index], calibration[index + 1]]);
    let signed = |index: usize| {
        f64::from(i16::from_le_bytes([
            calibration[index],
            calibration[index + 1],
        ]))
    };
    let (t1, p1) = (unsigned(0), unsigned(6));
    // Every chip leaves the factory with these, so the bytes are not the real ones.
    if [t1, p1].iter().any(|value| [0, 0xffff].contains(value)) {
        return Err("The calibration is empty, so no value can be calculated".into());
    }
    let twenty_bits = |index: usize| {
        u32::from(measurement[index]) << 12
            | u32::from(measurement[index + 1]) << 4
            | u32::from(measurement[index + 2]) >> 4
    };
    let raw_pressure = twenty_bits(0);
    let raw_temperature = twenty_bits(3);
    let raw_humidity = u16::from_be_bytes([measurement[6], measurement[7]]);

    // Pressure and humidity need the temperature.
    let fine = (raw_temperature != SKIPPED_20_BITS).then(|| {
        let raw = f64::from(raw_temperature);
        let t1 = f64::from(t1);
        let first = (raw / 16384.0 - t1 / 1024.0) * signed(2);
        let second = raw / 131_072.0 - t1 / 8192.0;
        let second = second * second * signed(4);
        first + second
    });
    let pressure = fine
        .filter(|_| raw_pressure != SKIPPED_20_BITS)
        .map(|fine| {
            let p: [f64; 8] = core::array::from_fn(|index| signed(8 + 2 * index));
            pressure(fine, f64::from(raw_pressure), f64::from(p1), &p)
        });
    let humidity = fine
        .filter(|_| raw_humidity != SKIPPED_16_BITS)
        .map(|fine| relative_humidity(fine, f64::from(raw_humidity), calibration[25], humidity));

    let reading = |value: Option<f64>| value.map_or(Reading::Missing, Reading::Number);
    let quantities = vec![
        Quantity {
            name: "Temperature",
            unit: "°C",
            reading: reading(fine.map(|fine| fine / 5120.0)),
            decimals: 2,
            mark: None,
            range: (-40.0, 85.0),
            source: "0xfa-0xfc, calibration 0x88-0x8d",
        },
        Quantity {
            name: "Pressure",
            unit: "hPa",
            reading: reading(pressure.map(|pascals| pascals / 100.0)),
            decimals: 2,
            mark: None,
            range: (300.0, 1100.0),
            source: "0xf7-0xf9, calibration 0x8e-0x9f, temperature",
        },
        Quantity {
            name: "Humidity",
            unit: "%RH",
            reading: reading(humidity),
            decimals: 2,
            mark: None,
            range: (0.0, 100.0),
            source: "0xfd-0xfe, calibration 0xa1 and 0xe1-0xe7, temperature",
        },
    ];
    Ok(Values {
        quantities,
        notices: Vec::new(),
    })
}

/// Pascals. `p` holds the coefficients from `dig_P2` to `dig_P9`.
fn pressure(fine: f64, raw: f64, p1: f64, p: &[f64; 8]) -> f64 {
    let [p2, p3, p4, p5, p6, p7, p8, p9] = *p;
    let base = fine / 2.0 - 64000.0;
    let offset = base * base * p6 / 32768.0 + base * p5 * 2.0;
    let offset = offset / 4.0 + p4 * 65536.0;
    let slope = (p3 * base * base / 524_288.0 + p2 * base) / 524_288.0;
    let slope = (1.0 + slope / 32768.0) * p1;
    let value = (1_048_576.0 - raw - offset / 4096.0) * 6250.0 / slope;
    let correction = p9 * value * value / 2_147_483_648.0 + value * p8 / 32768.0 + p7;
    value + correction / 16.0
}

/// Percentage. `block` holds the registers from 0xe1.
fn relative_humidity(fine: f64, raw: f64, h1: u8, block: &[u8]) -> f64 {
    let h2 = f64::from(i16::from_le_bytes([block[0], block[1]]));
    let h3 = f64::from(block[2]);
    // Two 12-bit values with sign share the middle register.
    let h4 = f64::from(i16::from(block[3].cast_signed()) << 4 | i16::from(block[4] & 0x0f));
    let h5 = f64::from(i16::from(block[5].cast_signed()) << 4 | i16::from(block[4] >> 4));
    let h6 = f64::from(block[6].cast_signed());
    let base = fine - 76800.0;
    let scale = 1.0 + h6 / 67_108_864.0 * base * (1.0 + h3 / 67_108_864.0 * base);
    let value = (raw - (h4 * 64.0 + h5 / 16384.0 * base)) * (h2 / 65536.0 * scale);
    let value = value * (1.0 - f64::from(h1) * value / 524_288.0);
    value.clamp(0.0, 100.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Coefficients and raw values of the example in the BMP280 datasheet, whose
    /// formulas for temperature and pressure are the same.
    fn example() -> Vec<Vec<u8>> {
        let mut calibration = Vec::new();
        for value in [27504_u16, 26435, 64536] {
            calibration.extend(value.to_le_bytes());
        }
        calibration.extend(36477_u16.to_le_bytes());
        for value in [-10685_i16, 3024, 2855, 140, -7, 15500, -14600, 6000] {
            calibration.extend(value.to_le_bytes());
        }
        calibration.extend([0, 75]);
        // H2 = 370, H3 = 0, H4 = 313, H5 = 50, H6 = 30.
        let humidity = vec![0x72, 0x01, 0x00, 0x13, 0x29, 0x03, 0x1e];
        // 415148 and 519888 in 20 bits, and 28000 in 16.
        let measurement = vec![0x65, 0x5a, 0xc0, 0x7e, 0xed, 0x00, 0x6d, 0x60];
        vec![calibration, humidity, measurement]
    }

    fn values(blocks: &[Vec<u8>]) -> [Option<f64>; 3] {
        let values = BME280.values(blocks, &Settings::default());
        let quantities = values.expect("the bytes are valid").quantities;
        [0, 1, 2].map(|index| quantities[index].reading.number())
    }

    /// The integer formula of the BME280 datasheet, which is a second way to
    /// calculate the same humidity.
    fn integer_humidity(fine: i32, raw: i32, h: [i32; 6]) -> f64 {
        let [h1, h2, h3, h4, h5, h6] = h;
        let x = fine - 76800;
        let left = ((raw << 14) - (h4 << 20) - h5 * x + 16384) >> 15;
        let right = (((((x * h6) >> 10) * (((x * h3) >> 11) + 32768)) >> 10) + 2_097_152) * h2;
        let x = left * ((right + 8192) >> 14);
        let x = x - (((((x >> 15) * (x >> 15)) >> 7) * h1) >> 4);
        f64::from(x.clamp(0, 419_430_400) >> 12) / 1024.0
    }

    #[test]
    fn the_datasheet_example_gives_its_results() {
        let [temperature, pressure, _] = values(&example());
        assert!((temperature.expect("measured") - 25.08).abs() < 0.005);
        assert!((pressure.expect("measured") - 1006.5327).abs() < 0.0005);
    }

    #[test]
    fn humidity_matches_the_integer_formula() {
        for raw in [20000_u16, 28000, 33000] {
            let mut blocks = example();
            blocks[2][6..].copy_from_slice(&raw.to_be_bytes());
            let value = values(&blocks)[2].expect("measured");
            let expected = integer_humidity(128_422, raw.into(), [75, 370, 0, 313, 50, 30]);
            assert!((value - expected).abs() < 0.05, "{value} {expected}");
        }
    }

    #[test]
    fn negative_coefficients_keep_their_sign() {
        let mut blocks = example();
        // H4 = -20, H5 = -30 and H6 = -5.
        blocks[1] = vec![0x72, 0x01, 0x00, 0xfe, 0x2c, 0xfe, 0xfb];
        let value = values(&blocks)[2].expect("measured");
        let expected = integer_humidity(128_422, 28000, [75, 370, 0, -20, -30, -5]);
        assert!((value - expected).abs() < 0.05, "{value} {expected}");
    }

    #[test]
    fn what_was_not_measured_has_no_value() {
        let mut blocks = example();
        blocks[2][6..].copy_from_slice(&[0x80, 0]);
        assert!(matches!(values(&blocks), [Some(_), Some(_), None]));
        blocks[2] = vec![0x80, 0, 0, 0x80, 0, 0, 0x80, 0];
        assert_eq!(values(&blocks), [None; 3]);
    }

    #[test]
    fn missing_or_empty_data_gives_no_values() {
        let mut blocks = example();
        blocks[2].pop();
        let error = BME280
            .values(&blocks, &Settings::default())
            .expect_err("a byte is missing");
        assert_eq!(error, "The measurement at 0xf7 is incomplete: 7 of 8 bytes");
        assert!(BME280.values(&blocks[..1], &Settings::default()).is_err());
        for empty in [0, 0xff] {
            let mut blocks = example();
            blocks[0].fill(empty);
            let error = BME280
                .values(&blocks, &Settings::default())
                .expect_err("it is empty");
            assert!(error.contains("calibration is empty"));
        }
    }

    #[test]
    fn other_chips_are_named() {
        assert_eq!(BME280.check_identity(0x60), Ok(()));
        let error = BME280.check_identity(0x58).expect_err("another chip");
        assert!(error.contains("BMP280, which has no humidity"));
        let error = BME280.check_identity(0x12).expect_err("another chip");
        assert!(error.contains("is 0x12 and not 0x60"));
    }
}
