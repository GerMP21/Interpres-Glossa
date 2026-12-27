// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The same operation as a command of the terminal and as a line of a script, to
//! learn them and to repeat it.

use std::fmt::Write as _;

use interpres_decoders::{
    current_loop::Loop,
    modbus::{DIRECT_UNIT, ReadFunction, ReadRequest},
    profiles::{Profile, Settings},
};

use interpres_client::{
    I2cMessage, I2cReadRequest, I2cTransferRequest, RS232_MV, RS485_MV, SpiTransferRequest,
    UartSettings,
};

use crate::LoopInput;

const PROGRAM: &str = "interpres-cli";

/// Quotes a word for a shell if it needs it. The name of a bus has the serial number
/// of the bridge, which can be anything.
#[must_use]
pub fn quote(word: &str) -> String {
    let safe = |c: char| c.is_ascii_alphanumeric() || "/._-:=,+@%".contains(c);
    if !word.is_empty() && word.chars().all(safe) {
        return word.into();
    }
    format!("'{}'", word.replace('\'', r"'\''"))
}

fn voltage(millivolts: u32) -> String {
    match millivolts {
        RS232_MV => "rs232".into(),
        RS485_MV => "rs485".into(),
        millivolts => (f64::from(millivolts) / 1000.0).to_string(),
    }
}

/// An I2C read.
#[must_use]
pub fn i2c_read(bus: &str, request: &I2cReadRequest) -> String {
    let mut command = format!(
        "{PROGRAM} i2c read {} 0x{:02x}",
        quote(bus),
        request.address
    );
    match request.register_bytes {
        0 => {}
        1 => _ = write!(command, " -r 0x{:02x}", request.register),
        _ => _ = write!(command, " -r 0x{:04x} --wide", request.register),
    }
    if request.length != 1 {
        let _ = write!(command, " -n {}", request.length);
    }
    command
}

/// The values of a known chip, with the voltage of the circuit if it needs a write.
#[must_use]
pub fn i2c_profile(
    bus: &str,
    address: u8,
    profile: &Profile,
    settings: &Settings,
    voltage_mv: Option<u32>,
) -> String {
    let mut command = format!(
        "{PROGRAM} i2c profile {} 0x{address:02x} {}",
        quote(bus),
        profile.name
    );
    for (setting, value) in settings.iter() {
        let _ = write!(command, " --set {}={value}", setting.name);
    }
    if let Some(millivolts) = voltage_mv {
        let _ = write!(command, " --voltage {}", voltage(millivolts));
    }
    command
}

/// Measures a loop of 4 to 20 mA once, with the voltage of the circuit if it needs a
/// write.
#[must_use]
pub fn loop_read(bus: &str, input: LoopInput, settings: &Loop, voltage_mv: Option<u32>) -> String {
    let mut command = format!(
        "{PROGRAM} loop read {} {input} --resistor {}",
        quote(bus),
        settings.resistor_ohm
    );
    if let Some(tolerance) = settings.tolerance_percent {
        let _ = write!(command, " --tolerance {tolerance}");
    }
    if let Some(span) = &settings.span {
        let range = format!("{}..{} {}", span.at_4_ma, span.at_20_ma, span.unit);
        let _ = write!(command, " --range {}", quote(range.trim_end()));
    }
    if let Some(millivolts) = voltage_mv.filter(|_| input.scale_volts().is_some()) {
        let _ = write!(command, " --voltage {}", voltage(millivolts));
    }
    command
}

/// The line of a script for the values of a known chip.
#[must_use]
pub fn i2c_chip_line(address: u8, profile: &Profile, settings: &Settings) -> String {
    let mut line = format!("chip 0x{address:02x} {}", profile.name);
    for (setting, value) in settings.iter() {
        let _ = write!(line, " {}={value}", setting.name);
    }
    line
}

/// An I2C write of one message, with the voltage of the circuit if it is known.
#[must_use]
pub fn i2c_write(bus: &str, request: &I2cTransferRequest, voltage_mv: Option<u32>) -> String {
    let mut command = format!(
        "{PROGRAM} i2c write {} 0x{:02x}",
        quote(bus),
        request.address
    );
    for byte in request.messages.iter().flat_map(|message| &message.data) {
        let _ = write!(command, " 0x{byte:02x}");
    }
    // Without it, the command asks for it.
    if let Some(millivolts) = voltage_mv {
        let _ = write!(command, " --voltage {}", voltage(millivolts));
    }
    if request.memory_confirmed {
        command += " --memory";
    }
    command
}

/// An SPI transfer. Its last `read` bytes only make the clock work.
#[must_use]
pub fn spi_transfer(
    bus: &str,
    request: &SpiTransferRequest,
    read: usize,
    voltage_mv: Option<u32>,
) -> String {
    let mut command = format!("{PROGRAM} spi transfer {}", quote(bus));
    for byte in &request.data[..request.data.len() - read] {
        let _ = write!(command, " 0x{byte:02x}");
    }
    if read > 0 {
        let _ = write!(command, " --read {read}");
    }
    if request.mode != 0 {
        let _ = write!(command, " --mode {}", request.mode);
    }
    if request.clock_hz != 0 {
        let _ = write!(command, " --clock {}", request.clock_hz);
    }
    if request.cs_high {
        command += " --cs-high";
    }
    if request.signals_checked {
        command += " --signals-checked";
    }
    // Without it, the command asks for it.
    if let Some(millivolts) = voltage_mv {
        let _ = write!(command, " --voltage {}", voltage(millivolts));
    }
    command
}

