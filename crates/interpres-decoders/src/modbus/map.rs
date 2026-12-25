// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Tables that say what the registers of a device mean.

use alloc::{format, string::String, string::ToString, vec::Vec};
use serde::Deserialize;

use super::{Data, ReadFunction, ReadRequest};

/// Which 16 bits of a number of 32 are in the first register. Manufacturers do not
/// agree, and a wrong choice gives values that look possible.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Order {
    /// The highest 16 bits.
    HighFirst,
    /// The lowest 16 bits.
    LowFirst,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Table {
    Coils,
    Discrete,
    Holding,
    Input,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Bit,
    U16,
    I16,
    U32,
    I32,
    F32,
}

fn one() -> f64 {
    1.0
}

#[cfg(feature = "tables")]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    source: String,
    value: Vec<Definition>,
}

/// One value of a device.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    /// What it is.
    pub name: String,
    /// Which kind of address it has.
    pub table: Table,
    /// The number that travels on the network, from 0.
    pub register: u16,
    /// How its bits are read.
    #[serde(rename = "type")]
    pub kind: Kind,
    /// Only for types of 32 bits.
    pub order: Option<Order>,
    /// What each unit of the register is worth.
    #[serde(default = "one")]
    pub scale: f64,
    /// What is added after multiplying by the scale.
    #[serde(default)]
    pub offset: f64,
    /// Its unit, or empty if it has none.
    #[serde(default)]
    pub unit: String,
}

/// What a device answered for a definition.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// Whether it is on.
    Bit(bool),
    /// The number, with the decimals that its scale has.
    Number(String),
    /// The device sent something that is not a number.
    NotANumber,
}

impl Definition {
    /// The first of its addresses, as it travels on the network.
    #[must_use]
    pub fn register(&self) -> u16 {
        self.register
    }

    /// Which table has it.
    #[must_use]
    pub fn function(&self) -> ReadFunction {
        match self.table {
            Table::Coils => ReadFunction::Coils,
            Table::Discrete => ReadFunction::DiscreteInputs,
            Table::Holding => ReadFunction::HoldingRegisters,
            Table::Input => ReadFunction::InputRegisters,
        }
    }

    /// How many addresses it takes.
    #[must_use]
    pub fn registers(&self) -> u16 {
        match self.kind {
            Kind::Bit | Kind::U16 | Kind::I16 => 1,
            Kind::U32 | Kind::I32 | Kind::F32 => 2,
        }
    }

    fn check(&self) -> Result<(), String> {
        let wrong = |text: &str| Err(format!("`{}`: {text}", self.name));
        let bits = matches!(self.table, Table::Coils | Table::Discrete);
        if self.name.trim().is_empty() {
            return Err("a value has no name".into());
        }
        if bits != (self.kind == Kind::Bit) {
            return wrong("coils and discrete inputs have type `bit`, and registers do not");
        }
        if (self.registers() == 2) != self.order.is_some() {
            return wrong(
                "`order` is needed for types of 32 bits, and only for them. Take it from the \
                 manual: `high_first` or `low_first`",
            );
        }
        if !self.scale.is_finite() || self.scale == 0.0 || !self.offset.is_finite() {
            return wrong("its scale or its offset is not valid");
        }
        if u32::from(self.register) + u32::from(self.registers()) > 0x1_0000 {
            return wrong("there is nothing after register 65535");
        }
        Ok(())
    }

    /// Finds the value in the answer to `request`, or nothing if it is not there.
    #[must_use]
    pub fn value(&self, request: &ReadRequest, data: &Data) -> Option<Value> {
        if self.function() != request.function() {
            return None;
        }
        let at = usize::from(self.register.checked_sub(request.start())?);
        let registers = match data {
            Data::Bits { values, .. } => return values.get(at).copied().map(Value::Bit),
            Data::Registers { values, .. } => values.get(at..at + usize::from(self.registers()))?,
            _ => return None,
        };
        let long = || {
            let (first, second) = (u32::from(registers[0]), u32::from(registers[1]));
            match self.order {
                Some(Order::LowFirst) => second << 16 | first,
                _ => first << 16 | second,
            }
        };
        let raw = match self.kind {
            Kind::Bit => return None,
            Kind::U16 => f64::from(registers[0]),
            Kind::I16 => f64::from(registers[0].cast_signed()),
            Kind::U32 => f64::from(long()),
            Kind::I32 => f64::from(long().cast_signed()),
            Kind::F32 => f64::from(f32::from_bits(long())),
        };
        let value = raw * self.scale + self.offset;
        if !value.is_finite() {
            return Some(Value::NotANumber);
        }
        #[allow(clippy::cast_possible_truncation, reason = "it has this precision")]
        Some(Value::Number(if self.kind == Kind::F32 {
            (value as f32).to_string()
        } else {
            let decimals = decimals(self.scale).max(decimals(self.offset));
            format!("{value:.decimals$}")
        }))
    }
}

