// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: GPL-3.0-or-later

//! The interactive mode.

use std::io::IsTerminal;

use interpres_api::{ApiError, Client, ErrorCode, I2cMessage, I2cReadRequest, I2cTransferRequest};
use interpres_proto::syntax::{self, I2cTransfer, SyntaxError};
use rustyline::{
    Context, Editor, Helper, completion::Completer, error::ReadlineError, highlight::Highlighter,
    hint::Hinter, history::DefaultHistory, validate::Validator,
};

use crate::{
    adc,
    agent::Agent,
    i2c::{declare, millivolts, number},
    output::{self, Exit, Report},
};

struct Entry {
    /// Protocol that needs the command, or none if it is always available.
    protocol: Option<&'static str>,
    word: &'static str,
    usage: &'static str,
    help: &'static str,
}

const fn entry(
    protocol: Option<&'static str>,
    word: &'static str,
    usage: &'static str,
    help: &'static str,
) -> Entry {
    Entry {
        protocol,
        word,
        usage,
        help,
    }
}

const I2C: Option<&str> = Some("i2c");
const GPIO: Option<&str> = Some("gpio");
const ADC: Option<&str> = Some("adc");

const COMMANDS: [Entry; 14] = [
    entry(
        I2C,
        "[",
        "[ADDRESS BYTES r:N]",
        "Write bytes, read N bytes, or both",
    ),
    entry(
        I2C,
        "scan",
        "scan",
        "Look for devices. This sends traffic to every address",
    ),
    entry(
        I2C,
        "memory",
        "memory [...]",
        "Write to an address where memories usually are",
    ),
    entry(GPIO, "list", "list", "Describe the lines"),
    entry(GPIO, "get", "get LINE", "Read a line without changing it"),
    entry(
        GPIO,
        "set",
        "set LINE high|low",
        "Make a line an output until `release` or leaving the bus",
    ),
    entry(GPIO, "release", "release", "Return every output to input"),
    entry(
        ADC,
        "read",
        "read CHANNEL [VOLTS]",
        "Measure a channel, with the reference that you measured",
    ),
    entry(
        I2C,
        "voltage",
        "voltage 3.3|5",
        "Declare the circuit's voltage, which writes need",
    ),
    entry(
        GPIO,
        "voltage",
        "voltage 3.3|5",
        "Declare the circuit's voltage, which writes need",
    ),
    entry(None, "buses", "buses", "List the connected buses"),
    entry(
        None,
        "use",
        "use BUS",
        "Take a bus and leave the current one",
    ),
    entry(None, "help", "help", "Show the commands of this bus"),
    entry(None, "quit", "quit", "Leave. Ctrl+D does the same"),
];

fn commands(protocol: Option<&str>) -> impl Iterator<Item = &'static Entry> {
    COMMANDS
        .iter()
        .filter(move |entry| entry.protocol.is_none() || entry.protocol == protocol)
}

