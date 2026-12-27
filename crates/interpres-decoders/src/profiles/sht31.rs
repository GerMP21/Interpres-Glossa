// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Sensirion SHT31: temperature and humidity. A command measures once, and each value
//! comes with its CRC.

use alloc::{format, string::String, vec, vec::Vec};

use super::{
    Mark, Profile, Quantity, Reading, Receive, Recognition, Settings, Step, Values, Write,
};

/// Sensirion SHT31: temperature and humidity.
pub static SHT31: Profile = Profile {
    name: "sht31",
    title: "SHT31",
    recognition: Recognition::Content {
        reason: "Other chips use its addresses, 0x44 and 0x45, and other sensors of the same \
                 maker answer in the same way",
        check,
    },
    settings: &[],
    steps,
    warning: None,
    calculate,
};

fn steps(_: &Settings) -> Vec<Step> {
    vec![
        Step::Write(Write {
            only_if: None,
            // The most accurate one, without holding the clock of the bus.
            bytes: vec![0x24, 0x00],
            explanation: "measures once and changes nothing that lasts. On another chip it \
                          would do something else",
        }),
        Step::Receive(Receive {
            name: "measurement",
            // The longest one takes 15.5 ms.
            wait_ms: 20,
            length: 6,
        }),
    ]
}

/// The one of the datasheet: polynomial 0x31, from 0xff.
fn crc(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0xff, |crc, byte| {
        (0..8).fold(crc ^ byte, |crc, _| {
            let next = crc << 1;
            if crc & 0x80 == 0 { next } else { next ^ 0x31 }
        })
    })
}

fn check(blocks: &[Vec<u8>], _: &Settings) -> Result<(), String> {
    let measurement = &blocks[0];
    for (name, bytes) in ["temperature", "humidity"]
        .iter()
        .zip(measurement.chunks(3))
    {
        if crc(&bytes[..2]) != bytes[2] {
            return Err(format!("the CRC of its {name} is wrong"));
        }
    }
    Ok(())
}

fn calculate(blocks: &[Vec<u8>], _: &Settings) -> Result<Values, String> {
    let measurement = &blocks[0];
    let raw = |at: usize| u16::from_be_bytes([measurement[at], measurement[at + 1]]);
    let mark = |raw: u16| {
        let end = [0, u16::MAX].contains(&raw);
        end.then_some(Mark::Saturated("the sensor can be broken or wet"))
    };
    let part = |raw: u16| f64::from(raw) / 65535.0;
    let (temperature, humidity) = (raw(0), raw(3));
    Ok(Values {
        quantities: vec![
            Quantity {
                name: "Temperature",
                unit: "°C",
                reading: Reading::Number(175.0 * part(temperature) - 45.0),
                range: (-40.0, 125.0),
                decimals: 2,
                mark: mark(temperature),
                source: "bytes 0-1, CRC 2",
            },
            Quantity {
                name: "Humidity",
                unit: "%RH",
                reading: Reading::Number(100.0 * part(humidity)),
                range: (0.0, 100.0),
                decimals: 2,
                mark: mark(humidity),
                source: "bytes 3-4, CRC 5",
            },
        ],
        notices: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(temperature: u16, humidity: u16) -> Vec<u8> {
        let [t, h] = [temperature, humidity].map(u16::to_be_bytes);
        vec![t[0], t[1], crc(&t), h[0], h[1], crc(&h)]
    }

    fn values(bytes: Vec<u8>) -> Result<Values, String> {
        SHT31.values(&[bytes], &SHT31.settings(&[]).expect("none"))
    }

    #[test]
    fn the_crc_of_the_datasheet_is_the_same() {
        assert_eq!(crc(&[0xbe, 0xef]), 0x92);
    }

    #[test]
    fn both_ends_of_the_formulas() {
        for (raw, temperature, humidity, marked) in [
            (0, -45.0, 0.0, true),
            (0xffff, 130.0, 100.0, true),
            // A third of the scale.
            (0x5555, 175.0 / 3.0 - 45.0, 100.0 / 3.0, false),
        ] {
            let values = values(read(raw, raw)).expect("it is valid");
            for (own, expected) in values.quantities.iter().zip([temperature, humidity]) {
                let number = own.reading.number().expect("a number");
                assert!((number - expected).abs() < 1e-9, "{number} {expected}");
                assert_eq!(own.mark.is_some(), marked);
            }
        }
    }

    #[test]
    fn any_altered_byte_is_found() {
        for at in 0..6 {
            for bit in 0..8 {
                let mut bytes = read(0x6543, 0x8765);
                bytes[at] ^= 1 << bit;
                let error = values(bytes).expect_err("it is altered");
                let name = if at < 3 { "temperature" } else { "humidity" };
                assert!(error.contains(&format!("CRC of its {name}")), "{error}");
            }
        }
        // Nobody drives the line.
        assert!(values(vec![0xff; 6]).is_err() && values(vec![0; 6]).is_err());
    }
}
