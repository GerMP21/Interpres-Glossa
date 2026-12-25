// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Flash memories with an SPI bus: which one it is, how large, and how to read it.
//!
//! Only commands that read are here. There is none that erases or programs.
//!
//! ```
//! use interpres_decoders::flash::{self, ReadCommand};
//!
//! let chip = flash::chip([0xef, 0x40, 0x18]).expect("it is known");
//! assert_eq!(chip.capacity, 16 << 20);
//! let command = ReadCommand::choose(chip.capacity, flash::Addressing::Three, false);
//! assert_eq!(command.expect("it has one").frame(0x01_0203), [0x03, 1, 2, 3]);
//! ```

use alloc::vec::Vec;

/// Asks for the manufacturer, the type and the capacity code.
pub const READ_ID: u8 = 0x9f;
/// Asks for the status. Its lowest bit is set while the memory erases or programs.
pub const READ_STATUS: u8 = 0x05;
/// Asks for the parameters that the memory says about itself.
pub const READ_SFDP: u8 = 0x5a;
const READ: u8 = 0x03;
const READ_FOUR_BYTES: u8 = 0x13;

/// What a command with an address of 3 bytes can reach.
pub const THREE_BYTE_LIMIT: u64 = 1 << 24;

/// Whether these bytes are only what a line without a chip gives.
#[must_use]
pub fn is_silence(bytes: &[u8]) -> bool {
    [0x00, 0xff]
        .iter()
        .any(|idle| bytes.iter().all(|byte| byte == idle))
}

/// Who has a manufacturer code, if its datasheet is in `SOURCES.md`.
#[must_use]
pub fn manufacturer(code: u8) -> Option<&'static str> {
    match code {
        0xbf => Some("Microchip (SST)"),
        0xef => Some("Winbond"),
        _ => None,
    }
}

/// A memory whose datasheet was read.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Chip {
    /// Its part number.
    pub name: &'static str,
    /// In bytes.
    pub capacity: u64,
    /// Whether it has the command that reads with an address of 4 bytes.
    pub four_byte_read: bool,
}

/// Finds a memory by the three bytes of its identity.
#[must_use]
pub fn chip(identity: [u8; 3]) -> Option<Chip> {
    let (name, megabytes, four_byte_read) = match identity {
        [0xbf, 0x26, 0x43] => ("SST26VF064B", 8, false),
        [0xef, 0x40, 0x18] => ("W25Q128JV-IN/IQ/JQ", 16, false),
        [0xef, 0x70, 0x18] => ("W25Q128JV-IM/JM", 16, false),
        [0xef, 0x40, 0x19] => ("W25Q256JV-IQ/JQ", 32, true),
        [0xef, 0x70, 0x19] => ("W25Q256JV-IM/JM", 32, true),
        _ => return None,
    };
    Some(Chip {
        name,
        capacity: megabytes << 20,
        four_byte_read,
    })
}

/// How many bytes of address the normal commands of a memory take.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Addressing {
    /// Also the ones that can change to 4 and start with 3.
    #[default]
    Three,
    /// Always 4.
    Four,
}

/// What a memory says about itself.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Parameters {
    /// In bytes, if it says it in a form that is known here.
    pub capacity: Option<u64>,
    /// Bytes of the addresses.
    pub addressing: Addressing,
    /// Whether it has the command that reads with an address of 4 bytes.
    pub four_byte_read: bool,
}

/// The result of asking for the parameters.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Sfdp {
    /// It does not have them.
    Missing,
    /// They are not valid, for this reason.
    Damaged(&'static str),
    /// They are valid.
    Found(Parameters),
}

/// The bytes to send to read parameters from an address. The answer starts after them.
#[must_use]
pub fn sfdp_command(address: u32) -> [u8; 5] {
    let [_, high, middle, low] = address.to_be_bytes();
    [READ_SFDP, high, middle, low, 0xff]
}

fn word(bytes: &[u8], index: usize) -> u32 {
    let at = |offset: usize| bytes.get(index * 4 + offset).copied().unwrap_or(0xff);
    u32::from_le_bytes([at(0), at(1), at(2), at(3)])
}

/// Where a table of parameters is.
struct Table {
    /// Most significant byte first.
    id: u16,
    major: u8,
    minor: u8,
    words: u8,
    address: u32,
}

impl Table {
    fn parse(header: &[u8]) -> Self {
        let (first, second) = (word(header, 0), word(header, 1));
        let [id_low, minor, major, words] = first.to_le_bytes();
        Self {
            id: u16::from_be_bytes([second.to_le_bytes()[3], id_low]),
            major,
            minor,
            words,
            address: second & 0x00ff_ffff,
        }
    }
}

