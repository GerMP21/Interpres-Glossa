// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The short syntax for bus transfers, such as `[0x50 0x00 r:8]`.
//!
//! A line is parsed completely before anything is done with it.

use std::fmt;

/// Highest 7-bit address.
const MAX_ADDRESS: u32 = 0x7f;

/// An I2C transfer: a write, a read, or a write followed by a read.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct I2cTransfer {
    pub address: u8,
    pub written: Vec<u8>,
    /// Bytes to read after writing, or 0.
    pub read_length: u32,
    /// Whether the bytes are the number of a 16-bit register, as `reg16:` says.
    pub wide_register: bool,
}

impl I2cTransfer {
    /// Whether it can only select a register and read.
    ///
    /// Two bytes before a read may be a 16-bit register, but a chip with 8-bit
    /// registers would store the second one, so they count as a write unless
    /// `reg16:` declares them.
    #[must_use]
    pub fn only_reads(&self) -> bool {
        self.read_length > 0 && (self.written.len() <= 1 || self.wide_register)
    }
}

/// An SPI transfer: bytes to send, and then more that only serve to read.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SpiTransfer {
    pub written: Vec<u8>,
    /// Bytes to read after writing, or 0.
    pub read_length: u32,
}

impl SpiTransfer {
    /// Everything that is sent. While it reads, it sends 0xff, as the Bus Pirate does.
    #[must_use]
    pub fn data(&self) -> Vec<u8> {
        let mut data = self.written.clone();
        data.resize(data.len() + self.read_length as usize, 0xff);
        data
    }
}

/// Longest read of a line. Bridges accept much less.
const MAX_SPI_READ: u32 = 65_536;

/// What is wrong in a line, and where.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SyntaxError {
    /// Characters before the error.
    pub position: usize,
    pub message: String,
}

impl SyntaxError {
    pub(crate) fn new(position: usize, message: impl Into<String>) -> Self {
        Self {
            position,
            message: message.into(),
        }
    }
}

impl fmt::Display for SyntaxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} (column {})", self.message, self.position + 1)
    }
}

impl std::error::Error for SyntaxError {}

/// Parses an I2C transfer. The first number is a 7-bit address.
///
/// # Errors
///
/// Fails with the position of the first thing that is not valid.
pub fn i2c(line: &str) -> Result<I2cTransfer, SyntaxError> {
    let end = line.trim_end().chars().count();
    let mut words = words(line).into_iter();
    match words.next() {
        Some((_, word)) if word == "[" => {}
        Some((position, _)) => {
            return Err(SyntaxError::new(position, "A transfer starts with `[`"));
        }
        None => return Err(SyntaxError::new(0, "The line is empty")),
    }
    let mut address = None;
    let mut written = Vec::new();
    let mut read_length = 0;
    let mut wide_register = false;
    let mut wide_position = 0;
    let mut closed = false;
    for (position, word) in words.by_ref() {
        if word == "]" {
            closed = true;
            break;
        }
        if word == "[" {
            let message = "Only one `[` is allowed. A read after a write restarts by itself";
            return Err(SyntaxError::new(position, message));
        }
        let Some(address) = address else {
            address = Some(parse_address(position, &word)?);
            continue;
        };
        if read_length > 0 {
            let message = "Nothing can follow a read except `]`";
            return Err(SyntaxError::new(position, message));
        }
        if let Some(register) = word.strip_prefix("reg16:") {
            if !written.is_empty() {
                let message = "`reg16:` goes right after the address";
                return Err(SyntaxError::new(position, message));
            }
            let number = parse_number(position + 6, register)?;
            let number = u16::try_from(number).map_err(|_| {
                let message = format!("`{register}` does not fit in 16 bits");
                SyntaxError::new(position + 6, message)
            })?;
            written.extend(number.to_be_bytes());
            (wide_register, wide_position) = (true, position);
            continue;
        }
        if let Some(count) = word.strip_prefix('r') {
            read_length = parse_count(position, count)?;
            continue;
        }
        if wide_register {
            let message = "Only `r:N` can follow `reg16:`. To write, give each byte";
            return Err(SyntaxError::new(position, message));
        }
        let byte = parse_number(position, &word)?;
        let byte = u8::try_from(byte).map_err(|_| {
            let message = format!("`{word}` does not fit in a byte sent to 0x{address:02x}");
            SyntaxError::new(position, message)
        })?;
        written.push(byte);
    }
    if !closed {
        return Err(SyntaxError::new(end, "`]` is missing"));
    }
    if let Some((position, _)) = words.next() {
        let message = "Nothing can follow `]`. Write one transfer per line";
        return Err(SyntaxError::new(position, message));
    }
    let last = end.saturating_sub(1);
    let address = address.ok_or_else(|| SyntaxError::new(last, "The address is missing"))?;
    if written.is_empty() && read_length == 0 {
        let message = "Add bytes to write, or `r:N` to read N bytes";
        return Err(SyntaxError::new(last, message));
    }
    if wide_register && read_length == 0 {
        let message = "`reg16:` needs `r:N` after it";
        return Err(SyntaxError::new(wide_position, message));
    }
    Ok(I2cTransfer {
        address,
        written,
        read_length,
        wide_register,
    })
}

