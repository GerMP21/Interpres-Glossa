// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Command-line client for Interpres.

mod adc;
mod agent;
mod ble;
mod can;
mod current_loop;
mod decode;
mod flash;
mod gpio;
mod i2c;
mod infrared;
mod isobus;
mod j1939;
mod logic;
mod lora;
mod modbus;
mod modbus_tcp;
mod network;
mod notice;
mod onewire;
mod output;
mod package;
mod profile;
mod pwm;
mod radio;
mod remote;
mod script;
mod sensors;
mod shell;
mod show;
mod spi;
mod traffic;
mod uart;
mod wifi;

use std::{
    env,
    path::{Path, PathBuf},
    process,
};

use agent::Agent;
use clap::{Parser, Subcommand};
use interpres_client::{ApiError, BridgeChange, ChangeKind, Client, ErrorCode};
use output::{Exit, Report};

/// Works with hardware buses through the Interpres daemon.
#[derive(Parser)]
#[command(version, after_help = output::exit_codes_help())]
struct Cli {
    /// Write the result as JSON.
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Check that the daemon is running and compatible.
    Status,
    /// List versions, buses and feature flags.
    Capabilities,
    /// List the connected bridges, their buses and their limits.
    Bridges,
    /// Show bridges as they are connected and disconnected, until interrupted.
    Watch,
    /// Find and read I2C devices.
    #[command(subcommand)]
    I2c(i2c::I2c),
    /// Transfer bytes with SPI devices.
    #[command(subcommand)]
    Spi(spi::Spi),
    /// Identify and copy flash memories, without any way to erase or program them.
    #[command(subcommand)]
    Flash(flash::Flash),
    /// Capture signals with a logic analyzer.
    #[command(subcommand)]
    Logic(logic::Logic),
    /// Measure radio frequencies and read radio sensors, without any way to transmit.
    #[command(subcommand)]
    Radio(radio::Radio),
    /// Read what LoRa nodes measure, through a board with the Meshtastic firmware.
    #[command(subcommand)]
    Lora(lora::Lora),
    /// Read and control GPIO lines.
    #[command(subcommand)]
    Gpio(gpio::Gpio),
    /// Measure voltages.
    #[command(subcommand)]
    Adc(adc::Adc),
    /// Find 1-Wire devices and read DS18B20 thermometers.
    #[command(subcommand, name = "onewire")]
    OneWire(onewire::OneWire),
    /// Make PWM signals, which stop when the command ends.
    #[command(subcommand)]
    Pwm(pwm::Pwm),
    /// Record codes of remote controls and send them.
    #[command(subcommand)]
    Ir(infrared::Ir),
    /// Listen and send on serial ports.
    #[command(subcommand)]
    Uart(uart::Uart),
    /// Look for Bluetooth Low Energy devices and read them, without any way to write.
    #[command(subcommand)]
    Ble(ble::Ble),
    /// Show WiFi networks and their signal, without changing the connection.
    #[command(subcommand)]
    Wifi(wifi::Wifi),
    /// Exchange UDP and TCP messages with a device of the network.
    #[command(subcommand)]
    Net(network::Net),
    /// Let another computer look at this one, or look at another one.
    #[command(subcommand)]
    Remote(remote::Remote),
    /// Listen to CAN buses, without any way to send.
    #[command(subcommand)]
    Can(can::Can),
    /// Read the parameters and faults of machinery, without any way to send.
    #[command(subcommand)]
    J1939(j1939::J1939),
    /// See who is heard on an ISOBUS network, without any way to send.
    #[command(subcommand)]
    Isobus(isobus::Isobus),
    /// Listen to Modbus RTU networks, or read from devices of a line or of the network.
    #[command(subcommand)]
    Modbus(modbus::Modbus),
    /// Measure sensors of 4 to 20 mA, over a resistor that you connected.
    #[command(subcommand)]
    Loop(current_loop::CurrentLoop),
    /// Work with a bus line by line, with a short syntax such as `[0x50 0x00 r:8]`.
    Interactive {
        /// Bus from `bridges`. It can also be chosen later.
        bus: Option<String>,
    },
    /// Open, close and list the sessions that record every operation.
    #[command(subcommand)]
    Session(Session),
    /// Repeat the operations of a file.
    #[command(subcommand)]
    Script(script::Command),
}

