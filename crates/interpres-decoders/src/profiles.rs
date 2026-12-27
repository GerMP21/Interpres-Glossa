// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Known I2C chips: which registers to read and what they mean.
//!
//! A profile describes the steps and calculates values. It performs no I/O.
//!
//! ```
//! use interpres_decoders::profiles::{self, Step};
//!
//! let chip = profiles::find("ina219").expect("it is known");
//! let settings = chip.settings(&[("shunt", "0.1")]).expect("it is valid");
//! // The steps are done by whoever has the bus. This one is only read.
//! let steps = (chip.steps)(&settings);
//! assert!(steps.iter().all(|step| matches!(step, Step::Read(_))));
//! let blocks = [vec![0x39, 0x9f], vec![0x03, 0xe8], vec![0x19, 0xca]];
//! let values = chip.values(&blocks, &settings).expect("they are possible");
//! assert_eq!(values.quantities[2].name, "Current");
//! assert_eq!(values.quantities[2].reading.number(), Some(100.0));
//! ```

use alloc::{
    format,
    string::{String, ToString},
    vec::Vec,
};

mod ads1115;
mod bme280;
mod ds3231;
mod ina219;
mod sht31;

pub use ads1115::ADS1115;
pub use bme280::BME280;
pub use ds3231::{DATE, DS3231};
pub use ina219::INA219;
pub use sht31::SHT31;

/// Every known chip.
pub const PROFILES: [&Profile; 5] = [&BME280, &INA219, &ADS1115, &SHT31, &DS3231];

/// Finds a chip by its name.
#[must_use]
pub fn find(name: &str) -> Option<&'static Profile> {
    PROFILES.into_iter().find(|profile| profile.name == name)
}

/// What must be known to read a chip.
#[derive(Debug)]
pub struct Profile {
    /// Name for commands, in lower case.
    pub name: &'static str,
    /// Name for people.
    pub title: &'static str,
    /// How to know that it is this one.
    pub recognition: Recognition,
    /// What the chip cannot say.
    pub settings: &'static [Setting],
    /// Everything to do, in order.
    pub steps: fn(&Settings) -> Vec<Step>,
    /// What to know before connecting something to it.
    pub warning: Option<&'static str>,
    /// Receives the bytes of each step that reads, complete and in the same order.
    /// It fails if they cannot belong to a working chip.
    pub calculate: fn(&[Vec<u8>], &Settings) -> Result<Values, String>,
}

/// How a chip is told apart from the others.
#[derive(Debug)]
pub enum Recognition {
    /// It has a register that says what it is, which is read before anything else.
    Identifier(Identity),
    /// It has no identifier, so it can never be confirmed.
    Content {
        /// Why not, for the user.
        reason: &'static str,
        /// Says what this chip cannot have.
        check: fn(&[Vec<u8>], &Settings) -> Result<(), String>,
    },
}

/// The register that tells chips apart.
#[derive(Debug)]
pub struct Identity {
    /// Where it is.
    pub register: u8,
    /// What this chip has there.
    pub value: u8,
    /// Similar chips, with what to say about them.
    pub others: &'static [(u8, &'static str)],
}

/// Something that the user has to say, because the chip cannot.
#[derive(Debug)]
pub struct Setting {
    /// Name for commands, in lower case.
    pub name: &'static str,
    /// Name for people.
    pub title: &'static str,
    /// What it is.
    pub explanation: &'static str,
    /// What it accepts.
    pub kind: SettingKind,
    /// What is used without it. If there is nothing, some value will be missing.
    pub usual: Option<&'static str>,
}

