// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The interactive mode.

use std::io::IsTerminal;

use interpres_client::{ApiError, Client, ErrorCode};
use interpres_common::run_command;
use interpres_common::{
    commands::{self, COMMANDS, Command, Entry, positions},
    pwm::{SLEEP_WARNING, signal_text},
    syntax::SyntaxError,
};
use rustyline::{
    Context, Editor, Helper, completion::Completer, error::ReadlineError, highlight::Highlighter,
    hint::Hinter, history::DefaultHistory, validate::Validator,
};

use crate::{
    agent::Agent,
    output::{self, Exit, Report},
};

const fn entry(word: &'static str, usage: &'static str, help: &'static str) -> Entry {
    Entry {
        protocol: None,
        word,
        usage,
        help,
    }
}

/// What the interactive mode adds.
const OWN: [Entry; 4] = [
    entry("buses", "buses", "List the connected buses"),
    entry("use", "use BUS", "Take a bus and leave the current one"),
    entry("help", "help", "Show the commands of this bus"),
    entry("quit", "quit", "Leave. Ctrl+D does the same"),
];

fn commands(protocol: Option<&str>) -> impl Iterator<Item = &'static Entry> {
    COMMANDS
        .iter()
        .chain(&OWN)
        .filter(move |entry| entry.protocol.is_none() || entry.protocol == protocol)
}

fn help(protocol: Option<&str>) -> String {
    commands(protocol)
        .map(|entry| format!("  {:<22}{}\n", entry.usage, entry.help))
        .collect()
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum Action {
    Command(Command),
    Buses,
    Use(String),
    Help,
    Quit,
}

/// Understands a whole line before anything is done. An empty line is nothing.
fn parse(line: &str, protocol: Option<&str>) -> Result<Option<Action>, SyntaxError> {
    let words = positions(line);
    let Some((start, word)) = words.first() else {
        return Ok(None);
    };
    let fail = |position, message: String| Err(SyntaxError { position, message });
    let (action, rest) = match *word {
        "buses" => (Action::Buses, &words[1..]),
        "help" => (Action::Help, &words[1..]),
        "quit" => (Action::Quit, &words[1..]),
        "use" => match words.get(1) {
            Some((_, bus)) => (Action::Use((*bus).into()), &words[2..]),
            None => {
                let end = line.trim_end().chars().count();
                return fail(end, "The bus is missing".into());
            }
        },
        _ => {
            return match commands::parse(line, protocol) {
                Ok(command) => Ok(Some(Action::Command(command))),
                Err(error) if error.position == *start => {
                    let known = commands(protocol).any(|entry| word.starts_with(entry.word));
                    let hint = if known {
                        ""
                    } else if error.message.contains("needs") {
                        ". Choose one with `use BUS`"
                    } else {
                        ". Enter `help` to see them"
                    };
                    fail(error.position, error.message + hint)
                }
                Err(error) => Err(error),
            };
        }
    };
    match rest.first() {
        Some((position, _)) => fail(*position, "Nothing else was expected".into()),
        None => Ok(Some(action)),
    }
}

/// Offers what can be written at the end of `line`, and where it starts.
fn complete(line: &str, protocol: Option<&str>, buses: &[String]) -> (usize, Vec<String>) {
    let start = line.rfind(char::is_whitespace).map_or(0, |index| {
        index + line[index..].chars().next().map_or(1, char::len_utf8)
    });
    let (before, partial) = line.split_at(start);
    let before: Vec<&str> = before.split_whitespace().collect();
    let available = |word| commands(protocol).any(|entry| entry.word == word);
    let options: Vec<String> = match before[..] {
        [] => commands(protocol).map(|entry| entry.word.into()).collect(),
        ["use"] => buses.to_vec(),
        ["voltage"] if available("voltage") => vec!["3.3".into(), "5".into()],
        ["set", _] if available("set") => vec!["high".into(), "low".into()],
        _ => Vec::new(),
    };
    let options = options.into_iter().filter(|o| o.starts_with(partial));
    (start, options.collect())
}

#[derive(Default)]
struct Completions {
    protocol: Option<String>,
    buses: Vec<String>,
}

impl Completer for Completions {
    type Candidate = String;

    fn complete(
        &self,
        line: &str,
        position: usize,
        _: &Context<'_>,
    ) -> rustyline::Result<(usize, Vec<String>)> {
        let protocol = self.protocol.as_deref();
        Ok(complete(&line[..position], protocol, &self.buses))
    }
}

impl Hinter for Completions {
    type Hint = String;
}
impl Highlighter for Completions {}
impl Validator for Completions {}
impl Helper for Completions {}

/// The bus in use.
struct Current {
    bus: String,
    protocol: String,
    voltage: Option<u32>,
}

struct Shell<'a> {
    client: &'a Client,
    current: Option<Current>,
    json: bool,
}

