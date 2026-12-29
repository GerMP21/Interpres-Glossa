// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! 1-Wire: how to find the number of each device, and the temperature of a DS18B20.

use alloc::{format, vec::Vec};
use core::{fmt, str::FromStr};

/// Family of the DS18B20, the only one that is read.
pub const DS18B20: u8 = 0x28;

/// Its longest measurement, with 12 bits.
pub const CONVERSION_MS: u64 = 750;

/// Command that speaks to one device, followed by its number.
const MATCH: u8 = 0x55;
/// Command that asks every device for its number.
pub const SEARCH: u8 = 0xf0;
const CONVERT: u8 = 0x44;
const READ_MEMORY: u8 = 0xbe;

/// What the register of the temperature has after powering the device: 85 °C.
const INITIAL: i16 = 0x0550;
const LOWEST: i16 = -55 * 16;
const HIGHEST: i16 = 125 * 16;

/// The CRC of 1-Wire: polynomial x⁸ + x⁵ + x⁴ + 1, from the lowest bit and from 0.
#[must_use]
pub fn crc(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0, |crc, byte| {
        (0..8).fold(crc ^ byte, |crc, _| {
            let next = crc >> 1;
            if crc & 1 == 0 { next } else { next ^ 0x8c }
        })
    })
}

/// The number that the factory gives to each device: its family, 48 bits and a CRC.
///
/// Its text is the one that Linux uses, such as `28-0403020164ff`, without the CRC.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Number([u8; 8]);

impl Number {
    /// A number in the order in which it travels. Its CRC can be wrong.
    #[must_use]
    pub const fn from_wire(bytes: [u8; 8]) -> Self {
        Self(bytes)
    }

    /// The bytes in the order in which they travel.
    #[must_use]
    pub const fn to_wire(self) -> [u8; 8] {
        self.0
    }

    /// The kind of device.
    #[must_use]
    pub const fn family(self) -> u8 {
        self.0[0]
    }

    /// Whether its CRC is right. The one of only zeros is, but no device has that number.
    #[must_use]
    pub fn is_valid(self) -> bool {
        self.0 != [0; 8] && crc(&self.0[..7]) == self.0[7]
    }

    /// Name of its model, if its family is a known one.
    #[must_use]
    pub const fn model(self) -> Option<&'static str> {
        match self.family() {
            DS18B20 => Some("DS18B20"),
            _ => None,
        }
    }

    fn command(self, command: u8) -> [u8; 10] {
        let mut bytes = [MATCH; 10];
        bytes[1..9].copy_from_slice(&self.0);
        bytes[9] = command;
        bytes
    }

    /// What tells a DS18B20 to measure, after a reset.
    #[must_use]
    pub fn measure(self) -> [u8; 10] {
        self.command(CONVERT)
    }

    /// What asks a DS18B20 for its memory, after a reset. It answers 9 bytes.
    #[must_use]
    pub fn read_memory(self) -> [u8; 10] {
        self.command(READ_MEMORY)
    }
}

impl fmt::Display for Number {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:02x}-", self.family())?;
        let serial = self.0[1..7].iter().rev();
        serial
            .into_iter()
            .try_for_each(|byte| write!(f, "{byte:02x}"))
    }
}

/// Bits of a number.
const BITS: usize = 64;
/// In a search each bit takes three times of the line: the devices send it, then its
/// opposite, and the last one chooses which devices go on.
const SLOTS: usize = 3;
/// More devices than a line can hold.
const MOST: usize = 64;

/// The first bits of a number.
#[derive(Clone, Copy, Debug, Default)]
struct Start {
    bits: u64,
    length: usize,
}

impl Start {
    const fn with(self, bit: bool) -> Self {
        Self {
            bits: self.bits | (bit as u64) << self.length,
            length: self.length + 1,
        }
    }
}

/// Finds the number of every device by walking the tree of their bits.
///
/// Each step is a whole search after a reset. It chooses the bits that are known and then
/// always 1, so it can be sent without waiting for each answer. It learns until the first
/// bit where every device has a 0.
#[derive(Debug)]
pub struct Search {
    now: Option<Start>,
    /// Where some device had the other bit.
    left: Vec<Start>,
    found: Vec<Number>,
}