/// What a setting accepts.
#[derive(Clone, Copy, Debug)]
pub enum SettingKind {
    /// A number between both ends, which are included.
    Number {
        /// Its unit.
        unit: &'static str,
        /// The lowest one.
        lowest: f64,
        /// The highest one.
        highest: f64,
    },
    /// One of these.
    Choice {
        /// Its unit, or nothing.
        unit: &'static str,
        /// All of them.
        options: &'static [&'static str],
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Chosen {
    Number(f64),
    Choice(&'static str),
}

/// The settings of one reading, already checked.
#[derive(Clone, Debug, Default)]
pub struct Settings(Vec<(&'static Setting, Chosen)>);

impl Settings {
    fn get(&self, name: &str) -> Option<Chosen> {
        let mut all = self.0.iter();
        all.find_map(|(setting, chosen)| (setting.name == name).then_some(*chosen))
    }

    /// A number, if it was given.
    #[must_use]
    pub fn number(&self, name: &str) -> Option<f64> {
        match self.get(name)? {
            Chosen::Number(number) => Some(number),
            Chosen::Choice(_) => None,
        }
    }

    /// One of the options, or an empty text if there is no such setting.
    #[must_use]
    pub fn choice(&self, name: &str) -> &'static str {
        match self.get(name) {
            Some(Chosen::Choice(choice)) => choice,
            _ => "",
        }
    }

    /// Each setting with its value, without the unit.
    pub fn iter(&self) -> impl Iterator<Item = (&'static Setting, String)> {
        self.0.iter().map(|(setting, chosen)| {
            let text = match chosen {
                Chosen::Number(number) => number.to_string(),
                Chosen::Choice(choice) => (*choice).into(),
            };
            (*setting, text)
        })
    }
}

impl Setting {
    /// Its unit, or nothing.
    #[must_use]
    pub fn unit(&self) -> &'static str {
        match self.kind {
            SettingKind::Number { unit, .. } | SettingKind::Choice { unit, .. } => unit,
        }
    }

    fn check(&self, text: &str) -> Result<Chosen, String> {
        match self.kind {
            SettingKind::Number {
                unit,
                lowest,
                highest,
            } => {
                let number: Option<f64> = text.trim().parse().ok();
                let valid = number.filter(|number| (lowest..=highest).contains(number));
                valid.map(Chosen::Number).ok_or_else(|| {
                    let name = self.name;
                    format!("{name} is a number from {lowest} to {highest} {unit}")
                })
            }
            SettingKind::Choice { options, .. } => {
                let option = options.iter().find(|option| **option == text);
                option
                    .map(|option| Chosen::Choice(option))
                    .ok_or_else(|| format!("{} is one of: {}", self.name, options.join(", ")))
            }
        }
    }
}

/// One thing to do on the bus.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// Read consecutive registers, together.
    Read(Block),
    /// Send bytes, which the user has to allow.
    Write(Write),
    /// Wait until the chip says that it finished.
    Wait(Ready),
    /// Wait a fixed time and read without a register.
    Receive(Receive),
}

/// Consecutive registers that are read together.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    /// What it has.
    pub name: &'static str,
    /// The first one.
    pub register: u8,
    /// How many bytes.
    pub length: u8,
}

/// Bytes that are sent once, and never repeated.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Write {
    /// Only if the chip is asleep: the register of its mode, and the bits that are 0
    /// when it is.
    pub only_if: Option<(u8, u8)>,
    /// What is sent.
    pub bytes: Vec<u8>,
    /// What it does, for the user who has to allow it.
    pub explanation: &'static str,
}

/// How a chip says that it finished.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ready {
    /// Time before each question.
    pub wait_ms: u64,
    /// Where it says it. Only the first byte counts.
    pub register: u8,
    /// Bytes of the register.
    pub length: u8,
    /// The bits that say it.
    pub mask: u8,
    /// What they are when it finished.
    pub value: u8,
}

/// An answer that has no register.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Receive {
    /// What it has.
    pub name: &'static str,
    /// Time before it.
    pub wait_ms: u64,
    /// How many bytes.
    pub length: u8,
}

