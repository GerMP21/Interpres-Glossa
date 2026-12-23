// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: GPL-3.0-or-later

//! Interpres daemon.

mod flags;
mod service;

use std::{env, path::PathBuf, process::ExitCode};

use tokio::signal::unix::{SignalKind, signal};

const USAGE: &str = "usage: interpres [--flags FILE]";

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("interpres: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    refuse_root(
        rustix::process::getuid().is_root(),
        rustix::process::geteuid().is_root(),
    )?;
    let flags = flags::load(&flags_path(env::args().skip(1))?)?;
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| format!("cannot start the runtime: {error}"))?
        .block_on(serve(flags))
}

fn refuse_root(real: bool, effective: bool) -> Result<(), String> {
    if real || effective {
        return Err("refusing to run as root; run it as the `interpres` user".into());
    }
    Ok(())
}

fn flags_path(mut args: impl Iterator<Item = String>) -> Result<PathBuf, String> {
    match (args.next().as_deref(), args.next(), args.next()) {
        (None, _, _) => Ok(flags::DEFAULT_PATH.into()),
        (Some("--flags"), Some(path), None) => Ok(path.into()),
        _ => Err(USAGE.into()),
    }
}

async fn serve(flags: Vec<interpres_api::FlagStatus>) -> Result<(), String> {
    let listen = |kind| signal(kind).map_err(|error| format!("cannot handle signals: {error}"));
    let mut terminate = listen(SignalKind::terminate())?;
    let mut interrupt = listen(SignalKind::interrupt())?;

    let connection = service::serve(flags)
        .await
        .map_err(|error| format!("cannot publish the service on the system bus: {error}"))?;
    eprintln!("interpres: ready");

    tokio::select! {
        _ = terminate.recv() => Ok(()),
        _ = interrupt.recv() => Ok(()),
        // Failing lets systemd start the daemon again.
        () = connection.closed() => Err("lost the connection to the system bus".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn root_is_refused_with_the_right_user() {
        for (real, effective) in [(true, true), (true, false), (false, true)] {
            let error = refuse_root(real, effective).expect_err("root is refused");
            assert!(error.contains("`interpres`"));
        }
        assert!(refuse_root(false, false).is_ok());
    }

    #[test]
    fn arguments_choose_the_flags_file() {
        let path = |args: &[&str]| flags_path(args.iter().map(ToString::to_string));
        assert_eq!(path(&[]), Ok(flags::DEFAULT_PATH.into()));
        assert_eq!(path(&["--flags", "a.toml"]), Ok("a.toml".into()));
        assert!(path(&["--flags"]).is_err());
        assert!(path(&["--flags", "a", "b"]).is_err());
        assert!(path(&["other"]).is_err());
    }
}