#[derive(Subcommand)]
enum Session {
    /// Start a session with a name.
    Open { name: String },
    /// Close the current session.
    Close,
    /// List the sessions, from the newest.
    List,
    /// Show with what a session was recorded: computer, bridges, buses and flags.
    Show {
        /// Identifier from `session list`. Without it, the newest one.
        id: Option<String>,
    },
    /// Save a session in one file, with a hash of everything it has.
    Export {
        /// Identifier from `session list`. Without it, the last one that is closed.
        id: Option<String>,
        /// Where to create the file. Without it, in this directory.
        #[arg(short, long, value_name = "FILE")]
        output: Option<PathBuf>,
    },
    /// Write a report for a client, in one HTML file, about a finished session.
    Report(package::ReportArguments),
    /// Check that an exported file did not change. Nothing is extracted.
    Verify { file: PathBuf },
}

fn main() {
    process::exit(run() as i32);
}

fn run() -> Exit {
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(error) => {
            let json = env::args().any(|argument| argument == "--json");
            return output::usage(&error, json);
        }
    };
    let result = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| {
            ApiError::new(
                ErrorCode::Internal,
                format!("Could not start the program: {error}"),
                "Check the system's resources.",
            )
        })
        .and_then(|runtime| runtime.block_on(execute(&cli.command, cli.json)));
    output::finish(result, cli.json)
}

async fn execute(command: &Command, json: bool) -> Result<Report, ApiError> {
    match command {
        Command::J1939(command) if !command.needs_daemon() => {
            return j1939::execute(None, command, json).await;
        }
        Command::Isobus(command) if !command.needs_daemon() => {
            return isobus::execute(None, command).await;
        }
        Command::Modbus(command) if !command.needs_daemon() => {
            return modbus::execute(None, command, json).await;
        }
        Command::Remote(command) if !command.needs_daemon() => {
            return remote::look(command, json).await;
        }
        Command::Script(script::Command::Check { file }) => return script::check(file, json),
        Command::Logic(logic::Logic::Decode(arguments)) if arguments.session.is_none() => {
            return decode::file(arguments);
        }
        Command::Session(Session::Verify { file }) => return package::verify(file),
        Command::Session(Session::Report(arguments)) if package::is_file(arguments) => {
            return package::report(Path::new(arguments.session()), arguments);
        }
        _ => {}
    }
    let client = Client::connect().await?;
    // Reading also needs a password over SSH.
    let _agent = env::var_os("SSH_CONNECTION").and_then(|_| Agent::start());
    Ok(match command {
        Command::Status => Report::Status(client.capabilities().await?),
        Command::Capabilities => Report::Capabilities(client.capabilities().await?),
        Command::Bridges => Report::Bridges(client.bridges().await?),
        Command::Watch => return watch(&client, json).await,
        Command::I2c(command) => return i2c::execute(&client, command).await,
        Command::Spi(command) => return spi::execute(&client, command).await,
        Command::Flash(command) => return flash::execute(&client, command, json).await,
        Command::Logic(command) => return logic::execute(&client, command, json).await,
        Command::Radio(command) => return radio::execute(&client, command, json).await,
        Command::Lora(command) => return lora::execute(&client, command, json).await,
        Command::Gpio(command) => return gpio::execute(&client, command, json).await,
        Command::Interactive { bus } => return shell::run(&client, bus.as_deref(), json).await,
        Command::Ir(command) => return infrared::execute(&client, command).await,
        Command::OneWire(command) => return onewire::execute(&client, command).await,
        Command::Pwm(command) => return pwm::execute(&client, command, json).await,
        Command::Adc(command) => return adc::execute(&client, command).await,
        Command::Uart(command) => return uart::execute(&client, command, json).await,
        Command::Ble(command) => return ble::execute(&client, command, json).await,
        Command::Wifi(command) => return wifi::execute(&client, command, json).await,
        Command::Net(command) => return network::execute(&client, command, json).await,
        Command::Remote(command) => return remote::execute(&client, command, json).await,
        Command::Can(command) => return can::execute(&client, command, json).await,
        Command::Loop(command) => return current_loop::execute(&client, command, json).await,
        Command::J1939(command) => {
            return j1939::execute(Some(&client), command, json).await;
        }
        Command::Isobus(command) => return isobus::execute(Some(&client), command).await,
        Command::Modbus(command) => {
            return modbus::execute(Some(&client), command, json).await;
        }
        Command::Script(script::Command::Run { file, bus, yes }) => {
            return script::run(&client, file, bus, *yes, json).await;
        }
        Command::Script(script::Command::Check { file }) => return script::check(file, json),
        Command::Session(Session::Open { name }) => {
            Report::Sessions(vec![client.open_session(name).await?], "")
        }
        Command::Session(Session::Close) => {
            let closed = client.close_session().await?;
            Report::Sessions(closed.into_iter().collect(), "No session was open")
        }
        Command::Session(Session::Export { id, output }) => {
            return package::export(&client, id.as_deref(), output.as_deref()).await;
        }
        Command::Session(Session::Report(arguments)) => {
            package::report_session(&client, arguments).await?
        }
        Command::Session(Session::Verify { file }) => return package::verify(file),
        Command::Session(Session::Show { id }) => show::show(&client, id.as_deref()).await?,
        Command::Session(Session::List) => {
            Report::Sessions(client.sessions().await?, "No sessions")
        }
    })
}