fn decimals(number: f64) -> usize {
    let text = number.to_string();
    text.split_once('.').map_or(0, |(_, part)| part.len())
}

/// What a device has, according to a document.
#[derive(Clone, Debug, PartialEq)]
pub struct Map {
    /// Where the definitions come from.
    pub source: String,
    /// What each address means.
    pub values: Vec<Definition>,
}

impl Map {
    /// Reads a TOML file. It needs the `tables` feature.
    ///
    /// # Errors
    ///
    /// Says what is wrong in the file.
    #[cfg(feature = "tables")]
    pub fn parse(text: &str) -> Result<Self, String> {
        let file: File = toml::from_str(text).map_err(|error| error.to_string())?;
        Self::new(file.source, file.value)
    }

    /// Checks the definitions of a device.
    ///
    /// # Errors
    ///
    /// Says what is wrong in them.
    pub fn new(source: String, values: Vec<Definition>) -> Result<Self, String> {
        if source.trim().is_empty() {
            return Err("`source` must say which manual the registers come from".into());
        }
        if values.is_empty() {
            return Err("it has no values".into());
        }
        values.iter().try_for_each(Definition::check)?;
        Ok(Self { source, values })
    }

    /// The requests for every value. Registers that the map does not have are never
    /// read, since reading can change some devices.
    ///
    /// # Errors
    ///
    /// Fails if the device is not valid.
    pub fn requests(&self, device: u8) -> Result<Vec<ReadRequest>, String> {
        let mut parts: Vec<_> = self
            .values
            .iter()
            .map(|value| (value.function(), value.register, value.registers()))
            .collect();
        parts.sort_unstable();
        let mut groups = Vec::<(ReadFunction, u32, u32)>::new();
        for (function, register, registers) in parts {
            let start = u32::from(register);
            let end = start + u32::from(registers);
            if let Some((last, first, until)) = groups.last_mut()
                && *last == function
                && start <= *until
                && end.max(*until) - *first <= u32::from(function.limit())
            {
                *until = end.max(*until);
            } else {
                groups.push((function, start, end));
            }
        }
        let request = |(function, start, end): (ReadFunction, u32, u32)| {
            let word = |number: u32| u16::try_from(number).map_err(|error| error.to_string());
            ReadRequest::new(device, function, word(start)?, word(end - start)?)
        };
        groups.into_iter().map(request).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn definition(kind: &str, extra: &str) -> Definition {
        let text = format!(
            "source = \"manual\"\n[[value]]\nname = \"x\"\ntable = \"holding\"\nregister = 10\n\
             type = \"{kind}\"\n{extra}"
        );
        Map::parse(&text).expect("it is valid").values.remove(0)
    }

    fn read(kind: &str, extra: &str, registers: &[u16]) -> Value {
        let count = u16::try_from(registers.len()).expect("few");
        let request = ReadRequest::new(1, ReadFunction::HoldingRegisters, 10, count);
        let data = Data::Registers {
            start: 10,
            values: registers.into(),
        };
        let definition = definition(kind, extra);
        let value = definition.value(&request.expect("valid"), &data);
        value.expect("it is there")
    }

    fn number(text: &str) -> Value {
        Value::Number(text.into())
    }

    #[test]
    fn numbers_have_their_sign_scale_and_order() {
        assert_eq!(read("u16", "", &[65436]), number("65436"));
        assert_eq!(read("i16", "", &[65436]), number("-100"));
        assert_eq!(read("u16", "scale = 0.1", &[2303]), number("230.3"));
        assert_eq!(
            read("i16", "scale = 0.01\noffset = -40", &[0xffff]),
            number("-40.01")
        );
        let (high, low) = ("order = \"high_first\"", "order = \"low_first\"");
        assert_eq!(read("u32", high, &[1, 2]), number("65538"));
        assert_eq!(read("u32", low, &[1, 2]), number("131073"));
        assert_eq!(read("i32", high, &[0xffff, 0xfffe]), number("-2"));
        assert_eq!(read("i32", low, &[0xfffe, 0xffff]), number("-2"));
        // 12.5
        assert_eq!(read("f32", high, &[0x4148, 0]), number("12.5"));
        assert_eq!(read("f32", low, &[0, 0x4148]), number("12.5"));
        assert_eq!(read("f32", high, &[0x7fc0, 0]), Value::NotANumber);
    }

    #[test]
    fn a_value_that_did_not_arrive_does_not_exist() {
        let request = ReadRequest::new(1, ReadFunction::HoldingRegisters, 10, 1).expect("valid");
        let data = Data::Registers {
            start: 10,
            values: vec![1],
        };
        let long = definition("u32", "order = \"high_first\"");
        assert_eq!(long.value(&request, &data), None);
        let input = ReadRequest::new(1, ReadFunction::InputRegisters, 10, 1).expect("valid");
        assert_eq!(definition("u16", "").value(&input, &data), None);
    }

    #[test]
    fn wrong_maps_are_rejected() {
        let map = |table: &str, extra: &str| {
            let text = format!(
                "source = \"manual\"\n[[value]]\nname = \"x\"\ntable = \"{table}\"\n{extra}"
            );
            Map::parse(&text)
        };
        assert!(map("holding", "register = 1\ntype = \"u16\"").is_ok());
        assert!(map("coils", "register = 1\ntype = \"bit\"").is_ok());
        for (table, extra) in [
            ("holding", "register = 1\ntype = \"u32\""),
            (
                "holding",
                "register = 1\ntype = \"u16\"\norder = \"low_first\"",
            ),
            ("holding", "register = 1\ntype = \"bit\""),
            ("coils", "register = 1\ntype = \"u16\""),
            ("holding", "register = 1\ntype = \"u16\"\nscale = 0"),
            (
                "holding",
                "register = 65535\ntype = \"u32\"\norder = \"low_first\"",
            ),
            ("holding", "register = 1\ntype = \"u16\"\nwrite = true"),
            ("other", "register = 1\ntype = \"u16\""),
        ] {
            assert!(map(table, extra).is_err(), "{table} {extra}");
        }
        assert!(Map::parse("source = \"\"\nvalue = []").is_err());
    }

    #[test]
    fn only_the_registers_of_the_map_are_read() {
        let value = |table: &str, register: u16, kind: &str| {
            let order = if kind == "u32" {
                "order = \"high_first\"\n"
            } else {
                ""
            };
            format!(
                "[[value]]\nname = \"x\"\ntable = \"{table}\"\nregister = {register}\n\
                 type = \"{kind}\"\n{order}"
            )
        };
        let text = [
            "source = \"manual\"\n".into(),
            value("holding", 12, "u16"),
            value("holding", 10, "u32"),
            value("holding", 14, "u16"),
            value("input", 13, "u16"),
            value("coils", 0, "bit"),
        ]
        .concat();
        let requests = Map::parse(&text)
            .expect("valid")
            .requests(7)
            .expect("valid");
        let shown: Vec<_> = requests
            .iter()
            .map(|r| (r.device(), r.function().code(), r.start(), r.count()))
            .collect();
        // Register 13 is between two others, but only as an input register.
        assert_eq!(
            shown,
            [(7, 1, 0, 1), (7, 3, 10, 3), (7, 3, 14, 1), (7, 4, 13, 1)]
        );

        let many: String = (0..130).map(|n| value("holding", n, "u16")).collect();
        let map = Map::parse(&format!("source = \"manual\"\n{many}")).expect("valid");
        let counts: Vec<_> = map
            .requests(1)
            .expect("valid")
            .iter()
            .map(|r| r.count())
            .collect();
        assert_eq!(counts, [125, 5]);
        assert!(map.requests(0).is_err());
    }
}
