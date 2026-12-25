// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! systemd starts it for each capture, with the socket of the daemon as its input.

use std::{io, os::fd::AsFd, process::ExitCode};

use interpres_ble_capture::{monitor, serve};

fn main() -> ExitCode {
    // It is not a program for people, and as root it would have every privilege.
    if rustix::process::geteuid().is_root() {
        eprintln!("interpres-ble-capture: it must not run as root");
        return ExitCode::FAILURE;
    }
    let daemon = match io::stdin().as_fd().try_clone_to_owned() {
        Ok(daemon) => daemon,
        Err(error) => {
            eprintln!("interpres-ble-capture: {error}");
            return ExitCode::FAILURE;
        }
    };
    match serve(&daemon, monitor::open) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("interpres-ble-capture: {error}");
            ExitCode::FAILURE
        }
    }
}
