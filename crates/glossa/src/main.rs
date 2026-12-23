// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: GPL-3.0-or-later

//! Glossa, the graphical client for Interpres.

use std::process::ExitCode;

// Declared before the interface exists so the license and advisory checks cover GTK.
use adw as _;
use gtk as _;

fn main() -> ExitCode {
    eprintln!("{} is not implemented yet", env!("CARGO_PKG_NAME"));
    ExitCode::FAILURE
}
