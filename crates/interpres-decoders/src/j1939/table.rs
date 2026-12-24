// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Where each parameter is and what it means.

use std::collections::BTreeMap;

use serde::Deserialize;

/// Public definitions, with the documents that they come from.
const BASE: &str = include_str!("base.toml");

/// A parameter of a message, in whole bytes.
#[derive(Clone, Debug, PartialEq)]
pub struct Definition {
    /// Number of the parameter.
    pub spn: u32,
    pub name: String,
    /// Number of the message.
    pub pgn: u32,
    /// Position of the first byte, from 1 as in the manuals.
    pub byte: usize,
    /// 1, 2 or 4 bytes, from the least significant.
    pub length: usize,
    /// Value of each unit.
    pub resolution: f64,
    pub offset: f64,
    pub unit: String,
    /// Titles of the documents that define it.
    pub sources: Vec<String>,
}

/// What a parameter says.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Value {
    Number(f64),
    NotAvailable,
    /// The device says that it cannot measure it.
    Error,
    /// A code without a public meaning.
    Reserved,
    /// The message is shorter than its definition.
    Missing,
}

/// The same parameter with two definitions.
#[derive(Clone, Debug, PartialEq)]
pub struct Conflict {
    pub spn: u32,
    pub pgn: u32,
    /// Documents of the definition that is not used.
    pub replaced: Vec<String>,
    /// Documents of the one that is used.
    pub used: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    /// Title of each document, by the short name that parameters use.
    sources: BTreeMap<String, String>,
    parameter: Vec<Entry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    spn: u32,
    name: String,
    pgn: u32,
    byte: usize,
    length: usize,
    resolution: f64,
    #[serde(default)]
    offset: f64,
    unit: String,
    sources: Vec<String>,
}

/// Definitions by message.
#[derive(Clone, Debug, Default)]
pub struct Table {
    by_pgn: BTreeMap<u32, Vec<Definition>>,
}

impl Table {
    /// The definitions included in the program.
    ///
    /// # Panics
    ///
    /// Panics if they are not valid, which a test prevents.
    #[must_use]
    pub fn base() -> Self {
        let mut table = Self::default();
        let conflicts = table.add(BASE).expect("the included table is valid");
        debug_assert!(conflicts.is_empty());
        table
    }

    /// Adds the definitions of a file. They replace the earlier ones of the same
    /// parameter in the same message, and those conflicts are returned.
    ///
    /// # Errors
    ///
    /// Fails if any definition is wrong, and then nothing is added.
    pub fn add(&mut self, text: &str) -> Result<Vec<Conflict>, String> {
        let file: File = toml::from_str(text).map_err(|error| error.to_string())?;
        let mut new = Vec::<Definition>::new();
        for entry in file.parameter {
            let definition = check(entry, &file.sources)?;
            let same =
                |other: &Definition| (other.spn, other.pgn) == (definition.spn, definition.pgn);
            if new.iter().any(same) {
                return Err(format!(
                    "SPN {} appears twice in PGN {}",
                    definition.spn, definition.pgn
                ));
            }
            new.push(definition);
        }
        let mut conflicts = Vec::new();
        for definition in new {
            let all = self.by_pgn.entry(definition.pgn).or_default();
            let Some(old) = all.iter_mut().find(|old| old.spn == definition.spn) else {
                all.push(definition);
                all.sort_by_key(|definition| definition.byte);
                continue;
            };
            conflicts.push(Conflict {
                spn: definition.spn,
                pgn: definition.pgn,
                replaced: old.sources.clone(),
                used: definition.sources.clone(),
            });
            *old = definition;
        }
        Ok(conflicts)
    }

    /// Parameters of a message, in order. Empty if nothing is known about it.
    #[must_use]
    pub fn of(&self, pgn: u32) -> &[Definition] {
        self.by_pgn.get(&pgn).map_or(&[], Vec::as_slice)
    }

