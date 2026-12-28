// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Files with operations to repeat: the lines of the interactive mode, and `bus`,
//! `wait`, `expect` and `allow-fail`.
//!
//! A script is parsed completely before anything is done with it. There are no
//! variables or loops: a person must be able to review it.

use std::{fmt, time::Duration};

use crate::{
    commands::{self, Command, positions},
    syntax::{self, SyntaxError},
};

/// Protocols that scripts can use.
pub const PROTOCOLS: [&str; 6] = ["i2c", "gpio", "adc", "spi", "onewire", "pwm"];
/// Longest pause.
const LONGEST_WAIT: Duration = Duration::from_secs(3600);

#[derive(Clone, Debug, PartialEq)]
pub struct Script {
    pub steps: Vec<Step>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    /// Line of the file, from 1.
    pub line: usize,
    /// The line without comments.
    pub text: String,
    /// Whether the script continues if the device fails.
    pub allow_fail: bool,
    pub action: Action,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// Takes a bus: its identifier, or a protocol if only one is connected.
    Bus(String),
    Wait(Duration),
    /// Compares the last answer.
    Expect(Expected),
    Command(Command),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Expected {
    Bytes(Vec<u8>),
    /// Whether a line is high.
    Level(bool),
    /// Volts, both ends included.
    Volts(f64, f64),
    /// Degrees Celsius, both ends included.
    Degrees(f64, f64),
}

/// What is wrong in a script, and where.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScriptError {
    /// Line of the file, from 1.
    pub line: usize,
    pub error: SyntaxError,
}

impl fmt::Display for ScriptError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Line {}: {}", self.line, self.error)
    }
}

impl std::error::Error for ScriptError {}

/// The kind of answer that `expect` can compare.
#[derive(Clone, Copy)]
enum Answer {
    Bytes(u32),
    Level,
    Volts,
    Degrees,
}

/// What the lines before say.
#[derive(Default)]
struct State {
    protocol: Option<&'static str>,
    voltage: bool,
    answer: Option<Answer>,
}

/// Understands a whole script.
///
/// # Errors
///
/// Fails with everything that is wrong, one problem for each line.
pub fn parse(text: &str) -> Result<Script, Vec<ScriptError>> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let (mut steps, mut errors) = (Vec::new(), Vec::new());
    let mut state = State::default();
    for (number, line) in (1..).zip(text.lines()) {
        match parse_line(line, &mut state) {
            Ok(None) => {}
            Ok(Some((allow_fail, action))) => steps.push(Step {
                line: number,
                text: without_comment(line).trim().into(),
                allow_fail,
                action,
            }),
            Err(error) => errors.push(ScriptError {
                line: number,
                error,
            }),
        }
    }
    if steps.is_empty() && errors.is_empty() {
        errors.push(ScriptError {
            line: 1,
            error: SyntaxError::new(0, "The script has no operations"),
        });
    }
    if errors.is_empty() {
        Ok(Script { steps })
    } else {
        Err(errors)
    }
}

fn without_comment(line: &str) -> &str {
    let mut before = ' ';
    for (index, character) in line.char_indices() {
        if character == '#' && before.is_whitespace() {
            return &line[..index];
        }
        before = character;
    }
    line
}

/// Characters that make a terminal or an editor show something else.
fn is_deceptive(character: char) -> bool {
    (character.is_control() && character != '\t')
        || matches!(character, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}')
}