fn help(protocol: Option<&str>) -> String {
    commands(protocol)
        .map(|entry| format!("  {:<22}{}\n", entry.usage, entry.help))
        .collect()
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum Action {
    Transfer { transfer: I2cTransfer, memory: bool },
    Scan,
    List,
    Get(u32),
    Set(u32, bool),
    Release,
    Read(u32, Option<u32>),
    Voltage(u32),
    Buses,
    Use(String),
    Help,
    Quit,
}

/// Understands a whole line before anything is done. An empty line is nothing.
fn parse(line: &str, protocol: Option<&str>) -> Result<Option<Action>, SyntaxError> {
    let mut words = positions(line).into_iter();
    let Some((start, word)) = words.next() else {
        return Ok(None);
    };
    let fail = |position, message: String| Err(SyntaxError { position, message });
    let name = if word.starts_with('[') { "[" } else { word };
    if !commands(protocol).any(|entry| entry.word == name) {
        let message = if let Some(entry) = COMMANDS.iter().find(|entry| entry.word == name) {
            let needed = entry.protocol.unwrap_or_default();
            format!("`{name}` needs an {needed} bus. Choose one with `use BUS`")
        } else {
            format!("`{word}` is not a command. Enter `help` to see them")
        };
        return fail(start, message);
    }
    if name == "[" {
        let transfer = syntax::i2c(line)?;
        let memory = false;
        return Ok(Some(Action::Transfer { transfer, memory }));
    }
    if name == "memory" {
        // Spaces keep the positions of the errors.
        let blank = " ".repeat(start + word.chars().count());
        let rest: String = line.chars().skip(blank.len()).collect();
        let transfer = syntax::i2c(&(blank + &rest))?;
        let memory = true;
        return Ok(Some(Action::Transfer { transfer, memory }));
    }

    let end = line.trim_end().chars().count();
    let mut argument = |what: &str| {
        words.next().ok_or_else(|| SyntaxError {
            position: end,
            message: format!("{what} is missing"),
        })
    };
    let numeric = |(position, word): (usize, &str)| {
        number::<u32>(word).map_err(|error| SyntaxError {
            position,
            message: format!("`{word}` is not a number: {error}"),
        })
    };
    let action = match name {
        "scan" => Action::Scan,
        "list" => Action::List,
        "get" => Action::Get(numeric(argument("The line")?)?),
        "set" => {
            let line = numeric(argument("The line")?)?;
            match argument("`high` or `low`")? {
                (_, "high") => Action::Set(line, true),
                (_, "low") => Action::Set(line, false),
                (position, _) => return fail(position, "Use `high` or `low`".into()),
            }
        }
        "release" => Action::Release,
        "read" => {
            let channel = numeric(argument("The channel")?)?;
            let reference = match words.next() {
                Some((position, word)) => match adc::reference(word) {
                    Ok(reference) => Some(reference),
                    Err(error) => return fail(position, format!("`{word}`: {error}")),
                },
                None => None,
            };
            Action::Read(channel, reference)
        }
        "voltage" => {
            let (position, word) = argument("The voltage, 3.3 or 5,")?;
            match millivolts(word) {
                Ok(voltage) => Action::Voltage(voltage),
                Err(error) => return fail(position, format!("`{word}`: {error}")),
            }
        }
        "buses" => Action::Buses,
        "use" => Action::Use(argument("The bus")?.1.into()),
        "help" => Action::Help,
        _ => Action::Quit,
    };
    match words.next() {
        Some((position, _)) => fail(position, "Nothing else was expected".into()),
        None => Ok(Some(action)),
    }
}

/// Words of a line with the number of characters before them.
fn positions(line: &str) -> Vec<(usize, &str)> {
    let mut words = Vec::new();
    let mut start = None;
    let ends = line.char_indices().chain([(line.len(), ' ')]);
    for (position, (index, character)) in ends.enumerate() {
        match (character.is_whitespace(), start) {
            (false, None) => start = Some((position, index)),
            (true, Some((position, first))) => {
                words.push((position, &line[first..index]));
                start = None;
            }
            _ => {}
        }
    }
    words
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
        self.client.acquire(bus).await?;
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
        let client = self.client;
        let Some(current) = &mut self.current else {
            let action = "Choose one with `use BUS`.";
            return Err(ApiError::new(
                ErrorCode::NotAcquired,
                "No bus is in use",
                action,
            ));
        };
        let bus = current.bus.as_str();
        Ok(match action {
            Action::Transfer { transfer, memory } => {
                return self::transfer(client, bus, transfer, memory).await;
            }
            Action::Scan => Report::I2cScan(client.i2c_scan(bus).await?),
            Action::List => Report::GpioLines(client.gpio_lines(bus).await?),
            Action::Get(line) => Report::GpioLevel {
                line,
                high: client.gpio_get(bus, line).await?,
            },
            Action::Set(line, high) => {
                let _agent = Agent::start(&client.name());
                client.gpio_set(bus, line, high).await?;
                Report::GpioLevel { line, high }
            }
            Action::Release => {
                client.release(bus).await?;
                client.acquire(bus).await?;
                declare(client, bus, current.voltage).await?;
                Report::Nothing
            }
            Action::Read(channel, reference) => {
                Report::Adc(client.adc_read(bus, channel, reference).await?)
            }
            Action::Voltage(voltage) => {
                declare(client, bus, Some(voltage)).await?;
                current.voltage = Some(voltage);
                Report::Nothing
            }
            Action::Buses | Action::Use(_) | Action::Help | Action::Quit => Report::Nothing,
        })
    }
}

async fn transfer(
    client: &Client,
    bus: &str,
    transfer: I2cTransfer,
    memory: bool,
) -> Result<Report, ApiError> {
    let address = transfer.address;
    if transfer.only_reads() {
        let register = transfer.written.first();
        let request = I2cReadRequest {
            address,
            register: register.copied().unwrap_or_default().into(),
            register_bytes: u8::from(register.is_some()),
            length: transfer.read_length,
            clock_hz: 0,
        };
        return Ok(Report::I2cData(client.i2c_read(bus, request).await?));
    }
    let mut messages = vec![I2cMessage::write(transfer.written.clone())];
    if transfer.read_length > 0 {
        messages.push(I2cMessage::read(transfer.read_length));
    }
    let request = I2cTransferRequest {
        address,
        messages,
        clock_hz: 0,
        memory_confirmed: memory,
    };
    let _agent = Agent::start(&client.name());
    let result = client.i2c_transfer(bus, &request).await?;
    Ok(if transfer.read_length > 0 {
        Report::I2cData(result)
    } else {
        Report::I2cWrite {
            address,
            register: None,
            data: transfer.written,
            verified: false,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_commands_of_the_bus_are_understood() {
        assert_eq!(parse("  ", None), Ok(None));
        assert_eq!(parse("scan", I2C), Ok(Some(Action::Scan)));
        assert_eq!(parse("set 2 high", GPIO), Ok(Some(Action::Set(2, true))));
        assert_eq!(
            parse("read 1 5.04", ADC),
            Ok(Some(Action::Read(1, Some(5040))))
        );
        for (line, protocol, position, message) in [
            ("scan", GPIO, 0, "needs an i2c bus"),
            ("[0x50 r:1]", None, 0, "needs an i2c bus"),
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
