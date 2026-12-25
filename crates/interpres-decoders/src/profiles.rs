// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Known I2C chips: which registers to read and what they mean.
//!
//! A profile describes the reads and calculates values. It performs no I/O.
//!
//! ```
//! use interpres_decoders::profiles;
//!
//! let chip = profiles::find("bme280").expect("it is known");
//! assert_eq!(chip.check_identity(0x60), Ok(()));
//! // The read of each block is done by whoever has the bus.
//! let bytes: usize = chip.blocks.iter().map(|block| usize::from(block.length)).sum();
//! assert!(bytes > 0);
//! ```

use alloc::{format, string::String, vec::Vec};

mod bme280;

pub use bme280::BME280;

/// Every known chip.
pub const PROFILES: [&Profile; 1] = [&BME280];

/// Finds a chip by its name.
#[must_use]
pub fn find(name: &str) -> Option<&'static Profile> {
    PROFILES.into_iter().find(|profile| profile.name == name)
}

/// Turns the bytes of each block into values.
pub type Calculate = fn(&[Vec<u8>]) -> Result<Vec<Quantity>, String>;

/// What must be known to read a chip with 8-bit registers.
#[derive(Debug)]
pub struct Profile {
    /// Name for commands, in lower case.
    pub name: &'static str,
    /// Name for people.
    pub title: &'static str,
    /// How to know that it is this one.
    pub identity: Identity,
    /// How to wake it up, if it can be asleep.
    pub start: Option<Start>,
    /// Everything `calculate` needs, read in this order.
    pub blocks: &'static [Block],
    /// Receives the bytes of each block, complete and in the same order. It fails
    /// if they cannot belong to a working chip.
    pub calculate: Calculate,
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

/// How to measure when the chip is asleep. It needs a write.
#[derive(Debug)]
pub struct Start {
    /// Where the mode is.
    pub mode_register: u8,
    /// Bits of the mode. The chip is asleep if all of them are 0.
    pub mode_mask: u8,
    /// Bytes of the only write.
    pub write: &'static [u8],
    /// What the write does, for the user who has to allow it.
    pub explanation: &'static str,
    /// Where the chip says that it is measuring.
    pub busy_register: u8,
    /// Bits that are not 0 while it does.
    pub busy_mask: u8,
    /// Longest measurement.
    pub wait_ms: u64,
}

/// Consecutive registers that are read together.
#[derive(Debug)]
pub struct Block {
    /// What it has.
    pub name: &'static str,
    /// The first one.
    pub register: u8,
    /// How many.
    pub length: u8,
}

/// A value with its unit and where it comes from.
#[derive(Clone, Debug, PartialEq)]
pub struct Quantity {
    /// What was measured.
    pub name: &'static str,
    /// Its unit.
    pub unit: &'static str,
    /// Nothing if the chip did not measure it.
    pub value: Option<f64>,
    /// Range where the chip works.
    pub range: (f64, f64),
    /// Registers that give the measurement and its calibration.
    pub source: &'static str,
}

impl Quantity {
    /// Whether the value is outside what the chip can measure.
    #[must_use]
    pub fn out_of_range(&self) -> bool {
        self.value
            .is_some_and(|value| !(self.range.0..=self.range.1).contains(&value))
    }
}

impl Profile {
    /// Checks the identifier that the chip returned.
    ///
    /// # Errors
    ///
    /// Says which chip it is instead, if it is known.
    pub fn check_identity(&self, value: u8) -> Result<(), String> {
        if value == self.identity.value {
            return Ok(());
        }
        let others = self.identity.others.iter();
        let other = others.copied().find(|(other, _)| *other == value);
        Err(match other {
            Some((_, name)) => format!(
                "This is not a {}: its identifier 0x{value:02x} is that of a {name}",
                self.title
            ),
            None => format!(
                "This is not a {}: its identifier is 0x{value:02x} and not 0x{:02x}",
                self.title, self.identity.value
            ),
        })
    }

    /// Calculates the values, once every byte is there.
    ///
    /// # Errors
    ///
    /// Says which registers are missing, or why the bytes are not valid.
    pub fn values(&self, blocks: &[Vec<u8>]) -> Result<Vec<Quantity>, String> {
        for (index, block) in self.blocks.iter().enumerate() {
            let received = blocks.get(index).map_or(0, Vec::len);
            if received != usize::from(block.length) {
                return Err(format!(
                    "The {} at 0x{:02x} is incomplete: {received} of {} bytes",
                    block.name, block.register, block.length
                ));
            }
        }
        (self.calculate)(blocks)
    }
}

/// Runs the example of the guide.
#[cfg(doctest)]
#[doc = include_str!("../../../docs/chip-profiles.md")]
struct Guide;