fn parse_line(line: &str, state: &mut State) -> Result<Option<(bool, Action)>, SyntaxError> {
    if let Some(position) = line.chars().position(is_deceptive) {
        let message = "There is an invisible character, which could hide what the line does";
        return Err(SyntaxError::new(position, message));
    }
    let mut line = without_comment(line).to_owned();
    let mut allow_fail = None;
    let first = positions(&line)
        .first()
        .map(|(start, word)| (*start, *word == "allow-fail"));
    if let Some((start, true)) = first {
        let word = "allow-fail";
        allow_fail = Some(start);
        line = commands::without_start(&line, start, word);
        if line.trim().is_empty() {
            let message = "Write the operation that may fail after `allow-fail`";
            return Err(SyntaxError::new(start + word.len(), message));
        }
    }
    let words = positions(&line);
    let Some(&(start, word)) = words.first() else {
        return Ok(None);
    };
    let action = match word {
        "bus" => Action::Bus(parse_bus(&line, &words, state)?),
        "wait" => {
            let (position, text) = only_argument(&line, &words, "The time, such as `100ms`,")?;
            Action::Wait(parse_wait(position, text)?)
        }
        "expect" => Action::Expect(parse_expected(&line, &words, state.answer)?),
        _ => Action::Command(parse_command(&line, start, state)?),
    };
    let can_fail = match &action {
        Action::Expect(_) => true,
        Action::Command(command) => !matches!(
            command,
            Command::Voltage(_) | Command::Release | Command::List
        ),
        _ => false,
    };
    match allow_fail {
        Some(start) if !can_fail => {
            let message = "`allow-fail` is only for operations with a device and for `expect`";
            Err(SyntaxError::new(start, message))
        }
        allowed => Ok(Some((allowed.is_some(), action))),
    }
}

