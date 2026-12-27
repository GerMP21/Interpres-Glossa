// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! TI INA219: the voltage of a shunt resistor and of a supply, and the current that
//! they mean. It measures by itself, so nothing is written.

use alloc::{string::String, vec, vec::Vec};

use super::{
    Block, Mark, Profile, Quantity, Reading, Recognition, Setting, SettingKind, Settings, Step,
    Values,
};

/// TI INA219: current and voltage.
pub static INA219: Profile = Profile {
    name: "ina219",
    title: "INA219",
    recognition: Recognition::Content {
        reason: "Every address of an INA219, from 0x40 to 0x4f, is also used by other chips",
        check,
    },
    settings: &[Setting {
        name: "shunt",
        title: "Shunt resistor",
        explanation: "The one that the current goes through. Many modules have 0.1 Ω, marked \
                      R100. Measure it or read it: it is not assumed.",
        kind: SettingKind::Number {
            unit: "Ω",
            lowest: 0.0001,
            highest: 1000.0,
        },
        usual: None,
    }],
    steps,
    warning: None,
    calculate,
};

/// The configuration that it has when it is powered.
const USUAL: u16 = 0x399f;
/// 32 V, which is the widest scale.
const MOST_BUS: u16 = 8000;

fn steps(_: &Settings) -> Vec<Step> {
    let block = |name, register| {
        Step::Read(Block {
            name,
            register,
            length: 2,
        })
    };
    vec![
        block("configuration", 0),
        block("shunt voltage", 1),
        block("supply voltage", 2),
    ]
}

struct Registers {
    configuration: u16,
    /// Units of 10 µV.
    shunt: i16,
    bus: u16,
}

impl Registers {
    fn new(blocks: &[Vec<u8>]) -> Self {
        let word = |index: usize| u16::from_be_bytes([blocks[index][0], blocks[index][1]]);
        Self {
            configuration: word(0),
            shunt: word(1).cast_signed(),
            bus: word(2),
        }
    }

    /// The end of the scale of the shunt: from 40 to 320 mV.
    fn most_shunt(&self) -> u16 {
        4000 << (self.configuration >> 11 & 0b11)
    }

    /// Units of 4 mV.
    fn supply(&self) -> u16 {
        self.bus >> 3
    }

    fn most_supply(&self) -> u16 {
        if self.configuration & 1 << 13 == 0 {
            4000
        } else {
            MOST_BUS
        }
    }
}

fn check(blocks: &[Vec<u8>], _: &Settings) -> Result<(), String> {
    let registers = Registers::new(blocks);
    if registers.configuration & 0x8000 != 0 {
        return Err("its reset bit is 1, and it always returns to 0".into());
    }
    if registers.shunt.unsigned_abs() > registers.most_shunt() {
        return Err("its shunt voltage is over its scale".into());
    }
    if registers.supply() > MOST_BUS {
        return Err("its supply voltage is over 32 V".into());
    }
    Ok(())
}

