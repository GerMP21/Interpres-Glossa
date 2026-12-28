// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Protocol decoders, written only from the documents that `SOURCES.md` names.
//! This crate performs no I/O.

#![cfg_attr(not(any(test, feature = "tables")), no_std)]
#![warn(missing_docs)]

extern crate alloc;

/// Its examples are tests too.
#[cfg(all(doctest, feature = "tables"))]
#[doc = include_str!("../README.md")]
struct Readme;

pub mod ble;
pub mod can;
pub mod current_loop;
pub mod flash;
pub mod isobus;
pub mod j1939;
pub mod logic;
pub mod modbus;
pub mod onewire;
pub mod profiles;
pub mod speed;

#[cfg(test)]
mod tests {
    #[test]
    fn every_decoder_names_its_source() {
        let sources = include_str!("../SOURCES.md");
        let modules = include_str!("lib.rs")
            .lines()
            .filter_map(|line| line.strip_prefix("pub mod ")?.strip_suffix(';'));
        for module in modules {
            assert!(sources.contains(&format!("\n| `{module}` | ")), "{module}");
        }
    }
}