/// What to do after a reset, in this order.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Step {
    /// Bytes to write.
    pub written: Vec<u8>,
    /// A byte to write while the line is read, if the bits that are known end inside it.
    pub touched: Option<u8>,
    /// How many bytes to read.
    pub read: usize,
}

/// Why a search cannot go on.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Lost {
    /// Nobody has the bits that somebody had before.
    Silence,
    /// The line was low when nothing holds it.
    LowLine,
    /// The answers would be of more devices than a line can have.
    TooMany,
}

impl fmt::Display for Lost {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Silence => "a device stopped answering",
            Self::LowLine => "something holds the line low, as in a short",
            Self::TooMany => "the answers make no sense, as with noise",
        })
    }
}

impl Default for Search {
    fn default() -> Self {
        Self {
            now: Some(Start::default()),
            left: Vec::new(),
            found: Vec::new(),
        }
    }
}

impl Search {
    /// What to send now, or nothing if it ended.
    #[must_use]
    pub fn step(&self) -> Option<Step> {
        let start = self.now?;
        let known = start.length * SLOTS;
        // What the devices send needs a 1, and so does what is not known.
        let mut slots = [0xff_u8; BITS * SLOTS / 8];
        for bit in (0..start.length).filter(|bit| start.bits >> bit & 1 == 0) {
            let slot = bit * SLOTS + 2;
            slots[slot / 8] &= !(1 << (slot % 8));
        }
        let whole = known / 8;
        let touched = (!known.is_multiple_of(8)).then(|| slots[whole]);
        let mut written = Vec::with_capacity(whole + 1);
        written.push(SEARCH);
        written.extend(&slots[..whole]);
        Some(Step {
            written,
            touched,
            read: slots.len() - whole - usize::from(touched.is_some()),
        })
    }

    /// Takes what a step touched and read, one after the other.
    ///
    /// # Errors
    ///
    /// Says why the answers cannot be followed. The search ended.
    pub fn answer(&mut self, read: &[u8]) -> Result<(), Lost> {
        let Some(mut start) = self.now.take() else {
            return Ok(());
        };
        let first = start.length * SLOTS / 8;
        let slot = |slot: usize| {
            let byte = read.get(slot / 8 - first);
            byte.is_some_and(|byte| byte >> (slot % 8) & 1 == 1)
        };
        while start.length < BITS {
            let at = start.length * SLOTS;
            if !slot(at + 2) {
                return Err(Lost::LowLine);
            }
            match (slot(at), slot(at + 1)) {
                (true, true) => return Err(Lost::Silence),
                // Everybody has a 0, and the 1 that was sent left them all out.
                (false, true) => {
                    self.now = Some(start.with(false));
                    break;
                }
                (true, false) => {}
                (false, false) => self.left.push(start.with(false)),
            }
            if self.left.len() + self.found.len() >= MOST {
                return Err(Lost::TooMany);
            }
            start = start.with(true);
        }
        self.now.get_or_insert(start);
        while let Some(done) = self.now.filter(|own| own.length == BITS) {
            self.found.push(Number(done.bits.to_le_bytes()));
            self.now = self.left.pop();
        }
        Ok(())
    }

    /// The devices, once it ended. The CRC of any of them can be wrong.
    #[must_use]
    pub fn found(&self) -> &[Number] {
        &self.found
    }
}

/// The text is not a number of 1-Wire.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NotANumber;

impl fmt::Display for NotANumber {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("it is not the number of a 1-Wire device, such as `28-0403020164ff`")
    }
}

impl core::error::Error for NotANumber {}

impl FromStr for Number {
    type Err = NotANumber;