fn calculate(blocks: &[Vec<u8>], settings: &Settings) -> Result<Values, String> {
    let registers = Registers::new(blocks);
    let mode = registers.configuration & 0b111;
    let mut notices = Vec::new();
    if registers.configuration != USUAL {
        notices.push("Its configuration is not the one that it has when it is powered");
    }
    if mode & 0b11 == 0 {
        notices.push("It is off or its converter is off, so it does not measure");
    }
    if registers.bus & 0b10 == 0 {
        notices.push("It does not say that a measurement ended, so these can be old");
    }
    if registers.bus & 1 != 0 {
        notices.push("Its own calculation overflowed. These values do not use it");
    }
    let measures = |bit: u16| mode & 0b11 != 0 && mode & bit != 0;
    let shunt = measures(0b01).then(|| f64::from(registers.shunt) / 100.0);
    let end = f64::from(registers.most_shunt()) / 100.0;
    let shunt_mark = (registers.shunt.unsigned_abs() >= registers.most_shunt()).then_some(
        Mark::Saturated("the current is higher than this chip can measure"),
    );
    let number = |value: Option<f64>| value.map_or(Reading::Missing, Reading::Number);
    let resistor = settings.number("shunt");
    // Its voltage is in millivolts, so this is in milliamperes.
    let current = resistor.and_then(|ohms| Some(shunt? / ohms));
    let supply = measures(0b10).then(|| f64::from(registers.supply()) * 0.004);
    let supply_mark = (registers.supply() >= registers.most_supply()).then_some(Mark::Saturated(
        "the voltage is over the scale that somebody chose",
    ));
    Ok(Values {
        quantities: vec![
            Quantity {
                name: "Shunt voltage",
                unit: "mV",
                reading: number(shunt),
                range: (-end, end),
                decimals: 2,
                mark: shunt_mark,
                source: "0x01, scale 0x00",
            },
            Quantity {
                name: "Supply voltage",
                unit: "V",
                reading: number(supply),
                range: (0.0, 26.0),
                decimals: 3,
                mark: supply_mark,
                source: "0x02",
            },
            Quantity {
                name: "Current",
                unit: "mA",
                reading: number(current),
                range: resistor.map_or((-end, end), |ohms| (-end / ohms, end / ohms)),
                decimals: 2,
                mark: match resistor {
                    None => Some(Mark::Needs("shunt")),
                    Some(_) => shunt_mark,
                },
                source: "0x01, shunt resistor",
            },
        ],
        notices,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values(words: [u16; 3], shunt: Option<&str>) -> Result<Values, String> {
        let shunt: Vec<_> = shunt.map(|ohms| ("shunt", ohms)).into_iter().collect();
        let settings = INA219.settings(&shunt).expect("it is valid");
        INA219.values(&words.map(|word| word.to_be_bytes().to_vec()), &settings)
    }

    fn numbers(values: &Values) -> Vec<Option<f64>> {
        let numbers = values.quantities.iter().map(|own| own.reading.number());
        numbers.collect()
    }

    fn near(number: Option<f64>, expected: f64) {
        let number = number.expect("it has a value");
        assert!((number - expected).abs() < 1e-9, "{number} {expected}");
    }

    /// The registers of the datasheet: 12 V, 20 mV and 2 mΩ are 10 A.
    #[test]
    fn the_example_of_the_datasheet_is_the_same() {
        let values = values([0x019f, 0x07d0, 0x5d98 | 0b10], Some("0.002")).expect("valid");
        let numbers = numbers(&values);
        near(numbers[0], 20.0);
        near(numbers[1], 11.98);
        near(numbers[2], 10_000.0);
        // It is not the usual configuration, and it is said.
        assert_eq!(values.notices.len(), 1);
    }

    #[test]
    fn a_current_needs_its_resistor() {
        // 10 mV through 0.1 Ω.
        let words = [USUAL, 1000, 825 << 3 | 0b10];
        let with = values(words, Some("0.1")).expect("valid");
        near(numbers(&with)[2], 100.0);
        assert!(with.notices.is_empty(), "{:?}", with.notices);
        let without = values(words, None).expect("valid");
        near(numbers(&without)[0], 10.0);
        near(numbers(&without)[1], 3.3);
        assert_eq!(without.quantities[2].reading, Reading::Missing);
        assert_eq!(without.quantities[2].mark, Some(Mark::Needs("shunt")));
        for wrong in ["0", "-1", "a", "", "NaN", "inf"] {
            assert!(INA219.settings(&[("shunt", wrong)]).is_err(), "{wrong}");
        }
    }

    #[test]
    fn the_sign_and_the_ends_of_the_scale() {
        // −320 mV, which the datasheet writes as 0x8300.
        let end = values([USUAL, 0x8300, 0b10], Some("0.1")).expect("valid");
        near(numbers(&end)[0], -320.0);
        near(numbers(&end)[2], -3200.0);
        assert!(matches!(end.quantities[0].mark, Some(Mark::Saturated(_))));
        assert!(matches!(end.quantities[2].mark, Some(Mark::Saturated(_))));
        // The same number is the end with one scale and not with another.
        let narrow = values([0x219f, 4000, 0b10], None).expect("valid");
        assert!(matches!(
            narrow.quantities[0].mark,
            Some(Mark::Saturated(_))
        ));
        let wide = values([USUAL, 4000, 0b10], None).expect("valid");
        assert_eq!(wide.quantities[0].mark, None);
        let supply = values([0x199f, 0, 4000 << 3 | 0b10], None).expect("valid");
        assert!(matches!(
            supply.quantities[1].mark,
            Some(Mark::Saturated(_))
        ));
    }

    #[test]
    fn what_the_chip_says_about_itself_is_said() {
        let overflow = values([USUAL, 0, 0b11], None).expect("valid");
        assert!(overflow.notices[0].contains("overflowed"));
        let old = values([USUAL, 0, 0], None).expect("valid");
        assert!(old.notices[0].contains("can be old"));
        let off = values([0x3998, 0, 0b10], Some("0.1")).expect("valid");
        assert_eq!(numbers(&off), [None; 3]);
        // Only the supply.
        let half = values([0x399e, 0, 0b10], None).expect("valid");
        assert_eq!(numbers(&half)[0], None);
        assert!(numbers(&half)[1].is_some());
    }

    #[test]
    fn another_chip_gives_no_values() {
        for words in [[0xffff; 3], [USUAL, 32001, 0], [USUAL, 0, 8001 << 3]] {
            let error = values(words, None).expect_err("it is another one");
            assert!(error.contains("does not look like an INA219"), "{error}");
        }
    }
}
