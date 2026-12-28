// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! One operation over a bus as a line of text. The interactive mode and the scripts
//! share it.

use std::time::Duration;

use interpres_client::GpioEdge;
use interpres_decoders::{
    onewire::{DS18B20, Number},
    profiles::{self, Profile, Step},
};

use crate::{
    pwm::{self, Wanted},
    syntax::{self, I2cTransfer, SpiTransfer, SyntaxError},
};

/// Describes a word that starts a line.
pub struct Entry {
    /// Protocol that needs the command, or none if it is always available.
    pub protocol: Option<&'static str>,
    pub word: &'static str,
    pub usage: &'static str,
    pub help: &'static str,
}

const fn entry(
    protocol: &'static str,
    word: &'static str,
    usage: &'static str,
    help: &'static str,
) -> Entry {
    Entry {
        protocol: Some(protocol),
        word,
        usage,
        help,
    }
}

/// The longest watch of a line of text, which cannot be interrupted.
const LONGEST_WATCH: Duration = Duration::from_secs(60);

const VOLTAGE: &str = "Declare the circuit's voltage, which writes need";

pub const COMMANDS: [Entry; 22] = [
    entry(
        "i2c",
        "[",
        "[ADDRESS BYTES r:N]",
        "Write bytes, read N bytes, or both",
    ),
    entry(
        "i2c",
        "scan",
        "scan",
        "Look for devices. This sends traffic to every address",
    ),
    entry(
        "i2c",
        "memory",
        "memory [...]",
        "Write to an address where memories usually are",
    ),
    entry(
        "i2c",
        "chip",
        "chip ADDRESS NAME [SETTING=VALUE]",
        "Show the values of a known chip with their units",
    ),
    entry("gpio", "list", "list", "Describe the lines"),
    entry("gpio", "get", "get LINE", "Read a line without changing it"),
    entry(
        "gpio",
        "set",
        "set LINE high|low",
        "Make a line an output until `release` or leaving the bus",
    ),
    entry(
        "gpio",
        "watch",
        "watch LINE... [rising|falling|both] TIME",
        "Count the edges of some lines during a time, up to 60s",
    ),
    entry("gpio", "release", "release", "Return every output to input"),
    entry(
        "adc",
        "read",
        "read CHANNEL [VOLTS]",
        "Measure a channel, with the reference that you measured",
    ),
    entry(
        "onewire",
        "search",
        "search",
        "Look for devices. This sends commands to the bus",
    ),
    entry(
        "onewire",
        "measure",
        "measure NUMBER",
        "Measure once with a DS18B20",
    ),
    entry("onewire", "voltage", "voltage 3.3|5", VOLTAGE),
    entry(
        "pwm",
        "round",
        "round CHANNEL PERIOD PULSE",
        "Show the signal that the bridge would make, such as `round 0 20ms 1.5ms`",
    ),
    entry(
        "pwm",
        "set",
        "set CHANNEL PERIOD PULSE",
        "Make a signal until `release` or leaving the bus",
    ),
    entry("pwm", "release", "release", "Stop every signal"),
    entry("pwm", "voltage", "voltage 3.3|5", VOLTAGE),
    entry("i2c", "voltage", "voltage 3.3|5", VOLTAGE),
    entry("gpio", "voltage", "voltage 3.3|5", VOLTAGE),
    entry(
        "spi",
        "[",
        "[BYTES r:N]",
        "Send bytes, read N bytes, or both, with the chip selected",
    ),
    entry(
        "spi",
        "checked",
        "checked [...]",
        "Transfer after measuring the signals of a bridge that can drive 5 V",
    ),
    entry("spi", "voltage", "voltage 3.3|5", VOLTAGE),
];

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Command {
    Transfer {
        transfer: I2cTransfer,
        memory: bool,
    },
    /// In mode 0, with the clock of the bridge.
    Spi {
        transfer: SpiTransfer,
        signals_checked: bool,
    },
    Scan,
    Chip(ChipCommand),
    List,
    Get(u32),
    Set(u32, bool),
    /// The edges of some lines during a time.
    Watch(Vec<u32>, GpioEdge, Duration),
    Release,
    /// A channel, and its reference in millivolts.
    Read(u32, Option<u32>),
    /// The devices of a 1-Wire bus.
    Search,
    /// The temperature of a DS18B20.
    Measure(Number),
    /// The signal that a channel would make.
    Round(u32, Wanted),
    /// A signal in a channel.
    Signal(u32, Wanted),
    /// Millivolts.
    Voltage(u32),
}

/// A known chip to read, already checked.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ChipCommand {
    pub address: u8,
    /// Name of the profile.
    pub name: &'static str,
    /// The ones that were given.
    pub settings: Vec<(String, String)>,
}

