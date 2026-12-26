// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What the Interpres programs share and does not belong in a library for others:
//! the short syntax, scripts, session files, packages and reports.

pub mod btsnoop;
pub mod capture;
mod chip;
pub mod command;
pub mod commands;
pub mod decode;
pub mod infrared;
pub mod package;
pub mod qr;
pub mod report;
mod run;
pub mod runner;
pub mod script;
pub mod session;
pub mod spectrum;
pub mod syntax;

pub use chip::{ChipValues, read_chip};
pub use run::{Answer, SpiAnswer, run_command};