fn only_argument<'a>(
    line: &str,
    words: &[(usize, &'a str)],
    what: &str,
) -> Result<(usize, &'a str), SyntaxError> {
    match words {
        [_, argument] => Ok(*argument),
        [_, _, (position, _), ..] => Err(SyntaxError::new(*position, "Nothing else was expected")),
        _ => {
            let end = line.trim_end().chars().count();
            Err(SyntaxError::new(end, format!("{what} is missing")))
        }
    }
}

fn parse_bus(
    line: &str,
    words: &[(usize, &str)],
    state: &mut State,
) -> Result<String, SyntaxError> {
    let (position, name) = only_argument(line, words, "The bus")?;
    // `mcp2221-0001/i2c` or only `i2c`.
    // An SPI bus can also say its chip select, as in `spi-cs1`.
    let last = name.rsplit('/').next();
    let last = last.and_then(|last| last.split("-cs").next());
    let protocol = PROTOCOLS.into_iter().find(|known| Some(*known) == last);
    let Some(protocol) = protocol else {
        let message = format!(
            "Scripts use buses of {}, such as `bus i2c` or `bus mcp2221-0001/i2c`",
            PROTOCOLS.join(", ")
        );
        return Err(SyntaxError::new(position, message));
    };
    *state = State {
        protocol: Some(protocol),
        ..State::default()
    };
    Ok(name.into())
}

fn parse_wait(position: usize, text: &str) -> Result<Duration, SyntaxError> {
    let time = commands::parse_time(position, text)?;
    if time > LONGEST_WAIT {
        return Err(SyntaxError::new(position, "The longest wait is `3600s`"));
    }
    Ok(time)
}

fn parse_expected(
    line: &str,
    words: &[(usize, &str)],
    answer: Option<Answer>,
) -> Result<Expected, SyntaxError> {
    let start = words[0].0;
    let Some(answer) = answer else {
        let message = "Nothing before this line gives a value to compare";
        return Err(SyntaxError::new(start, message));
    };
    match answer {
        Answer::Bytes(length) => {
            let mut bytes = Vec::new();
            for (position, word) in &words[1..] {
                let byte = syntax::parse_number(*position, word)?;
                let byte = u8::try_from(byte).map_err(|_| {
                    SyntaxError::new(*position, format!("`{word}` does not fit in a byte"))
                })?;
                bytes.push(byte);
            }
            if u32::try_from(bytes.len()) != Ok(length) {
                let message = format!(
                    "The operation before reads {length} bytes, and here there are {}",
                    bytes.len()
                );
                return Err(SyntaxError::new(start, message));
            }
            Ok(Expected::Bytes(bytes))
        }
        Answer::Level => match only_argument(line, words, "`high` or `low`")? {
            (_, "high") => Ok(Expected::Level(true)),
            (_, "low") => Ok(Expected::Level(false)),
            (position, _) => Err(SyntaxError::new(position, "Use `high` or `low`")),
        },
        Answer::Volts => {
            let (low, high) = parse_range(line, words, "volts", "3.2..3.4")?;
            Ok(Expected::Volts(low, high))
        }
        Answer::Degrees => {
            let (low, high) = parse_range(line, words, "degrees", "-5..8.5")?;
            Ok(Expected::Degrees(low, high))
        }
    }
}

/// Two numbers in order, with both ends included.
fn parse_range(
    line: &str,
    words: &[(usize, &str)],
    unit: &str,
    example: &str,
) -> Result<(f64, f64), SyntaxError> {
    let missing = format!("The range, such as `{example}`,");
    let (position, text) = only_argument(line, words, &missing)?;
    let number = |text: &str| text.parse::<f64>().ok().filter(|own| own.is_finite());
    let range = text
        .split_once("..")
        .and_then(|(low, high)| Some((number(low)?, number(high)?)));
    range.filter(|(low, high)| low <= high).ok_or_else(|| {
        let message = format!("`{text}` is not a range of {unit} such as `{example}`");
        SyntaxError::new(position, message)
    })
}

fn parse_command(line: &str, start: usize, state: &mut State) -> Result<Command, SyntaxError> {
    if state.protocol.is_none() {
        let message = "Choose a bus first, such as `bus i2c`";
        return Err(SyntaxError::new(start, message));
    }
    let command = commands::parse(line, state.protocol);
    // After an error, only the first of its consequences would help.
    state.answer = None;
    let command = command?;
    state.answer = match &command {
        Command::Transfer { transfer, .. } if transfer.read_length > 0 => {
            Some(Answer::Bytes(transfer.read_length))
        }
        Command::Spi { transfer, .. } if transfer.read_length > 0 => {
            Some(Answer::Bytes(transfer.read_length))
        }
        Command::Spi { transfer, .. } => u32::try_from(transfer.written.len())
            .ok()
            .map(Answer::Bytes),
        Command::Get(_) => Some(Answer::Level),
        Command::Read(..) => Some(Answer::Volts),
        Command::Measure(_) => Some(Answer::Degrees),
        _ => None,
    };
    state.voltage |= matches!(command, Command::Voltage(_));
    if command.writes() && !state.voltage {
        let message = "Measure the voltage of the circuit and declare it before the first write, \
                       such as `voltage 3.3`";
        return Err(SyntaxError::new(start, message));
    }
    Ok(command)
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXAMPLE: &str = "\
# Is it a BME280?
bus i2c
[0x76 0xd0 r]  # identifier
expect 0x60

voltage 3.3
[0x76 0xf4 0x27]
wait 10ms
allow-fail [0x77 0xd0 r]
bus mcp2221-0001/gpio
get 0
expect low
bus adc
read 1 5.04
expect 3.2..3.4
";

    #[test]
    fn a_whole_script_is_understood() {
        let script = parse(EXAMPLE).expect("it is valid");
        let lines: Vec<_> = script.steps.iter().map(|step| step.line).collect();
        assert_eq!(lines, [2, 3, 4, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15]);
        assert_eq!(script.steps[1].text, "[0x76 0xd0 r]");
        let actions: Vec<_> = script.steps.iter().map(|step| &step.action).collect();
        assert_eq!(*actions[0], Action::Bus("i2c".into()));
        assert_eq!(*actions[2], Action::Expect(Expected::Bytes(vec![0x60])));
        assert_eq!(*actions[5], Action::Wait(Duration::from_millis(10)));
        assert_eq!(*actions[9], Action::Expect(Expected::Level(false)));
        assert_eq!(*actions[12], Action::Expect(Expected::Volts(3.2, 3.4)));
        let allowed: Vec<_> = script.steps.iter().filter(|s| s.allow_fail).collect();
        assert_eq!(allowed.len(), 1);
        assert_eq!(allowed[0].text, "allow-fail [0x77 0xd0 r]");
        let writes = script.steps.iter().filter(|step| match &step.action {
            Action::Command(command) => command.writes(),
            _ => false,
        });
        assert_eq!(writes.count(), 1);
        // Windows line ends change nothing.
        assert_eq!(parse(&EXAMPLE.replace('\n', "\r\n")), Ok(script));
    }

    #[test]
    fn errors_say_where_they_are() {
        for (script, line, position, message) in [
            ("bus i2c\n\n  [0x50", 3, 7, "`]` is missing"),
            (
                "bus i2c\n  allow-fail [0xa0 r]",
                2,
                14,
                "not a 7-bit address",
            ),
            ("bus i2c\nallow-fail", 2, 10, "the operation that may fail"),
            ("bus i2c\nallow-fail wait 1s", 2, 0, "only for operations"),
            ("[0x50 r]", 1, 0, "Choose a bus first"),
            ("bus uart0", 1, 4, "Scripts use buses of"),
            ("bus", 1, 3, "The bus is missing"),
            ("bus i2c gpio", 1, 8, "Nothing else"),
            ("bus i2c\nget 1", 2, 0, "needs a gpio bus"),
            ("bus i2c\nuse adc", 2, 0, "not a command"),
            ("wait 100", 1, 5, "needs a unit"),
            ("wait ms", 1, 5, "not a time"),
            ("wait +1s", 1, 5, "not a time"),
            ("wait 3601s", 1, 5, "longest"),
            ("bus i2c\nexpect 0x60", 2, 0, "Nothing before"),
            ("bus i2c\n[0x50 r:2]\nexpect 1", 3, 0, "reads 2 bytes"),
            ("bus i2c\n[0x50 r]\nexpect 256", 3, 7, "in a byte"),
            (
                "bus i2c\n[0x50 r]\nbus gpio\nexpect 1",
                4,
                0,
                "Nothing before",
            ),
            ("bus adc\nread 1\nexpect 3.3", 3, 7, "not a range"),
            ("bus adc\nread 1\nexpect 4..3", 3, 7, "not a range"),
            (
                "bus onewire\nvoltage 3.3\nmeasure 10-000000000001",
                3,
                8,
                "Only a DS18B20",
            ),
            (
                "bus onewire\nvoltage 3.3\nmeasure 28",
                3,
                8,
                "such as `28-0403020164ff`",
            ),
            (
                "bus onewire\nvoltage 3.3\nmeasure 28-0403020164ff\nexpect 8",
                4,
                7,
                "of degrees",
            ),
            ("bus onewire\nsearch", 2, 0, "declare it before"),
            ("bus onewire\nread 1", 2, 0, "needs an adc bus"),
            ("bus i2c\n[0x50 0 1]", 2, 0, "Measure the voltage"),
            ("bus gpio\nset 1 high", 2, 0, "Measure the voltage"),
            ("wait 1s # \u{1b}[2J", 1, 10, "invisible"),
            ("wait 1s # \u{202e}", 1, 10, "invisible"),
            ("# only a comment\n", 1, 0, "no operations"),
        ] {
            let errors = parse(script).expect_err(script);
            assert_eq!(errors.len(), 1, "{script}: {errors:?}");
            let error = &errors[0];
            assert_eq!(
                (error.line, error.error.position),
                (line, position),
                "{script}: {error}"
            );
            assert!(error.error.message.contains(message), "{script}: {error}");
        }
    }

    #[test]
    fn every_wrong_line_is_reported() {
        let errors = parse("bus i2c\n[0x50\nscan\nexplode\nwait 1").expect_err("three are wrong");
        let lines: Vec<_> = errors.iter().map(|error| error.line).collect();
        assert_eq!(lines, [2, 4, 5]);
    }

    #[test]
    fn declaring_the_voltage_ends_with_the_bus() {
        let script = "bus i2c\nvoltage 5\nbus gpio\nset 1 high";
        let errors = parse(script).expect_err("another bus is another circuit");
        assert_eq!(errors[0].line, 4);
    }
}
