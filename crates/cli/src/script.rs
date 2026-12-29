// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The `script` commands.

use std::{
    fmt::Write as _,
    io::{self, BufRead as _, IsTerminal as _, Read as _},
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

use clap::Subcommand;
use interpres_client::{ApiError, Client, ErrorCode};
use interpres_common::runner::{Outcome, Plan, Stopped, Write, writes};
use interpres_common::{
    pwm::{SLEEP_WARNING, signal_text},
    script::{self, Script, Step},
};
use serde_json::json;

use crate::{
    agent::Agent,
    output::{self, Exit, Report},
};

/// Much more than what a person can review.
const LONGEST: u64 = 1024 * 1024;

#[derive(Subcommand)]
pub enum Command {
    /// Say what a script does, without running it.
    Check { file: PathBuf },
    /// Run a script until its end or its first failure.
    Run {
        file: PathBuf,
        /// Bus to use if there are several of its protocol. It can be repeated.
        #[arg(long, value_name = "BUS")]
        bus: Vec<String>,
        /// Accept the writes without a question. Each one still needs its usual
        /// authorization.
        #[arg(long)]
        yes: bool,
    },
}

/// Reads a script, or explains everything that is wrong in it.
fn read(file: &Path, json: bool) -> Result<Result<Script, Exit>, ApiError> {
    let mut text = String::new();
    let read = std::fs::File::open(file)
        .and_then(|file| file.take(LONGEST + 1).read_to_string(&mut text))
        .and_then(|size| match size as u64 {
            0..=LONGEST => Ok(()),
            _ => Err(io::Error::other("it is too long for a script")),
        });
    read.map_err(|error| {
        ApiError::new(
            ErrorCode::Unsupported,
            format!("{}: {error}", file.display()),
            "Choose a text file. Nothing was sent.",
        )
    })?;
    let errors = match script::parse(&text) {
        Ok(script) => return Ok(Ok(script)),
        Err(errors) => errors,
    };
    let mut exit = Exit::Usage;
    for error in &errors {
        let line = text.lines().nth(error.line - 1).unwrap_or_default();
        // It could change what the terminal shows.
        let line: String = line
            .trim_start_matches('\u{feff}')
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        exit = output::script_error(file, error, &line, json);
    }
    if !json {
        eprintln!("Nothing was sent.");
    }
    Ok(Err(exit))
}

pub fn check(file: &Path, json: bool) -> Result<Report, ApiError> {
    let script = match read(file, json)? {
        Ok(script) => script,
        Err(exit) => return Ok(Report::Ended(exit)),
    };
    let writes = writes(&script);
    let list: Vec<_> = writes
        .iter()
        .map(|w| json!({ "line": w.line, "command": w.text, "bus": w.bus, "voltage_mv": w.voltage_mv }))
        .collect();
    Ok(Report::Live {
        json: json!({ "steps": script.steps.len(), "writes": list }),
        text: format!(
            "The script is valid and has {} steps.\n{}",
            script.steps.len(),
            announce(&writes)
        ),
    })
}

/// Every write, before the first one.
fn announce(writes: &[Write]) -> String {
    let mut text = match writes.len() {
        0 => return "It does not write.\n".into(),
        1 => "It writes once:\n".to_owned(),
        count => format!("It writes {count} times:\n"),
    };
    for write in writes {
        let _ = writeln!(
            text,
            "  line {:<4} {}  {}  ({} V)",
            write.line,
            write.bus,
            write.text,
            f64::from(write.voltage_mv) / 1000.0
        );
        if let Some(real) = &write.real {
            let real = signal_text(real.period_ns, real.pulse_ns);
            let _ = writeln!(text, "            The bridge makes {real}. {SLEEP_WARNING}");
        }
    }
    text
}

pub async fn run(
    client: &Client,
    file: &Path,
    chosen: &[String],
    yes: bool,
    json: bool,
) -> Result<Report, ApiError> {
    let script = match read(file, json)? {
        Ok(script) => script,
        Err(exit) => return Ok(Report::Ended(exit)),
    };
    let plan = Plan::new(script, &client.bridges().await?, chosen)?;
    let writes = plan.look(client).await?;
    if !writes.is_empty() {
        eprint!("{}", announce(&writes));
        if !yes {
            confirm(
                "Run it?",
                "The writes of the script were not accepted. Nothing was sent",
                "Review them, and answer `y` or add `--yes`.",
            )
            .await?;
        }
    }
    // Over SSH, each write may ask for the password.
    let _agent = (!writes.is_empty()).then(Agent::start);
    let show = |step: &Step, outcome: &Outcome| {
        output::print_now(&Report::Step(step.clone(), outcome.clone()), json);
    };
    // Ctrl+C ends the program, and then the daemon releases the buses.
    match plan.run(client, &AtomicBool::new(false), show).await {
        Ok(()) => Ok(Report::Ended(Exit::Success)),
        Err(stopped) => Err(explain(stopped)),
    }
}

/// Asks a question that only `y` accepts.
pub async fn confirm(question: &str, refused: &str, action: &str) -> Result<(), ApiError> {
    if io::stdin().is_terminal() {
        eprint!("{question} [y/N] ");
        let answer = tokio::task::spawn_blocking(|| {
            let mut answer = String::new();
            io::stdin().lock().read_line(&mut answer).map(|_| answer)
        });
        if let Ok(Ok(answer)) = answer.await
            && matches!(answer.trim(), "y" | "Y" | "yes")
        {
            return Ok(());
        }
    }
    Err(ApiError::new(
        ErrorCode::ConfirmationRequired,
        refused,
        action,
    ))
}

fn explain(stopped: Stopped) -> ApiError {
    let Stopped {
        line,
        text,
        error,
        not_run,
    } = stopped;
    let mut error = error.map_or_else(
        || ApiError::new(ErrorCode::Internal, "It was stopped", "Run it again."),
        |error| *error,
    );
    let rest = match not_run {
        0 => String::new(),
        1 => ". The step after it did not run".into(),
        count => format!(". The {count} steps after it did not run"),
    };
    error.message = format!("Line {line}, `{text}`: {}{rest}", error.message);
    error
}