/// Ends when the daemon stops or nobody reads the output.
async fn watch(client: &Client, json: bool) -> Result<Report, ApiError> {
    let mut changes = client.watch().await?;
    let mut power = client.watch_power().await?;
    for bridge in client.bridges().await? {
        let kind = ChangeKind::Connected;
        if !output::print_change(BridgeChange { kind, bridge }, json) {
            return Ok(Report::Nothing);
        }
    }
    loop {
        let report = tokio::select! {
            change = changes.next() => Report::Change(change?),
            warning = power.next() => Report::Power(warning?),
        };
        if !output::print_now(&report, json) {
            return Ok(Report::Nothing);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{fmt::Write as _, fs, path::Path};

    use clap::CommandFactory;

    use super::Cli;

    const START: &str = "<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0

Generated by a test of crates/cli/src/main.rs. Do not edit it.
-->

# Command reference

What `--help` says of every command. [The guide](../cli.md) has a summary, the exit codes and the JSON format.
";

    fn describe(command: &mut clap::Command, names: &str, text: &mut String) {
        let name = format!("{names}{}", command.get_name());
        let help = command.render_long_help().to_string();
        let help: Vec<_> = help.lines().map(str::trim_end).collect();
        write!(text, "\n## {name}\n\n```text\n{}\n```\n", help.join("\n")).expect("it is memory");
        for part in command.get_subcommands_mut() {
            if part.get_name() != "help" {
                describe(part, &format!("{name} "), text);
            }
        }
    }

    /// `UPDATE_REFERENCE=1` writes it again.
    #[test]
    fn the_reference_has_every_command() {
        let mut command = Cli::command().term_width(100);
        command.build();
        let mut text = String::from(START);
        describe(&mut command, "", &mut text);
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/reference/cli.md");
        if std::env::var_os("UPDATE_REFERENCE").is_some() {
            fs::write(&path, &text).expect("it can be written");
        }
        let current = fs::read_to_string(&path).unwrap_or_default();
        assert!(
            current == text,
            "run `just reference`: the commands are not like {}",
            path.display()
        );
    }

    /// Words of a line of a shell, which can have quotes and a comment at the end.
    fn words(line: &str) -> Vec<String> {
        let mut words = Vec::new();
        let mut word = None::<String>;
        let mut quote = None;
        for letter in line.chars() {
            match (quote, letter) {
                (Some(open), _) if open == letter => quote = None,
                (None, '\'' | '"') => {
                    quote = Some(letter);
                    word.get_or_insert_default();
                }
                (None, '#') if word.is_none() => break,
                (None, ' ') => words.extend(word.take()),
                _ => word.get_or_insert_default().push(letter),
            }
        }
        words.extend(word);
        words
    }

    /// A manual with a command that does not exist is worse than none.
    #[test]
    fn every_command_of_the_manual_is_valid() {
        let docs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs");
        let (mut checked, mut wrong) = (0, Vec::new());
        for directory in ["..", "", "guide", "protocols", "examples"] {
            let files = fs::read_dir(docs.join(directory)).expect("it exists");
            for file in files.map(|file| file.expect("it can be read").path()) {
                if file.extension().is_none_or(|extension| extension != "md") {
                    continue;
                }
                let text = fs::read_to_string(&file).expect("it is text");
                for line in text.lines().map(str::trim) {
                    let line = line.strip_prefix("$ ").unwrap_or(line);
                    let line = line.strip_suffix(" &").unwrap_or(line);
                    if !line.starts_with("interpres-cli ") || line.contains(['|', '>', '\\']) {
                        continue;
                    }
                    if let Err(error) = Cli::command().try_get_matches_from(words(line)) {
                        let shown = matches!(
                            error.kind(),
                            clap::error::ErrorKind::DisplayHelp
                                | clap::error::ErrorKind::DisplayVersion
                        );
                        if !shown {
                            wrong.push(format!("{}: {line}\n{error}", file.display()));
                        }
                    }
                    checked += 1;
                }
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
        assert!(checked > 60, "only {checked} were found");
    }
}