const BASIC: u16 = 0xff00;
const FOUR_BYTE_COMMANDS: u16 = 0xff84;
/// Words of the basic table in the first version of the standard.
const BASIC_WORDS: u8 = 9;

/// Reads the parameters with `read`, which receives an address and a length.
///
/// # Errors
///
/// Only the ones of `read`. What the memory answers is never an error.
pub fn sfdp<E>(mut read: impl FnMut(u32, usize) -> Result<Vec<u8>, E>) -> Result<Sfdp, E> {
    let header = read(0, 8)?;
    if !header.starts_with(b"SFDP") {
        return Ok(Sfdp::Missing);
    }
    let [_, major, last_table, _] = word(&header, 1).to_le_bytes();
    if major != 1 {
        return Ok(Sfdp::Damaged("its version is not known"));
    }
    let mut basic: Option<Table> = None;
    let mut four_byte_commands: Option<Table> = None;
    for index in 0..=u32::from(last_table) {
        let table = Table::parse(&read(8 + index * 8, 8)?);
        let place = match table.id {
            BASIC => &mut basic,
            FOUR_BYTE_COMMANDS => &mut four_byte_commands,
            _ => continue,
        };
        // There can be one for each revision, and the newest says the most.
        if table.major == 1 && place.as_ref().is_none_or(|old| old.minor < table.minor) {
            *place = Some(table);
        }
    }
    let Some(basic) = basic.filter(|table| table.words >= BASIC_WORDS) else {
        return Ok(Sfdp::Damaged("it has no basic table"));
    };
    let content = read(basic.address, 8)?;
    if is_silence(&content) {
        return Ok(Sfdp::Damaged("its basic table is empty"));
    }
    let addressing = match word(&content, 0) >> 17 & 0b11 {
        0b00 | 0b01 => Addressing::Three,
        0b10 => Addressing::Four,
        _ => return Ok(Sfdp::Damaged("its addresses have a reserved length")),
    };
    let density = word(&content, 1);
    let capacity = if density >> 31 == 0 {
        // The number of its last bit.
        let bits = u64::from(density) + 1;
        if bits % 8 != 0 {
            return Ok(Sfdp::Damaged("its capacity is not a number of bytes"));
        }
        Some(bits / 8)
    } else {
        // Another form, for more than 256 MB. No document here defines it.
        None
    };
    let four_byte_read = match four_byte_commands.filter(|table| table.words >= 1) {
        Some(table) => {
            let content = read(table.address, 4)?;
            !is_silence(&content) && word(&content, 0) & 1 == 1
        }
        None => false,
    };
    Ok(Sfdp::Found(Parameters {
        capacity,
        addressing,
        four_byte_read,
    }))
}

/// A command that reads the content, and never changes the mode of the memory.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReadCommand {
    /// The normal one, with an address of 3 bytes.
    ThreeBytes,
    /// The one that takes 4 bytes in any mode.
    FourBytes,
    /// The normal one, in a memory that only knows addresses of 4 bytes.
    OnlyFourBytes,
}

impl ReadCommand {
    /// The one that reaches the whole memory, if there is any.
    #[must_use]
    pub fn choose(capacity: u64, addressing: Addressing, four_byte_read: bool) -> Option<Self> {
        match addressing {
            Addressing::Three if capacity <= THREE_BYTE_LIMIT => Some(Self::ThreeBytes),
            _ if capacity > 1 << 32 => None,
            _ if four_byte_read => Some(Self::FourBytes),
            Addressing::Four => Some(Self::OnlyFourBytes),
            Addressing::Three => None,
        }
    }

    /// The first byte that is sent.
    #[must_use]
    pub fn code(self) -> u8 {
        match self {
            Self::ThreeBytes | Self::OnlyFourBytes => READ,
            Self::FourBytes => READ_FOUR_BYTES,
        }
    }

    /// The bytes to send to read from an address. The answer starts after them.
    #[must_use]
    pub fn frame(self, address: u32) -> Vec<u8> {
        let address = address.to_be_bytes();
        let address = match self {
            Self::ThreeBytes => &address[1..],
            Self::FourBytes | Self::OnlyFourBytes => &address[..],
        };
        [&[self.code()], address].concat()
    }
}

#[cfg(test)]
mod tests {
    use std::convert::Infallible;

    use super::*;