    /// Name of a parameter, if it is known.
    #[must_use]
    pub fn name(&self, spn: u32) -> Option<&str> {
        let mut all = self.by_pgn.values().flatten();
        all.find(|d| d.spn == spn).map(|d| d.name.as_str())
    }

    pub fn definitions(&self) -> impl Iterator<Item = &Definition> {
        self.by_pgn.values().flatten()
    }
}

fn check(entry: Entry, documents: &BTreeMap<String, String>) -> Result<Definition, String> {
    let wrong = |what: &str| Err(format!("SPN {} of PGN {}: {what}", entry.spn, entry.pgn));
    if entry.spn > 0x7_ffff || entry.pgn > 0x1_ffff {
        return wrong("the numbers are too large");
    }
    // Below this one, the low byte is an address.
    if entry.pgn >> 8 & 0xff < 240 && entry.pgn & 0xff != 0 {
        return wrong("that PGN includes a destination address");
    }
    if ![1, 2, 4].contains(&entry.length) {
        return wrong("the length must be 1, 2 or 4 bytes");
    }
    if entry.byte == 0 || entry.byte + entry.length > 1786 {
        return wrong("the bytes are numbered from 1 to 1785");
    }
    if !entry.resolution.is_normal() || !entry.offset.is_finite() {
        return wrong("the resolution must be a number other than 0");
    }
    if entry.name.trim().is_empty() {
        return wrong("it has no name");
    }
    if entry.sources.is_empty() {
        return wrong("it does not say its source");
    }
    let mut sources = Vec::new();
    for source in &entry.sources {
        match documents
            .get(source)
            .filter(|title| !title.trim().is_empty())
        {
            Some(title) => sources.push(title.clone()),
            None => return wrong(&format!("the source `{source}` is not in `[sources]`")),
        }
    }
    Ok(Definition {
        spn: entry.spn,
        name: entry.name,
        pgn: entry.pgn,
        byte: entry.byte,
        length: entry.length,
        resolution: entry.resolution,
        offset: entry.offset,
        unit: entry.unit,
        sources,
    })
}

impl Definition {
    /// Whether two documents agree on it.
    #[must_use]
    pub fn is_verified(&self) -> bool {
        self.sources.len() > 1
    }

    /// Reads the parameter from a complete message.
    #[must_use]
    pub fn value(&self, data: &[u8]) -> Value {
        let start = self.byte - 1;
        let Some(bytes) = data.get(start..start + self.length) else {
            return Value::Missing;
        };
        let raw = bytes
            .iter()
            .rev()
            .fold(0, |raw: u32, byte| raw << 8 | u32::from(*byte));
        // The highest byte says whether there is a value.
        match bytes[self.length - 1] {
            0xff => Value::NotAvailable,
            0xfe => Value::Error,
            0xfb..=0xfd => Value::Reserved,
            _ => Value::Number(f64::from(raw) * self.resolution + self.offset),
        }
    }