impl Step {
    /// What a step that reads gives: its name, its register, if it has one, and its
    /// length.
    #[must_use]
    pub fn block(&self) -> Option<(&'static str, Option<u8>, u8)> {
        match self {
            Self::Read(block) => Some((block.name, Some(block.register), block.length)),
            Self::Receive(receive) => Some((receive.name, None, receive.length)),
            Self::Write(_) | Self::Wait(_) => None,
        }
    }
}

/// Everything that a chip said.
#[derive(Clone, Debug, PartialEq)]
pub struct Values {
    /// What it measured.
    pub quantities: Vec<Quantity>,
    /// What to know about all of them.
    pub notices: Vec<&'static str>,
}

/// A value with its unit and where it comes from.
#[derive(Clone, Debug, PartialEq)]
pub struct Quantity {
    /// What was measured.
    pub name: &'static str,
    /// Its unit.
    pub unit: &'static str,
    /// What the chip gave.
    pub reading: Reading,
    /// Range where the chip works. It means nothing for a text.
    pub range: (f64, f64),
    /// How many decimals mean something. The rest would only look accurate.
    pub decimals: usize,
    /// Why it has to be read with care.
    pub mark: Option<Mark>,
    /// Where the measurement and its calibration come from.
    pub source: &'static str,
}

/// The value of a quantity.
#[derive(Clone, Debug, PartialEq)]
pub enum Reading {
    /// In the unit of the quantity.
    Number(f64),
    /// Something that is not a number, such as a date.
    Text(String),
    /// The chip did not measure it, or a setting is missing.
    Missing,
}