    /// Understands the text of a number, and calculates its CRC.
    fn from_str(text: &str) -> Result<Self, NotANumber> {
        let (family, serial) = text.split_once('-').ok_or(NotANumber)?;
        let digits = |text: &str| text.bytes().all(|byte| byte.is_ascii_hexdigit());
        if family.len() != 2 || serial.len() != 12 || !digits(family) || !digits(serial) {
            return Err(NotANumber);
        }
        let mut bytes = [0; 8];
        bytes[0] = u8::from_str_radix(family, 16).map_err(|_| NotANumber)?;
        let serial = u64::from_str_radix(serial, 16).map_err(|_| NotANumber)?;
        bytes[1..7].copy_from_slice(&serial.to_le_bytes()[..6]);
        bytes[7] = crc(&bytes[..7]);
        Ok(Self(bytes))
    }
}

/// A temperature that a DS18B20 gave.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Temperature {
    /// Sixteenths of a degree Celsius.
    pub sixteenths: i16,
    /// Bits that the device measures with, from 9 to 12.
    pub resolution_bits: u8,
}

impl Temperature {
    /// Degrees Celsius, exactly.
    #[must_use]
    pub fn celsius(self) -> f64 {
        f64::from(self.sixteenths) / 16.0
    }

    /// Whether it is the value that the device has before its first measurement. It can
    /// also be a real temperature.
    #[must_use]
    pub const fn may_be_initial(self) -> bool {
        self.sixteenths == INITIAL
    }
}

/// Why an answer gives no temperature.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Doubt {
    /// Only ones, which is what is read when nobody answers.
    Silence,
    /// Only zeros, whose CRC is formally right.
    LowLine,
    /// The CRC is not the one of the bytes.
    Crc {
        /// The one that arrived.
        received: u8,
        /// The one of the bytes that arrived.
        calculated: u8,
    },
    /// The fixed bits of its configuration are others, so it is another device or a copy
    /// that behaves in another way.
    Configuration(u8),
    /// Out of what the device can measure, in sixteenths of a degree.
    Range(i16),
}

impl fmt::Display for Doubt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Silence => f.write_str("only ones arrived, as when nobody answers"),
            Self::LowLine => f.write_str("only zeros arrived, so the line may be shorted"),
            Self::Crc {
                received,
                calculated,
            } => write!(
                f,
                "the answer is corrupt: its CRC is 0x{received:02x} and should be 0x{calculated:02x}"
            ),
            Self::Configuration(value) => write!(
                f,
                "its configuration is 0x{value:02x}, which a DS18B20 cannot have"
            ),
            Self::Range(sixteenths) => {
                let degrees = format!("{:.4}", f64::from(*sixteenths) / 16.0);
                write!(f, "it says {degrees} °C, which a DS18B20 cannot measure")
            }
        }
    }
}

impl core::error::Error for Doubt {}

