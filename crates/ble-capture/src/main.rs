// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! systemd starts it for each capture, with the socket of the daemon as its input. Where
//! there is no systemd, `--listen PATH` waits for the daemon in that socket, and serves
//! one capture after another.

use std::{env, io, os::fd::AsFd, path::Path, process::ExitCode};

use interpres_ble_capture::{listen, monitor, serve};
use rustix::net::accept;

fn main() -> ExitCode {
    // It is not a program for people, and as root it would have every privilege.
    if rustix::process::geteuid().is_root() {
        return failure("it must not run as root");
    }
    let arguments: Vec<_> = env::args_os().skip(1).collect();
    let result = match arguments.as_slice() {
        [] => io::stdin()
            .as_fd()
            .try_clone_to_owned()
            .and_then(|daemon| serve(&daemon, monitor::open)),
        [option, path] if option == "--listen" => wait_for_captures(Path::new(path)),
        _ => return failure("usage: interpres-ble-capture [--listen PATH]"),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => failure(&error.to_string()),
    }
}

fn failure(reason: &str) -> ExitCode {
    eprintln!("interpres-ble-capture: {reason}");
    ExitCode::FAILURE
}

/// Only returns if the socket stops working. A capture that fails does not end the next.
fn wait_for_captures(path: &Path) -> io::Result<()> {
    let socket = listen(path)?;
    loop {
        let daemon = match accept(&socket) {
            Ok(daemon) => daemon,
            Err(rustix::io::Errno::INTR | rustix::io::Errno::CONNABORTED) => continue,
            Err(error) => return Err(error.into()),
        };
        if let Err(error) = serve(&daemon, monitor::open) {
            eprintln!("interpres-ble-capture: {error}");
        }
    }
}