impl ChipCommand {
    /// What is known about the chip, and its settings.
    ///
    /// # Errors
    ///
    /// Says which setting is not valid.
    pub fn profile(&self) -> Result<(&'static Profile, profiles::Settings), String> {
        let profile = profiles::find(self.name).ok_or("It is not a known chip")?;
        let given = self.settings.iter();
        let given: Vec<_> = given.map(|(own, text)| (&**own, &**text)).collect();
        Ok((profile, profile.settings(&given)?))
    }
}

/// Finds a chip by its name.
///
/// # Errors
///
/// Says which ones are known.
pub fn known_chip(name: &str) -> Result<&'static Profile, String> {
    profiles::find(name).ok_or_else(|| {
        let names: Vec<_> = profiles::PROFILES.iter().map(|own| own.name).collect();
        format!("the known chips are: {}", names.join(", "))
    })
}

impl Command {
    /// Whether it needs the voltage of the circuit and an authorization.
    #[must_use]
    pub fn writes(&self) -> bool {
        match self {
            Self::Transfer { transfer, .. } => !transfer.only_reads(),
            // Any byte may be a write for the chip.
            Self::Set(..) | Self::Signal(..) | Self::Spi { .. } => true,
            // In 1-Wire even reading sends commands.
            Self::Search | Self::Measure(_) => true,
            // A chip can also be asleep, which is only known when it is read.
            Self::Chip(chip) => chip.profile().is_ok_and(|(profile, settings)| {
                let steps = (profile.steps)(&settings);
                steps.iter().any(|step| matches!(step, Step::Write(_)))
            }),
            _ => false,
        }
    }
}

/// Understands a line for a bus of this protocol.
///
/// # Errors
///
/// Fails with the position of the first thing that is not valid.
pub fn parse(line: &str, protocol: Option<&str>) -> Result<Command, SyntaxError> {
    let mut words = positions(line).into_iter();
    let Some((start, word)) = words.next() else {
        return Err(SyntaxError::new(0, "The line is empty"));
    };
    let fail = |position, message: String| Err(SyntaxError { position, message });
    let name = if word.starts_with('[') { "[" } else { word };
    let known = COMMANDS.iter().filter(|entry| entry.word == name);
    let needed: Vec<_> = known.filter_map(|entry| entry.protocol).collect();
    if needed.is_empty() {
        return fail(start, format!("`{word}` is not a command"));
    }
    if !needed.iter().any(|own| Some(*own) == protocol) {
        let article = if ["gpio", "onewire", "pwm"].contains(&needed[0]) {
            "a"
        } else {
            "an"
        };
        let needed = needed.join(" or ");
        return fail(start, format!("`{name}` needs {article} {needed} bus"));
    }
    if name == "[" && protocol == Some("spi") {
        return Ok(Command::Spi {
            transfer: syntax::spi(line)?,
            signals_checked: false,
        });
    }
    if name == "[" {
        let transfer = syntax::i2c(line)?;
        let memory = false;
        return Ok(Command::Transfer { transfer, memory });
    }
    if name == "checked" {
        return Ok(Command::Spi {
            transfer: syntax::spi(&without_start(line, start, word))?,
            signals_checked: true,
        });
    }
    if name == "memory" {
        let transfer = syntax::i2c(&without_start(line, start, word))?;
        let memory = true;
        return Ok(Command::Transfer { transfer, memory });
    }

    let end = line.trim_end().chars().count();
    let mut argument = |what: &str| {
        words
            .next()
            .ok_or_else(|| SyntaxError::new(end, format!("{what} is missing")))
    };
    let numeric = |(position, word): (usize, &str)| syntax::parse_number(position, word);
    let command = match name {
        "scan" => Command::Scan,
        "chip" => {
            let (position, word) = argument("The address")?;
            let address = syntax::parse_address(position, word)?;
            let (place, word) = argument("The name of the chip")?;
            let profile = match known_chip(word) {
                Ok(profile) => profile,
                Err(error) => return fail(place, format!("`{word}`: {error}")),
            };
            let mut settings = Vec::new();
            for (position, word) in words.by_ref() {
                let Some((name, value)) = word.split_once('=') else {
                    return fail(
                        position,
                        format!("`{word}` is not a setting, such as `a=1`"),
                    );
                };
                if let Err(error) = profile.settings(&[(name, value)]) {
                    return fail(position, error);
                }
                settings.push((name.into(), value.into()));
            }
            let chip = ChipCommand {
                address,
                name: profile.name,
                settings,
            };
            // Each one was valid, but one can be twice.
            if let Err(error) = chip.profile() {
                return fail(place, error);
            }
            Command::Chip(chip)
        }
        "search" => Command::Search,
        "measure" => {
            let (position, word) = argument("The number of the thermometer")?;
            match word.parse::<Number>() {
                Ok(number) if number.family() == DS18B20 => Command::Measure(number),
                Ok(_) => {
                    let message = "Only a DS18B20 can be read, whose number starts with `28-`";
                    return fail(position, message.into());
                }
                Err(error) => return fail(position, format!("`{word}`: {error}")),
            }
        }
        "list" => Command::List,
        "round" | "set" if protocol == Some("pwm") => {
            let channel = numeric(argument("The channel")?)?;
            let mut time = |what: &str| {
                let (position, word) = argument(what)?;
                pwm::parse_time(word).map_err(|error| SyntaxError {
                    position,
                    message: format!("`{word}`: {error}"),
                })
            };
            let wanted = Wanted {
                period_ns: time("The period, such as `20ms`,")?,
                pulse_ns: time("The pulse, such as `1.5ms`,")?,
            };
            if name == "set" {
                Command::Signal(channel, wanted)
            } else {
                Command::Round(channel, wanted)
            }
        }
        "get" => Command::Get(numeric(argument("The line")?)?),
        "set" => {
            let line = numeric(argument("The line")?)?;
            match argument("`high` or `low`")? {
                (_, "high") => Command::Set(line, true),
                (_, "low") => Command::Set(line, false),
                (position, _) => return fail(position, "Use `high` or `low`".into()),
            }
        }
        "watch" => {
            let mut lines = vec![numeric(argument("The line")?)?];
            let mut edge = GpioEdge::Both;
            let time = loop {
                match argument("The time, such as `2s`,")? {
                    (_, "rising") => edge = GpioEdge::Rising,
                    (_, "falling") => edge = GpioEdge::Falling,
                    (_, "both") => edge = GpioEdge::Both,
                    (position, word) if word.ends_with('s') => {
                        let time = parse_time(position, word)?;
                        if time > LONGEST_WATCH {
                            return fail(position, "The longest time is `60s`".into());
                        }
                        break time;
                    }
                    word => lines.push(numeric(word)?),
                }
            };
            Command::Watch(lines, edge, time)
        }
        "release" => Command::Release,
        "read" => {
            let channel = numeric(argument("The channel")?)?;
            let reference = match words.next() {
                Some((position, word)) => match reference(word) {
                    Ok(reference) => Some(reference),
                    Err(error) => return fail(position, format!("`{word}`: {error}")),
                },
                None => None,
            };
            Command::Read(channel, reference)
        }
        _ => {
            let (position, word) = argument("The voltage, 3.3 or 5,")?;
            match circuit_voltage(word) {
                Ok(voltage) => Command::Voltage(voltage),
                Err(error) => return fail(position, format!("`{word}`: {error}")),
            }
        }
    };
    match words.next() {
        Some((position, _)) => fail(position, "Nothing else was expected".into()),
        None => Ok(command),
    }
}