/// Why a value has to be read with care.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    /// It is at the end of the scale, so the real one can be further. With what it can
    /// mean.
    Saturated(&'static str),
    /// The chip itself says that it is wrong. With the reason.
    Unreliable(&'static str),
    /// It cannot be calculated without this setting.
    Needs(&'static str),
}

impl Reading {
    /// The number, if it is one.
    #[must_use]
    pub fn number(&self) -> Option<f64> {
        match self {
            Self::Number(number) => Some(*number),
            Self::Text(_) | Self::Missing => None,
        }
    }
}

impl Quantity {
    /// The value without its unit, or nothing if there is none.
    #[must_use]
    pub fn value(&self) -> Option<String> {
        match &self.reading {
            Reading::Number(number) => Some(format!("{number:.*}", self.decimals)),
            Reading::Text(text) => Some(text.clone()),
            Reading::Missing => None,
        }
    }

    /// Whether the value is outside what the chip can measure.
    #[must_use]
    pub fn out_of_range(&self) -> bool {
        let number = self.reading.number();
        number.is_some_and(|value| !(self.range.0..=self.range.1).contains(&value))
    }
}

impl Profile {
    /// Its name with the article: "a BME280".
    fn with_article(&self) -> String {
        // The letters whose name starts with a vowel.
        let vowel = self.title.starts_with(|c| "AEFHILMNORSX".contains(c));
        format!("{} {}", if vowel { "an" } else { "a" }, self.title)
    }

    /// Why the chip cannot be confirmed, if it has no identifier.
    #[must_use]
    pub fn unconfirmed(&self) -> Option<&'static str> {
        match self.recognition {
            Recognition::Identifier(_) => None,
            Recognition::Content { reason, .. } => Some(reason),
        }
    }

    /// Checks the settings of the user, by name, and completes the others.
    ///
    /// # Errors
    ///
    /// Says which one does not exist, is repeated or is not valid.
    pub fn settings(&self, given: &[(&str, &str)]) -> Result<Settings, String> {
        let known = |name| self.settings.iter().any(|setting| setting.name == name);
        if let Some((name, _)) = given.iter().find(|(name, _)| !known(*name)) {
            let names: Vec<_> = self.settings.iter().map(|own| own.name).collect();
            let names = if names.is_empty() {
                "none".into()
            } else {
                names.join(", ")
            };
            return Err(format!(
                "{} has no setting {name}. It has: {names}",
                self.title
            ));
        }
        let mut chosen = Vec::new();
        for setting in self.settings {
            let mut own = given.iter().filter(|(name, _)| *name == setting.name);
            let text = own.next().map(|(_, text)| *text);
            if own.next().is_some() {
                return Err(format!("{} is given twice", setting.name));
            }
            if let Some(text) = text.or(setting.usual) {
                chosen.push((setting, setting.check(text)?));
            }
        }
        Ok(Settings(chosen))
    }

    /// Checks the identifier that the chip returned. One without an identifier has
    /// nothing to check here.
    ///
    /// # Errors
    ///
    /// Says which chip it is instead, if it is known.
    pub fn check_identity(&self, value: u8) -> Result<(), String> {
        let Recognition::Identifier(identity) = &self.recognition else {
            return Ok(());
        };
        if value == identity.value {
            return Ok(());
        }
        let mut others = identity.others.iter();
        let this = self.with_article();
        Err(match others.find(|(other, _)| *other == value) {
            Some((_, name)) => {
                format!("This is not {this}: its identifier 0x{value:02x} is that of a {name}")
            }
            None => format!(
                "This is not {this}: its identifier is 0x{value:02x} and not 0x{:02x}",
                identity.value
            ),
        })
    }

    /// Calculates the values, once every byte is there.
    ///
    /// # Errors
    ///
    /// Says which bytes are missing, or why they are not valid or of this chip.
    pub fn values(&self, blocks: &[Vec<u8>], settings: &Settings) -> Result<Values, String> {
        let steps = (self.steps)(settings);
        for (index, (name, register, length)) in steps.iter().filter_map(Step::block).enumerate() {
            let received = blocks.get(index).map_or(0, Vec::len);
            if received != usize::from(length) {
                let place = register.map_or(String::new(), |at| format!(" at 0x{at:02x}"));
                return Err(format!(
                    "The {name}{place} is incomplete: {received} of {length} bytes"
                ));
            }
        }
        if let Recognition::Content { check, .. } = self.recognition {
            check(blocks, settings).map_err(|why| {
                let this = self.with_article();
                format!("This does not look like {this}: {why}")
            })?;
        }
        (self.calculate)(blocks, settings)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_chip_can_be_read_with_its_usual_settings() {
        for profile in PROFILES {
            assert_eq!(find(profile.name).map(|own| own.title), Some(profile.title));
            assert_eq!(profile.name, profile.title.to_lowercase());
            let settings = profile.settings(&[]).expect("the usual ones are valid");
            let steps = (profile.steps)(&settings);
            assert!(steps.iter().any(|step| step.block().is_some()));
            // Nothing can come from nothing.
            assert!(profile.values(&[], &settings).is_err());
            for (setting, text) in settings.iter() {
                let again = profile.settings(&[(setting.name, &text)]);
                assert!(again.is_ok(), "{} {}", profile.name, setting.name);
            }
            let unknown = profile.settings(&[("nothing", "1")]);
            assert!(unknown.unwrap_err().contains("no setting nothing"));
        }
        let twice = INA219.settings(&[("shunt", "1"), ("shunt", "2")]);
        assert!(twice.unwrap_err().contains("twice"));
    }

    #[test]
    fn only_two_chips_are_told_to_measure() {
        let writes = |profile: &&Profile| {
            let steps = (profile.steps)(&profile.settings(&[]).expect("valid"));
            steps
                .iter()
                .any(|step| matches!(step, Step::Write(own) if own.only_if.is_none()))
        };
        let names: Vec<_> = PROFILES
            .iter()
            .filter(|own| writes(own))
            .map(|own| own.name)
            .collect();
        assert_eq!(names, ["ads1115", "sht31"]);
    }
}

/// Runs the example of the guide.
#[cfg(doctest)]
#[doc = include_str!("../../../docs/chip-profiles.md")]
struct Guide;