/// Parses an SPI transfer, which has no address.
///
/// # Errors
///
/// Fails with the position of the first thing that is not valid.
pub fn spi(line: &str) -> Result<SpiTransfer, SyntaxError> {
    let end = line.trim_end().chars().count();
    let fail = |position, message: &str| Err(SyntaxError::new(position, message));
    let mut words = words(line).into_iter();
    match words.next() {
        Some((_, word)) if word == "[" => {}
        Some((position, _)) => return fail(position, "A transfer starts with `[`"),
        None => return fail(0, "The line is empty"),
    }
    let mut written = Vec::new();
    let mut read_length = 0;
    loop {
        let Some((position, word)) = words.next() else {
            return fail(end, "`]` is missing");
        };
        match word.as_str() {
            "]" => break,
            "[" => return fail(position, "Only one `[` is allowed"),
            _ if read_length > 0 => return fail(position, "Nothing can follow a read except `]`"),
            _ => {}
        }
        if let Some(count) = word.strip_prefix('r') {
            read_length = parse_count(position, count)?;
            if read_length > MAX_SPI_READ {
                return fail(position, "No bridge can read so many bytes at once");
            }
            continue;
        }
        let byte = parse_number(position, &word)?;
        written.push(
            u8::try_from(byte).map_err(|_| {
                SyntaxError::new(position, format!("`{word}` does not fit in a byte"))
            })?,
        );
    }
    if let Some((position, _)) = words.next() {
        return fail(
            position,
            "Nothing can follow `]`. Write one transfer per line",
        );
    }
    if written.is_empty() && read_length == 0 {
        let message = "Add bytes to send, or `r:N` to read N bytes";
        return fail(end.saturating_sub(1), message);
    }
    Ok(SpiTransfer {
        written,
        read_length,
    })
}

/// Splits a line in words with their positions. Brackets are always words.
fn words(line: &str) -> Vec<(usize, String)> {
    let mut words: Vec<(usize, String)> = Vec::new();
    let mut open = false;
    for (position, character) in line.chars().enumerate() {
        if character.is_whitespace() {
            open = false;
        } else if matches!(character, '[' | ']') {
            words.push((position, character.into()));
            open = false;
        } else if let Some((_, word)) = words.last_mut().filter(|_| open) {
            word.push(character);
        } else {
            words.push((position, character.into()));
            open = true;
        }
    }
    words
}

pub(crate) fn parse_address(position: usize, word: &str) -> Result<u8, SyntaxError> {
    let value = parse_number(position, word)?;
    if value <= MAX_ADDRESS
        && let Ok(address) = u8::try_from(value)
    {
        return Ok(address);
    }
    let mut message = format!("`{word}` is not a 7-bit address, which goes up to 0x7f");
    if value <= 0xff {
        message += &format!(
            ". If it is an 8-bit address, its 7-bit equivalent is 0x{:02x}",
            value >> 1
        );
    }
    Err(SyntaxError::new(position, message))
}