/// Understands the memory of a DS18B20.
///
/// # Errors
///
/// Says why the bytes give no temperature.
pub fn ds18b20(memory: &[u8; 9]) -> Result<Temperature, Doubt> {
    if memory == &[0xff; 9] {
        return Err(Doubt::Silence);
    }
    if memory == &[0; 9] {
        return Err(Doubt::LowLine);
    }
    let (received, calculated) = (memory[8], crc(&memory[..8]));
    if received != calculated {
        return Err(Doubt::Crc {
            received,
            calculated,
        });
    }
    let configuration = memory[4];
    if configuration & 0x9f != 0x1f {
        return Err(Doubt::Configuration(configuration));
    }
    let resolution_bits = 9 + (configuration >> 5);
    // The lowest bits mean nothing when it measures with less than 12.
    let unused = 12 - resolution_bits;
    let sixteenths = i16::from_le_bytes([memory[0], memory[1]]) >> unused << unused;
    if !(LOWEST..=HIGHEST).contains(&sixteenths) {
        return Err(Doubt::Range(sixteenths));
    }
    Ok(Temperature {
        sixteenths,
        resolution_bits,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn memory(register: u16, configuration: u8) -> [u8; 9] {
        let [low, high] = register.to_le_bytes();
        let mut memory = [low, high, 0x4b, 0x46, configuration, 0xff, 0x0c, 0x10, 0];
        memory[8] = crc(&memory[..8]);
        memory
    }

    /// What a line with these devices gives to a step, after its command.
    fn line(step: &Step, devices: &[Number]) -> Vec<u8> {
        let sent = step.written[1..].iter().chain(&step.touched).copied();
        let sent: Vec<u8> = sent.chain(core::iter::repeat_n(0xff, step.read)).collect();
        assert_eq!(sent.len(), 24, "a whole search");
        let mut on = devices.to_vec();
        let mut read = Vec::from([0; 24]);
        for slot in 0..192 {
            let sent = sent[slot / 8] >> (slot % 8) & 1 == 1;
            let bit = |own: &Number| own.0[slot / 24] >> (slot / 3 % 8) & 1 == 1;
            let low = match slot % 3 {
                0 => on.iter().any(|own| !bit(own)),
                1 => on.iter().any(bit),
                _ => {
                    on.retain(|own| bit(own) == sent);
                    false
                }
            };
            read[slot / 8] |= u8::from(sent && !low) << (slot % 8);
        }
        read.split_off(step.written.len() - 1)
    }

    fn find(devices: &[Number]) -> (Vec<Number>, usize) {
        let (mut search, mut steps) = (Search::default(), 0);
        while let Some(step) = search.step() {
            search.answer(&line(&step, devices)).expect("they answer");
            steps += 1;
        }
        let mut found = search.found().to_vec();
        found.sort_unstable();
        (found, steps)
    }

    #[test]
    fn a_search_finds_every_device_once() {
        let mut some: Vec<Number> = ["28-0403020164ff", "28-060504030201", "10-000000000001"]
            .map(|own| own.parse().expect("it is a number"))
            .into();
        some.sort_unstable();
        assert_eq!(find(&some).0, some);
        assert_eq!(find(&some[..1]).0, some[..1]);
        // Numbers that end in the first and in the last bit, and that only differ there.
        let mut extremes = [
            Number([0; 8]),
            Number([0xff; 8]),
            Number([0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x7f]),
            Number([1, 0, 0, 0, 0, 0, 0, 0]),
        ];
        extremes.sort_unstable();
        assert_eq!(find(&extremes).0, extremes);
        // Many, made from a sequence without meaning.
        let mut seed = 1_u64;
        let mut many: Vec<Number> = (0..60)
            .map(|_| {
                seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                Number((seed ^ seed >> 31).to_le_bytes())
            })
            .collect();
        many.sort_unstable();
        let (found, steps) = find(&many);
        assert_eq!(found, many);
        assert!(steps <= 60 * 64, "{steps}");
    }

    #[test]
    fn the_first_step_only_asks() {
        let step = Search::default().step().expect("it starts");
        assert_eq!(
            (&step.written[..], step.touched, step.read),
            (&[SEARCH][..], None, 24)
        );
    }

    #[test]
    fn a_search_that_makes_no_sense_ends() {
        let fails = |read: &[u8]| {
            let mut search = Search::default();
            let lost = search.answer(read).expect_err("it makes no sense");
            assert!(search.step().is_none());
            lost
        };
        assert_eq!(fails(&[0xff; 24]), Lost::Silence);
        assert_eq!(fails(&[0; 24]), Lost::LowLine);
        assert_eq!(fails(&[]), Lost::LowLine);
        // Devices with both values in every bit: 0, 0 and the 1 that was sent.
        let every: Vec<u8> = [0b0010_0100, 0b0100_1001, 0b1001_0010].repeat(8);
        assert_eq!(fails(&every), Lost::TooMany);

        // It leaves in the middle.
        let device = ["28-0403020164ff".parse().expect("it is a number")];
        let mut search = Search::default();
        let step = search.step().expect("it starts");
        search.answer(&line(&step, &device)).expect("it answers");
        let step = search.step().expect("it goes on");
        let lost = search.answer(&line(&step, &[]));
        assert_eq!(lost, Err(Lost::Silence));
        assert!(search.found().is_empty());
    }

    /// The table of the datasheet.
    #[test]
    fn temperatures_are_those_of_the_datasheet() {
        for (register, celsius) in [
            (0x07d0, 125.0),
            (0x0550, 85.0),
            (0x0191, 25.0625),
            (0x00a2, 10.125),
            (0x0008, 0.5),
            (0x0000, 0.0),
            (0xfff8, -0.5),
            (0xff5e, -10.125),
            (0xfe6f, -25.0625),
            (0xfc90, -55.0),
        ] {
            let temperature = ds18b20(&memory(register, 0x7f)).expect("it is valid");
            assert_eq!(temperature.celsius(), celsius);
            assert_eq!(temperature.may_be_initial(), register == 0x0550);
        }
    }

    #[test]
    fn a_lower_resolution_has_fewer_bits() {
        for (configuration, bits, celsius) in [
            (0x1f, 9, 25.0),
            (0x3f, 10, 25.0),
            (0x5f, 11, 25.125),
            (0x7f, 12, 25.1875),
        ] {
            let temperature = ds18b20(&memory(0x0193, configuration)).expect("it is valid");
            assert_eq!(temperature.resolution_bits, bits);
            assert_eq!(temperature.celsius(), celsius);
        }
        let below = ds18b20(&memory(0xff5f, 0x1f)).expect("it is valid");
        assert_eq!(below.celsius(), -10.5, "it is truncated downwards");
    }

    #[test]
    fn doubtful_answers_give_no_temperature() {
        assert_eq!(ds18b20(&[0xff; 9]), Err(Doubt::Silence));
        assert_eq!(crc(&[0; 8]), 0, "it would be valid");
        assert_eq!(ds18b20(&[0; 9]), Err(Doubt::LowLine));
        let good = memory(0x0191, 0x7f);
        for (index, bit) in (0..9).flat_map(|index| (0..8).map(move |bit| (index, bit))) {
            let mut altered = good;
            altered[index] ^= 1 << bit;
            let doubt = ds18b20(&altered);
            assert!(matches!(doubt, Err(Doubt::Crc { .. })), "{index}.{bit}");
        }
        for configuration in [0x00, 0x7e, 0x6f, 0xff] {
            let doubt = Err(Doubt::Configuration(configuration));
            assert_eq!(ds18b20(&memory(0x0191, configuration)), doubt);
        }
        for register in [0x07d1, 0x7fff, 0xfc8f, 0x8000] {
            let doubt = ds18b20(&memory(register, 0x7f));
            assert!(matches!(doubt, Err(Doubt::Range(_))), "{register:04x}");
        }
        let doubt = ds18b20(&memory(0x07d1, 0x7f)).expect_err("it is out of range");
        assert!(alloc::string::ToString::to_string(&doubt).contains("125.0625 °C"));
    }

    #[test]
    fn a_number_and_its_text_are_the_same() {
        // The example of the CRC in the application note 27 of Maxim.
        let known = [0x02, 0x1c, 0xb8, 0x01, 0x00, 0x00, 0x00, 0xa2];
        let number = Number::from_wire(known);
        assert!(number.is_valid());
        assert_eq!(number.model(), None);
        let text = format!("{number}");
        assert_eq!(text, "02-00000001b81c");
        assert_eq!(text.parse(), Ok(number));

        let number: Number = "28-0403020164FF".parse().expect("it is valid");
        assert_eq!(
            number.to_wire(),
            [0x28, 0xff, 0x64, 0x01, 0x02, 0x03, 0x04, 0xb2]
        );
        assert_eq!(number.model(), Some("DS18B20"));
        assert_eq!(number.measure()[..2], [0x55, 0x28]);
        assert_eq!(number.measure()[8..], [0xb2, 0x44]);
        assert_eq!(number.read_memory()[9], 0xbe);

        let mut wrong = known;
        wrong[3] ^= 4;
        assert!(!Number::from_wire(wrong).is_valid());
        assert!(!Number::from_wire([0; 8]).is_valid());
        for text in [
            "",
            "28",
            "28-",
            "28-0403020164f",
            "28-0403020164fff",
            "2-0403020164fff",
            "28-+403020164ff",
            "28-0403020164fñ",
        ] {
            assert_eq!(text.parse::<Number>(), Err(NotANumber), "{text}");
        }
    }
}