/// Runs until the user leaves. A failure never ends it.
pub async fn run(client: &Client, bus: Option<&str>, json: bool) -> Result<Report, ApiError> {
    let mut shell = Shell {
        client,
        current: None,
        json,
    };
    if let Some(bus) = bus {
        shell.take(bus).await?;
    }
    let mut editor: Editor<Completions, DefaultHistory> =
        Editor::new().map_err(|error| terminal(&error))?;
    editor.set_helper(Some(Completions::default()));
    if std::io::stdin().is_terminal() {
        eprintln!("Enter `help` to see the commands.");
    }
    let mut first_failure = Exit::Success;
    loop {
        let buses = shell.buses().await.unwrap_or_default();
        if let Some(completions) = editor.helper_mut() {
            completions.protocol = shell.protocol().map(Into::into);
            completions.buses = buses.into_iter().map(|(bus, _)| bus).collect();
        }
        let prompt = match &shell.current {
            Some(current) => format!("{}> ", current.bus),
            None => "interpres> ".into(),
        };
        // Waiting for the user must not stop the connection.
        let read = move || {
            let line = editor.readline(&prompt);
            (editor, line)
        };
        let (returned, line) = tokio::task::spawn_blocking(read)
            .await
            .map_err(|error| terminal(&error))?;
        editor = returned;
        let line = match line {
            Ok(line) => line,
            Err(ReadlineError::Interrupted) => continue,
            Err(ReadlineError::Eof) => break,
            Err(error) => return Err(terminal(&error)),
        };
        let action = match parse(&line, shell.protocol()) {
            Ok(None) => continue,
            Ok(Some(action)) => Ok(action),
            Err(error) => Err(error),
        };
        // Without this, a line would only stay if it were valid.
        let _ = editor.add_history_entry(line.as_str());
        let exit = match action {
            Ok(Action::Quit) => break,
            Ok(action) => output::finish(shell.execute(action).await, json),
            Err(error) => output::syntax(&line, &error, json),
        };
        if first_failure == Exit::Success {
            first_failure = exit;
        }
    }
    // A person already saw each failure, but a program needs the code.
    if std::io::stdin().is_terminal() {
        first_failure = Exit::Success;
    }
    if let Some(current) = shell.current.take() {
        client.release(&current.bus).await?;
    }
    Ok(Report::Ended(first_failure))
}

fn terminal(error: &dyn std::fmt::Display) -> ApiError {
    ApiError::new(
        ErrorCode::Internal,
        format!("The terminal failed: {error}"),
        "Use the commands that `--help` lists instead.",
    )
}