fn parse_count(position: usize, text: &str) -> Result<u32, SyntaxError> {
    if text.is_empty() {
        return Ok(1);
    }
    let Some(count) = text.strip_prefix(':') else {
        let message = "A read is written `r:N`, where N is the number of bytes";
        return Err(SyntaxError::new(position, message));
    };
    match parse_number(position + 2, count)? {
        0 => Err(SyntaxError::new(position + 2, "Read at least one byte")),
        count => Ok(count),
    }
}

/// Accepts decimal, hexadecimal with `0x` and binary with `0b`.
pub(crate) fn parse_number(position: usize, word: &str) -> Result<u32, SyntaxError> {
    let lower = word.to_ascii_lowercase();
    let (digits, radix) = if let Some(digits) = lower.strip_prefix("0x") {
        (digits, 16)
    } else if let Some(digits) = lower.strip_prefix("0b") {
        (digits, 2)
    } else {
        (lower.as_str(), 10)
    };
    if digits.is_empty() || !digits.chars().all(|digit| digit.is_digit(radix)) {
        let message = format!("`{word}` is not a number such as 0x1f, 31 or 0b11111");
        return Err(SyntaxError::new(position, message));
    }
    u32::from_str_radix(digits, radix)
        .map_err(|_| SyntaxError::new(position, format!("`{word}` is too large")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn transfer(address: u8, written: &[u8], read_length: u32) -> I2cTransfer {
        I2cTransfer {
            address,
            written: written.to_vec(),
            read_length,
            wide_register: false,
        }
    }

    #[test]
    fn valid_transfers() {
        for (line, expected) in [
            ("[0x50 0x00 r:8]", transfer(0x50, &[0], 8)),
            ("  [ 80 0b101 0XfF ]  ", transfer(0x50, &[5, 0xff], 0)),
            ("[0x76 r]", transfer(0x76, &[], 1)),
            ("[0x7f r:0x10]", transfer(0x7f, &[], 16)),
        ] {
            assert_eq!(i2c(line), Ok(expected), "{line}");
        }
        let wide = i2c("[0x50 reg16:0x10 r:8]").expect("it is valid");
        assert_eq!((&wide.written[..], wide.read_length), (&[0, 0x10][..], 8));
        assert!(wide.only_reads());
        assert!(!i2c("[0x50 0 0x10 r:8]").expect("it is valid").only_reads());
        for (line, position) in [
            ("[0x50 reg16:0x10]", 6),
            ("[0x50 reg16:0x10 1 r:8]", 17),
            ("[0x50 1 reg16:0x10 r:8]", 8),
            ("[0x50 reg16:0x10000 r:8]", 12),
            ("[0x50 reg16: r:8]", 12),
        ] {
            let error = i2c(line).expect_err(line);
            assert_eq!(error.position, position, "{line}: {error}");
        }
    }

    #[test]
    fn spi_transfers_have_no_address() {
        let transfer = spi("[0x9f r:3]").expect("it is valid");
        assert_eq!(transfer.data(), [0x9f, 0xff, 0xff, 0xff]);
        let transfer = spi(" [ 0xff 1 0b10 ] ").expect("it is valid");
        assert_eq!(
            (transfer.data(), transfer.read_length),
            (vec![0xff, 1, 2], 0)
        );
        for (line, position, message) in [
            ("", 0, "empty"),
            ("0x9f", 0, "starts with"),
            ("[]", 1, "Add bytes"),
            ("[0x9f r:3", 9, "`]` is missing"),
            ("[0x9f r:3 0]", 10, "can follow a read"),
            ("[0x100]", 1, "does not fit"),
            ("[1 [2]", 3, "Only one `[`"),
            ("[1] [2]", 4, "one transfer per line"),
            ("[r:99999]", 1, "so many bytes"),
        ] {
            let error = spi(line).expect_err(line);
            assert_eq!(error.position, position, "{line}: {error}");
            assert!(error.message.contains(message), "{line}: {error}");
        }
    }

    #[test]
    fn only_a_register_and_a_read_count_as_reading() {
        for (line, reads) in [
            ("[0x50 r:1]", true),
            ("[0x50 0x00 r:8]", true),
            ("[0x50 0x00]", false),
            ("[0x76 0xf4 0x27 r:1]", false),
        ] {
            assert_eq!(i2c(line).expect("it is valid").only_reads(), reads);
        }
    }

    #[test]
    fn errors_point_to_their_cause() {
        for (line, position, message) in [
            ("", 0, "empty"),
            ("0x50 r:1]", 0, "starts with"),
            ("[0x50 0x00", 10, "`]` is missing"),
            ("[0x50 0x00  ", 10, "`]` is missing"),
            ("[]", 1, "address is missing"),
            ("[0x50]", 5, "Add bytes"),
            ("[r:1]", 1, "not a number"),
            ("[0x50 256]", 6, "does not fit"),
            ("[0x50 0xg0]", 6, "not a number"),
            ("[0x50 +1]", 6, "not a number"),
            ("[0x50 r:0]", 8, "at least one"),
            ("[0x50 r8]", 6, "written `r:N`"),
            ("[0x50 r:99999999999]", 8, "too large"),
            ("[0x50 r:1 0x00]", 10, "can follow a read"),
            ("[0x50 0 [0x50 r:1]", 8, "Only one `[`"),
            ("[0x50 r:1] [0x51 r:1]", 11, "one transfer per line"),
            ("[ñ r:1]", 1, "not a number"),
        ] {
            let error = i2c(line).expect_err(line);
            assert_eq!(error.position, position, "{line}: {error}");
            assert!(error.message.contains(message), "{line}: {error}");
        }
    }

    #[test]
    fn an_8_bit_address_is_explained_and_not_converted() {
        let error = i2c("[0xA0 r:1]").expect_err("it is out of range");
        assert_eq!(error.position, 1);
        assert!(error.message.contains("7-bit equivalent is 0x50"));
        let error = i2c("[0x1000 r:1]").expect_err("it is out of range");
        assert!(!error.message.contains("equivalent"));
    }

    /// Every row of the tables in the guide that starts with a transfer.
    #[test]
    fn the_guide_is_true() {
        let guide = include_str!("../../../docs/cli-syntax.md");
        let (general, spi_section) = guide.split_once("\n## SPI\n").expect("it has SPI");
        let (spi_section, _) = spi_section.split_once("\n## ").expect("more follows");
        let rows = |text: &'static str| text.lines().filter(|line| line.starts_with("| `["));
        let (mut valid, mut invalid) = (0, 0);
        for row in rows(general) {
            let cells: Vec<&str> = row.split('|').map(str::trim).collect();
            let line = cells[1].trim_matches('`');
            if cells[2].contains("(column") {
                assert_eq!(i2c(line).expect_err(line).to_string(), cells[2]);
                invalid += 1;
            } else if line != "[" {
                i2c(line).expect(line);
                valid += 1;
            }
        }
        for row in rows(spi_section) {
            let line = row.split('`').nth(1).expect("it has an example");
            spi(line).expect(line);
            valid += 1;
        }
        assert_eq!((valid, invalid), (6, 3));
    }

    #[test]
    fn random_lines_never_crash_it() {
        let pieces = [
            "[",
            "]",
            " ",
            "0x",
            "0x50",
            "r",
            "r:",
            ":",
            "8",
            "ñ",
            "€",
            "0b",
            "\t",
            "-",
            "99999999999",
        ];
        // A small generator with a fixed seed, so a failure can be repeated.
        let mut state = 0x2545_f491_u32;
        let mut next = |limit: usize| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state as usize % limit
        };
        for _ in 0..50_000 {
            let line: String = (0..next(12)).map(|_| pieces[next(pieces.len())]).collect();
            match i2c(&line) {
                Ok(transfer) => assert!(transfer.address <= 0x7f, "{line}"),
                Err(error) => assert!(error.position <= line.chars().count(), "{line}"),
            }
            if let Err(error) = spi(&line) {
                assert!(error.position <= line.chars().count(), "{line}");
            }
        }
    }
}