    /// A number with the digits that its resolution justifies.
    #[must_use]
    pub fn format(&self, number: f64) -> String {
        let digits = (1..=3)
            .scan(self.resolution.abs(), |step, _| {
                let more = *step < 0.999;
                *step *= 10.0;
                more.then_some(())
            })
            .count();
        format!("{number:.digits$}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parameter(spn: u32, pgn: u32) -> Definition {
        let table = Table::base();
        let found = table.of(pgn).iter().find(|d| d.spn == spn);
        found.expect("it is in the table").clone()
    }

    #[test]
    fn normal_values_have_their_unit() {
        let speed = parameter(190, 61444);
        let data = [0xf0, 0x7d, 0x87, 0x68, 0x13, 0, 0xf0, 0x87];
        assert_eq!(speed.value(&data), Value::Number(621.0));
        assert_eq!(
            (speed.format(621.0).as_str(), speed.unit.as_str()),
            ("621.0", "rpm")
        );
        assert_eq!(parameter(513, 61444).value(&data), Value::Number(10.0));
        assert_eq!(parameter(110, 65262).value(&[130]), Value::Number(90.0));
        let hours = parameter(247, 65253);
        assert_eq!(hours.value(&[0x40, 0x9c, 0, 0]), Value::Number(2000.0));
        assert_eq!(hours.format(2000.0), "2000.00");
        assert_eq!(parameter(110, 65262).format(90.0), "90");
    }

    #[test]
    fn special_codes_are_not_numbers() {
        let speed = parameter(190, 61444);
        let value = |low, high| speed.value(&[0, 0, 0, low, high, 0, 0, 0]);
        assert_eq!(value(0xff, 0xff), Value::NotAvailable);
        assert_eq!(value(0x00, 0xff), Value::NotAvailable);
        assert_eq!(value(0x12, 0xfe), Value::Error);
        assert_eq!(value(0x00, 0xfb), Value::Reserved);
        assert_eq!(value(0xff, 0xfa), Value::Number(8031.875));
        assert_eq!(speed.value(&[0, 0, 0, 1]), Value::Missing);
        let coolant = parameter(110, 65262);
        assert_eq!(coolant.value(&[0xff]), Value::NotAvailable);
        assert_eq!(coolant.value(&[0xfe]), Value::Error);
        assert_eq!(coolant.value(&[250]), Value::Number(210.0));
    }

    #[test]
    fn the_included_table_has_sources() {
        let table = Table::base();
        let all: Vec<_> = table.definitions().collect();
        assert!(all.len() > 20);
        assert!(all.iter().all(|d| !d.sources.is_empty()));
        assert!(parameter(190, 61444).is_verified());
        assert!(
            !parameter(174, 65262).is_verified(),
            "only one document has it"
        );
    }

    const USER: &str = r#"
        [sources]
        manual = "Workshop manual X, page 12"

        [[parameter]]
        spn = 520192
        name = "Hopper level"
        pgn = 65280
        byte = 3
        length = 1
        resolution = 0.4
        unit = "%"
        sources = ["manual"]
    "#;

    #[test]
    fn user_tables_add_and_replace_definitions() {
        let mut table = Table::base();
        assert_eq!(table.add(USER), Ok(Vec::new()));
        assert_eq!(table.of(65280)[0].value(&[0, 0, 125]), Value::Number(50.0));
        assert_eq!(table.name(520_192), Some("Hopper level"));

        let other = USER
            .replace("520192", "190")
            .replace("65280", "61444")
            .replace("Hopper level", "Another speed");
        let conflicts = table.add(&other).expect("it is valid");
        assert_eq!(conflicts.len(), 1);
        assert_eq!((conflicts[0].spn, conflicts[0].pgn), (190, 61444));
        assert_eq!(conflicts[0].used, ["Workshop manual X, page 12"]);
        assert_eq!(conflicts[0].replaced.len(), 2);
        assert_eq!(table.name(190), Some("Another speed"));
    }

    #[test]
    fn wrong_tables_are_rejected_whole() {
        let mut table = Table::default();
        let mut reject = |from: &str, to: &str| {
            let text = USER.replace(from, to);
            assert_ne!(text, USER, "{from}");
            table.add(&text).expect_err("it is wrong")
        };
        assert!(reject("sources = [\"manual\"]", "sources = []").contains("its source"));
        assert!(reject("[\"manual\"]", "[\"other\"]").contains("`other`"));
        assert!(reject("sources = [\"manual\"]", "").contains("missing field"));
        assert!(reject("length = 1", "length = 3").contains("1, 2 or 4"));
        assert!(reject("byte = 3", "byte = 0").contains("from 1"));
        assert!(reject("resolution = 0.4", "resolution = 0.0").contains("resolution"));
        assert!(reject("pgn = 65280", "pgn = 59905").contains("destination"));
        assert!(reject("unit", "units").contains("units"));
        let twice = format!("{USER}{}", USER.split_once("page 12\"").expect("ok").1);
        assert!(
            table
                .add(&twice)
                .expect_err("it is twice")
                .contains("twice")
        );
        assert_eq!(table.definitions().count(), 0);
    }
}
