// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Interpres daemon.

use std::{env, path::PathBuf, process::ExitCode};

use interpres::{
    flags, hardware::Hardware, operations::Operator, service::Service, sessions::Recorder,
};
use interpres_client::FlagStatus;
use tokio::signal::unix::{SignalKind, signal};
use zbus::connection;

const USAGE: &str = "usage: interpres [--flags FILE] [--sessions DIRECTORY]";
const DEFAULT_SESSIONS: &str = "/var/lib/interpres/sessions";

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
    let options = Options::parse(env::args().skip(1))?;
    let flags = flags::load(&options.flags)?;
    let recorder = Recorder::new(&options.sessions)
        .map_err(|error| format!("cannot use {}: {error}", options.sessions.display()))?;
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| format!("cannot start the runtime: {error}"))?
        .block_on(serve(flags, Operator::new(recorder)))
}

fn refuse_root(real: bool, effective: bool) -> Result<(), String> {
    if real || effective {
        return Err("refusing to run as root; run it as the `interpres` user".into());
    }
    Ok(())
}

#[derive(Debug, Eq, PartialEq)]
struct Options {
    flags: PathBuf,
    sessions: PathBuf,
}

impl Options {
    fn parse(mut args: impl Iterator<Item = String>) -> Result<Self, String> {
        let mut options = Self {
            flags: flags::DEFAULT_PATH.into(),
            sessions: DEFAULT_SESSIONS.into(),
        };
        while let Some(name) = args.next() {
            let target = match name.as_str() {
                "--flags" => &mut options.flags,
                "--sessions" => &mut options.sessions,
                _ => return Err(USAGE.into()),
            };
            *target = args.next().ok_or(USAGE)?.into();
        }
        Ok(options)
    }
}

async fn serve(flags: Vec<FlagStatus>, operator: Operator) -> Result<(), String> {
    let listen = |kind| signal(kind).map_err(|error| format!("cannot handle signals: {error}"));
    let mut terminate = listen(SignalKind::terminate())?;
    let mut interrupt = listen(SignalKind::interrupt())?;

    let hardware =
        Hardware::system().map_err(|error| format!("cannot listen for devices: {error}"))?;
    let service = Service::start(
        connection::Builder::system(),
        flags,
        hardware,
        operator.clone(),
    )
    .await
    .map_err(|error| format!("cannot publish the service on the system bus: {error}"))?;
    let stopper = service.stopper();
    eprintln!("interpres: ready");

    let result = tokio::select! {
        _ = terminate.recv() => Ok(()),
        _ = interrupt.recv() => Ok(()),
        // Failing lets systemd start the daemon again.
        result = service.run() => result,
    };
    stopper.stop().await;
    let closed = operator.recorder(Recorder::close).await;
    closed.map_err(|error| format!("cannot close the session: {error}"))?;
    result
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
    fn arguments_choose_the_files() {
        let parse = |args: &[&str]| Options::parse(args.iter().map(ToString::to_string));
        let options = parse(&[]).expect("the defaults are valid");
        assert_eq!(options.flags, PathBuf::from(flags::DEFAULT_PATH));
        assert_eq!(options.sessions, PathBuf::from(DEFAULT_SESSIONS));
        let options = parse(&["--sessions", "b", "--flags", "a"]).expect("valid");
        assert_eq!(options.flags, PathBuf::from("a"));
        assert_eq!(options.sessions, PathBuf::from("b"));
        for invalid in [&["--flags"][..], &["--flags", "a", "b"], &["other"]] {
            assert_eq!(parse(invalid), Err(USAGE.into()));
        }
    }
}