impl Shell<'_> {
    fn protocol(&self) -> Option<&str> {
        self.current.as_ref().map(|c| c.protocol.as_str())
    }

    /// Every connected bus and its protocol.
    async fn buses(&self) -> Result<Vec<(String, String)>, ApiError> {
        let bridges = self.client.bridges().await?;
        let buses = bridges.into_iter().flat_map(|bridge| bridge.buses);
        Ok(buses.map(|bus| (bus.id, bus.protocol)).collect())
    }

    /// Leaves the current bus first, so a failure never leaves the wrong one.
    async fn take(&mut self, bus: &str) -> Result<(), ApiError> {
        if let Some(current) = self.current.take() {
            match self.client.release(&current.bus).await {
                // It was disconnected or the daemon started again.
                Err(error) if error.code == ErrorCode::NotAcquired => {}
                Err(error) if error.code == ErrorCode::UnknownBus => {}
                other => other?,
            }
        }
        crate::notice::acquire(self.client, bus).await?;
        let found = self.buses().await?.into_iter().find(|(id, _)| id == bus);
        let (bus, protocol) = found.ok_or_else(|| {
            let action = "Connect the bridge again.";
            ApiError::new(ErrorCode::Disconnected, "It was just disconnected", action).on_bus(bus)
        })?;
        self.current = Some(Current {
            bus,
            protocol,
            voltage: None,
        });
        Ok(())
    }

    async fn execute(&mut self, action: Action) -> Result<Report, ApiError> {
        match &action {
            Action::Help => {
                let help = help(self.protocol());
                if self.json {
                    eprint!("{help}");
                } else {
                    print!("{help}");
                }
                return Ok(Report::Nothing);
            }
            Action::Buses => return Ok(Report::Bridges(self.client.bridges().await?)),
            Action::Use(bus) => return self.take(bus).await.map(|()| Report::Nothing),
            _ => {}
        }
        let Some(current) = &mut self.current else {
            let action = "Choose one with `use BUS`.";
            return Err(ApiError::new(
                ErrorCode::NotAcquired,
                "No bus is in use",
                action,
            ));
        };
        let Action::Command(command) = action else {
            return Ok(Report::Nothing);
        };
        if let Command::Signal(channel, wanted) = &command {
            // The permission can be asked for from now on.
            let (period, pulse) = (wanted.period_ns, wanted.pulse_ns);
            let real = self.client.pwm_round(&current.bus, *channel, period, pulse);
            let real = real.await?;
            let real = signal_text(real.period_ns, real.pulse_ns);
            eprintln!("Channel {channel} will make {real}. {SLEEP_WARNING}");
        }
        let _agent = command.writes().then(Agent::start);
        let answer = run_command(self.client, &current.bus, &command, current.voltage).await?;
        if let Command::Voltage(voltage) = command {
            current.voltage = Some(voltage);
        }
        Ok(answer.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const I2C: Option<&str> = Some("i2c");
    const GPIO: Option<&str> = Some("gpio");
    const ADC: Option<&str> = Some("adc");

    #[test]
    fn only_commands_of_the_bus_are_understood() {
        assert_eq!(parse("  ", None), Ok(None));
        assert_eq!(parse("scan", I2C), Ok(Some(Action::Command(Command::Scan))));
        assert_eq!(
            parse("set 2 high", GPIO),
            Ok(Some(Action::Command(Command::Set(2, true))))
        );
        assert_eq!(
            parse("read 1 5.04", ADC),
            Ok(Some(Action::Command(Command::Read(1, Some(5040)))))
        );
        for (line, protocol, position, message) in [
            ("scan", GPIO, 0, "needs an i2c bus"),
            ("[0x50 r:1]", None, 0, "needs an i2c or spi bus"),
            ("  explode", I2C, 2, "not a command"),
            ("set 2", GPIO, 5, "`high` or `low` is missing"),
            ("set 2 on", GPIO, 6, "Use `high`"),
            ("get x", GPIO, 4, "not a number"),
            ("scan now", I2C, 5, "Nothing else"),
            ("voltage 12", I2C, 8, "must be 3.3 or 5"),
            ("memory [0x50 0x00", I2C, 17, "`]` is missing"),
        ] {
            let error = parse(line, protocol).expect_err(line);
            assert_eq!(error.position, position, "{line}: {error}");
            assert!(error.message.contains(message), "{line}: {error}");
        }
    }

    #[test]
    fn completion_and_help_belong_to_the_bus() {
        let buses = ["mcp2221-0001/i2c".to_owned(), "cp2112-0002/i2c".to_owned()];
        for (line, protocol, start, expected) in [
            ("s", I2C, 0, vec!["scan"]),
            ("s", GPIO, 0, vec!["set"]),
            ("s", None, 0, vec![]),
            ("use m", None, 4, vec!["mcp2221-0001/i2c"]),
            ("set 1 h", GPIO, 6, vec!["high"]),
            ("set 1 h", I2C, 6, vec![]),
            ("voltage ", ADC, 8, vec![]),
        ] {
            let expected = expected.into_iter().map(String::from).collect();
            assert_eq!(
                complete(line, protocol, &buses),
                (start, expected),
                "{line}"
            );
        }
        assert!(help(I2C).contains("scan") && !help(I2C).contains("release"));
        assert!(!help(None).contains("voltage"));
    }
}