/// A time with its unit.
pub(crate) fn parse_time(position: usize, text: &str) -> Result<Duration, SyntaxError> {
    let (digits, unit) = match (text.strip_suffix("ms"), text.strip_suffix('s')) {
        (Some(digits), _) => (digits, 1),
        (None, Some(digits)) => (digits, 1000),
        _ => {
            let message = format!("`{text}` needs a unit, such as `100ms` or `2s`");
            return Err(SyntaxError::new(position, message));
        }
    };
    let number = Some(digits).filter(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()));
    let Some(number) = number.and_then(|digits| digits.parse::<u64>().ok()) else {
        let message = format!("`{text}` is not a time such as `100ms` or `2s`");
        return Err(SyntaxError::new(position, message));
    };
    Ok(Duration::from_millis(number.saturating_mul(unit)))
}

/// A line without its first word. Spaces keep the positions of the errors.
pub(crate) fn without_start(line: &str, start: usize, word: &str) -> String {
    let blank = start + word.chars().count();
    let rest = line.chars().skip(blank);
    std::iter::repeat_n(' ', blank).chain(rest).collect()
}

/// Millivolts of the only voltages that circuits of the bridges can have.
///
/// # Errors
///
/// Says what is accepted.
pub fn circuit_voltage(text: &str) -> Result<u32, String> {
    match text {
        "3.3" => Ok(3300),
        "5" => Ok(5000),
        _ => Err("it must be 3.3 or 5".into()),
    }
}

/// Volts as whole millivolts. The daemon checks the range.
///
/// # Errors
///
/// Fails if it is not a number or no reference could be so.
pub fn reference(text: &str) -> Result<u32, String> {
    let volts: f64 = text.parse().map_err(|_| "it is not a number")?;
    let millivolts = (volts * 1000.0).round();
    if !(1.0..=100_000.0).contains(&millivolts) {
        return Err("it is not a possible reference".into());
    }
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the range was just checked"
    )]
    Ok(millivolts as u32)
}

/// Words of a line with the number of characters before them.
#[must_use]
pub fn positions(line: &str) -> Vec<(usize, &str)> {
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
