// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What the Interpres programs share and does not belong in a library for others:
//! the short syntax, scripts, session files, packages and reports.

pub mod btsnoop;
pub mod capture;
mod chip;
mod chip_text;
pub mod command;
pub mod commands;
mod current_loop;
pub mod decode;
pub mod edges;
pub mod infrared;
pub mod lora;
pub mod onewire;
pub mod package;
pub mod pwm;
pub mod qr;
pub mod report;
mod run;
pub mod runner;
pub mod script;
pub mod sensors;
pub mod session;
pub mod spectrum;
pub mod syntax;

pub use chip::{ChipBlock, ChipValues, read_chip};
pub use chip_text::{chip_notices, chip_words, clock_difference, quantity_note};
pub use current_loop::{
    LoopInput, certain_text, declare_loop, loop_certainty, loop_numbers, loop_source, loop_state,
    loop_warnings, read_loop_input, unfit_text,
};
pub use run::{Answer, SpiAnswer, Watched, edges_ended, run_command};