    /// Parameters like the ones in the datasheet of the MC25VF128.
    fn sample(density: u32, first: u32, four_byte_read: Option<bool>) -> Vec<u8> {
        let mut data = b"SFDP\x06\x01\x00\xff".to_vec();
        data[6] = u8::from(four_byte_read.is_some());
        data.extend([0x00, 0x06, 0x01, 0x10, 0x30, 0, 0, 0xff]);
        data.extend([0x84, 0x00, 0x01, 0x02, 0xc0, 0, 0, 0xff]);
        data.resize(0x30, 0xff);
        data.extend(first.to_le_bytes());
        data.extend(density.to_le_bytes());
        data.resize(0xc0, 0xff);
        data.extend([u8::from(four_byte_read == Some(true)), 0, 0xf0, 0xff]);
        data
    }

    fn parse(data: &[u8]) -> Sfdp {
        let read = |address: u32, length: usize| {
            let start = address as usize;
            let byte = |at: usize| data.get(at).copied().unwrap_or(0xff);
            Ok::<_, Infallible>((start..start + length).map(byte).collect())
        };
        let Ok(result) = sfdp(read);
        result
    }

    const THREE: u32 = 0xfff9_20e5;

    #[test]
    fn the_parameters_give_capacity_and_commands() {
        let found = parse(&sample(0x07ff_ffff, THREE, None));
        let expected = Parameters {
            capacity: Some(16 << 20),
            ..Parameters::default()
        };
        assert_eq!(found, Sfdp::Found(expected));
        let Sfdp::Found(large) = parse(&sample(0x0fff_ffff, THREE | 1 << 17, Some(true))) else {
            panic!("it is valid");
        };
        assert_eq!(large.capacity, Some(32 << 20));
        assert_eq!(large.addressing, Addressing::Three);
        assert!(large.four_byte_read);
        let Sfdp::Found(four) = parse(&sample(0x0fff_ffff, THREE | 1 << 18, Some(false))) else {
            panic!("it is valid");
        };
        assert_eq!(four.addressing, Addressing::Four);
        assert!(!four.four_byte_read);
        // A form of capacity that is not known here is not guessed.
        let other = parse(&sample(0x8000_0020, THREE, None));
        assert!(matches!(other, Sfdp::Found(p) if p.capacity.is_none()));
    }

    #[test]
    fn missing_and_damaged_parameters_are_told_apart() {
        for nothing in [&[][..], &[0; 256], b"SFD"] {
            assert_eq!(parse(nothing), Sfdp::Missing);
        }
        let good = sample(0x07ff_ffff, THREE, None);
        let damaged = |change: &dyn Fn(&mut Vec<u8>)| {
            let mut data = good.clone();
            change(&mut data);
            assert!(matches!(parse(&data), Sfdp::Damaged(_)), "{data:02x?}");
        };
        damaged(&|data| data[5] = 2);
        damaged(&|data| data.truncate(8));
        damaged(&|data| data.truncate(0x30));
        damaged(&|data| data[11] = 1);
        damaged(&|data| data[0x34] = 0xfe);
        damaged(&|data| data[0x32] = 0xff);
        // Nothing that a memory answers can stop the program.
        for index in 0..good.len() {
            for value in [0x00, 0x7f, 0xff] {
                let mut data = good.clone();
                data[index] = value;
                parse(&data);
            }
        }
    }

    #[test]
    fn a_failure_of_the_bus_is_not_an_answer() {
        assert_eq!(sfdp(|_, _| Err("unplugged")), Err("unplugged"));
    }

    #[test]
    fn known_unknown_and_silent_are_different() {
        assert!(is_silence(&[0xff; 3]) && is_silence(&[0; 3]));
        assert!(!is_silence(&[0xff, 0, 0]));
        assert_eq!(manufacturer(0xef), Some("Winbond"));
        assert_eq!(manufacturer(0x01), None);
        let large = chip([0xef, 0x40, 0x19]).expect("it is known");
        assert_eq!((large.capacity, large.four_byte_read), (32 << 20, true));
        // The third byte is not a capacity in every memory.
        assert_eq!(chip([0xbf, 0x26, 0x43]).map(|c| c.capacity), Some(8 << 20));
        assert_eq!(chip([0xef, 0x40, 0x77]), None);
    }

    #[test]
    fn the_command_reaches_the_whole_memory() {
        use Addressing::{Four, Three};
        let choose = ReadCommand::choose;
        let small = choose(THREE_BYTE_LIMIT, Three, true).expect("it fits");
        assert_eq!(small.frame(0x12_3456), [0x03, 0x12, 0x34, 0x56]);
        let large = choose(THREE_BYTE_LIMIT + 1, Three, true).expect("it is announced");
        assert_eq!(large.frame(0x0112_3456), [0x13, 0x01, 0x12, 0x34, 0x56]);
        assert_eq!(choose(THREE_BYTE_LIMIT + 1, Three, false), None);
        let only = choose(1024, Four, false).expect("it is the normal one");
        assert_eq!(only.frame(1), [0x03, 0, 0, 0, 1]);
    }
}
