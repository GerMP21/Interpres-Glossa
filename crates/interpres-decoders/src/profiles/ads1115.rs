// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! TI ADS1115: four analog inputs. It sleeps until it is told to measure one, so each
//! measurement writes its configuration.

use alloc::{string::String, vec, vec::Vec};

use super::{
    Block, Mark, Profile, Quantity, Reading, Ready, Recognition, Setting, SettingKind, Settings,
    Step, Values, Write,
};

/// TI ADS1115: analog inputs.
pub static ADS1115: Profile = Profile {
    name: "ads1115",
    title: "ADS1115",
    recognition: Recognition::Content {
        reason: "Nothing in the registers of an ADS1115 is fixed, and other chips use its \
                 addresses, from 0x48 to 0x4b",
        check,
    },
    settings: &[
        Setting {
            name: "input",
            title: "Input",
            explanation: "One input against GND, or the difference between two",
            kind: SettingKind::Choice {
                unit: "",
                options: &["0", "1", "2", "3", "0-1", "0-3", "1-3", "2-3"],
            },
            usual: Some("0"),
        },
        Setting {
            name: "range",
            title: "Range",
            explanation: "The highest voltage of the scale, to both sides of 0. A smaller one \
                          sees smaller changes. It does not protect the input.",
            kind: SettingKind::Choice {
                unit: "V",
                options: &["6.144", "4.096", "2.048", "1.024", "0.512", "0.256"],
            },
            usual: Some("4.096"),
        },
    ],
    steps,
    warning: Some(
        "No input can be over the supply of the chip plus 0.3 V, nor under -0.3 V, whatever the \
         range is",
    ),
    calculate,
};

const CONFIGURATION: u8 = 1;
/// The bit that starts a measurement, and says that it ended.
const START: u16 = 1 << 15;

/// One measurement at 128 per second, with the comparator off. Then it sleeps again.
fn configuration(settings: &Settings) -> u16 {
    let input: u16 = match settings.choice("input") {
        "0-1" => 0b000,
        "0-3" => 0b001,
        "1-3" => 0b010,
        "2-3" => 0b011,
        "1" => 0b101,
        "2" => 0b110,
        "3" => 0b111,
        _ => 0b100,
    };
    let range: u16 = match settings.choice("range") {
        "6.144" => 0b000,
        "2.048" => 0b010,
        "1.024" => 0b011,
        "0.512" => 0b100,
        "0.256" => 0b101,
        _ => 0b001,
    };
    START | input << 12 | range << 9 | 1 << 8 | 0b100 << 5 | 0b11
}

fn steps(settings: &Settings) -> Vec<Step> {
    let [high, low] = configuration(settings).to_be_bytes();
    vec![
        Step::Write(Write {
            only_if: None,
            bytes: vec![CONFIGURATION, high, low],
            explanation: "measures one input once, after which the chip sleeps again. On \
                          another chip it would change something else",
        }),
        Step::Wait(Ready {
            // 1/128 s, and the oscillator can be 10 % slower.
            wait_ms: 10,
            register: CONFIGURATION,
            length: 2,
            mask: 0x80,
            value: 0x80,
        }),
        Step::Read(Block {
            name: "configuration",
            register: CONFIGURATION,
            length: 2,
        }),
        Step::Read(Block {
            name: "measurement",
            register: 0,
            length: 2,
        }),
    ]
}

fn check(blocks: &[Vec<u8>], settings: &Settings) -> Result<(), String> {
    if blocks[0] == configuration(settings).to_be_bytes() {
        return Ok(());
    }
    Err("its configuration is not the one that was written. Another program can use it too".into())
}

fn calculate(blocks: &[Vec<u8>], settings: &Settings) -> Result<Values, String> {
    let raw = i16::from_be_bytes([blocks[1][0], blocks[1][1]]);
    let end: f64 = settings.choice("range").parse().unwrap_or(4.096);
    // Enough for the smallest step of the range.
    let decimals = if end > 4.0 {
        4
    } else if end > 0.3 {
        5
    } else {
        6
    };
    let saturated = [i16::MIN, i16::MAX].contains(&raw);
    Ok(Values {
        quantities: vec![Quantity {
            name: "Voltage",
            unit: "V",
            reading: Reading::Number(f64::from(raw) * end / 32768.0),
            range: (-end, end),
            decimals,
            mark: saturated.then_some(Mark::Saturated(
                "use a wider range, if the input is not over the supply of the chip",
            )),
            source: "0x00, scale 0x01",
        }],
        notices: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(input: &str, range: &str) -> Settings {
        let given = [("input", input), ("range", range)];
        ADS1115.settings(&given).expect("it is valid")
    }

    /// The bytes that start a measurement.
    fn written(settings: &Settings) -> Vec<u8> {
        let steps = (ADS1115.steps)(settings);
        let Some(Step::Write(write)) = steps.first() else {
            panic!("it starts with a write");
        };
        write.bytes.clone()
    }

    #[test]
    fn every_input_and_range_has_the_bits_of_the_datasheet() {
        // Table 8 of the datasheet: bits 14 to 12.
        let inputs = ["0-1", "0-3", "1-3", "2-3", "0", "1", "2", "3"];
        // Bits 11 to 9.
        let ranges = ["6.144", "4.096", "2.048", "1.024", "0.512", "0.256"];
        for (input_bits, input) in (0..).zip(inputs) {
            for (range_bits, range) in (0..).zip(ranges) {
                let bytes = written(&settings(input, range));
                let first = 0b1000_0001 | input_bits << 4 | range_bits << 1;
                assert_eq!(bytes, [1, first, 0x83], "{input} {range}");
            }
        }
        assert_eq!(
            written(&ADS1115.settings(&[]).expect("usual")),
            [1, 0xc3, 0x83]
        );
        for wrong in [("input", "4"), ("range", "5"), ("gain", "1")] {
            assert!(ADS1115.settings(&[wrong]).is_err(), "{wrong:?}");
        }
    }

    #[test]
    fn the_ends_of_the_scale_are_marked() {
        let usual = settings("0", "4.096");
        let read = |raw: i16| {
            let blocks = [vec![0xc3, 0x83], raw.to_be_bytes().to_vec()];
            let values = ADS1115.values(&blocks, &usual).expect("it is valid");
            let own = &values.quantities[0];
            (own.reading.number().expect("a number"), own.mark.is_some())
        };
        // 0x4000 is half of the scale.
        assert_eq!(read(0x4000), (2.048, false));
        assert_eq!(read(-0x4000), (-2.048, false));
        assert_eq!(read(1), (0.000_125, false));
        assert_eq!(read(i16::MIN), (-4.096, true));
        let (highest, marked) = read(i16::MAX);
        assert!(marked && (highest - 4.095_875).abs() < 1e-9);
    }

    #[test]
    fn what_does_not_keep_the_configuration_is_another_chip() {
        let usual = settings("0", "4.096");
        for configuration in [[0, 0], [0xff, 0xff], [0x85, 0x83], [0x43, 0x83]] {
            let blocks = [configuration.to_vec(), vec![0, 0]];
            let error = ADS1115.values(&blocks, &usual).expect_err("another one");
            assert!(error.contains("does not look like"), "{error}");
        }
    }
}