/// What a Modbus request reads, as the commands write it.
fn registers(request: &ReadRequest) -> String {
    let table = match request.function() {
        ReadFunction::Coils => "coils",
        ReadFunction::DiscreteInputs => "discrete",
        ReadFunction::HoldingRegisters => "holding",
        ReadFunction::InputRegisters => "input",
    };
    let mut text = format!("{table} {}", request.start());
    if request.count() != 1 {
        let _ = write!(text, " {}", request.count());
    }
    text
}

/// A Modbus read over the network. The device of the request is not used.
#[must_use]
pub fn modbus_tcp_read(address: &str, unit: u8, request: &ReadRequest) -> String {
    let (address, registers) = (quote(address), registers(request));
    let mut command = format!("{PROGRAM} modbus tcp read {address} {registers}");
    if unit != DIRECT_UNIT {
        let _ = write!(command, " --unit {unit}");
    }
    command
}

/// A Modbus read.
#[must_use]
pub fn modbus_read(
    bus: &str,
    settings: &UartSettings,
    request: &ReadRequest,
    voltage_mv: Option<u32>,
) -> String {
    let mut command = format!(
        "{PROGRAM} modbus read {} {}",
        quote(bus),
        registers(request)
    );
    let _ = write!(
        command,
        " --device {} --baud {}",
        request.device(),
        settings.baud
    );
    let format = settings.format();
    if format != "8N1" {
        let _ = write!(command, " --format {format}");
    }
    if let Some(millivolts) = voltage_mv {
        let _ = write!(command, " --voltage {}", voltage(millivolts));
    }
    command
}

/// The line of a script for an I2C read.
#[must_use]
pub fn i2c_read_line(request: &I2cReadRequest) -> String {
    let register = match request.register_bytes {
        0 => String::new(),
        1 => format!(" 0x{:02x}", request.register),
        _ => format!(" reg16:0x{:04x}", request.register),
    };
    format!("[0x{:02x}{register} r:{}]", request.address, request.length)
}

/// The line of a script for an I2C transfer.
#[must_use]
pub fn i2c_transfer_line(request: &I2cTransferRequest) -> String {
    let mut line = String::new();
    if request.memory_confirmed {
        line += "memory ";
    }
    let _ = write!(line, "[0x{:02x}", request.address);
    for I2cMessage {
        data, read_length, ..
    } in &request.messages
    {
        for byte in data {
            let _ = write!(line, " 0x{byte:02x}");
        }
        if *read_length > 0 {
            let _ = write!(line, " r:{read_length}");
        }
    }
    line + "]"
}

#[cfg(test)]
mod tests {
    use crate::commands::{Command, parse};

    use super::*;

    #[test]
    fn names_cannot_become_commands() {
        assert_eq!(quote("mcp2221-0001/i2c"), "mcp2221-0001/i2c");
        for word in ["a b", "$(reboot)", "a;b", "`x`", "", "it's", "é"] {
            let output = std::process::Command::new("sh")
                .arg("-c")
                .arg(format!("printf %s {}", quote(word)))
                .output()
                .expect("there is a shell");
            assert_eq!(String::from_utf8_lossy(&output.stdout), word);
        }
    }

    #[test]
    fn a_transfer_has_only_what_is_not_usual() {
        let mut request = SpiTransferRequest {
            data: vec![0x9f, 0xff, 0xff, 0xff],
            mode: 0,
            clock_hz: 0,
            cs_high: false,
            signals_checked: false,
        };
        let command = spi_transfer("a/spi", &request, 3, None);
        assert_eq!(command, "interpres-cli spi transfer a/spi 0x9f --read 3");
        request = SpiTransferRequest {
            mode: 3,
            clock_hz: 100_000,
            cs_high: true,
            signals_checked: true,
            ..request
        };
        let command = spi_transfer("a/spi", &request, 0, Some(3300));
        assert!(command.ends_with(
            " 0xff 0xff --mode 3 --clock 100000 --cs-high --signals-checked --voltage 3.3"
        ));
    }

    #[test]
    fn lines_say_the_same_operation() {
        for (register, register_bytes) in [(0, 0), (0xd0, 1), (0x0010, 2)] {
            let request = I2cReadRequest {
                address: 0x50,
                register,
                register_bytes,
                length: 8,
                clock_hz: 0,
            };
            let line = i2c_read_line(&request);
            let Ok(Command::Transfer { transfer, .. }) = parse(&line, Some("i2c")) else {
                panic!("{line}");
            };
            assert!(transfer.only_reads(), "{line}");
            assert_eq!(transfer.written.len(), usize::from(register_bytes));
        }
        let request = I2cTransferRequest {
            address: 0x50,
            messages: vec![I2cMessage::write(vec![0, 0x10]), I2cMessage::read(2)],
            clock_hz: 0,
            memory_confirmed: true,
        };
        assert_eq!(i2c_transfer_line(&request), "memory [0x50 0x00 0x10 r:2]");
        for profile in interpres_decoders::profiles::PROFILES {
            let settings = profile.settings(&[]).expect("the usual ones");
            let line = i2c_chip_line(0x44, profile, &settings);
            let Ok(Command::Chip(chip)) = parse(&line, Some("i2c")) else {
                panic!("{line} is a chip");
            };
            assert_eq!((chip.address, chip.name), (0x44, profile.name));
        }
    }
}
