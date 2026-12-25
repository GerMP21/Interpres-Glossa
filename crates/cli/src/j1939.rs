// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The `j1939` commands. They only listen.

use std::{collections::BTreeMap, fs, path::PathBuf};

use clap::Subcommand;
use interpres_client::{ApiError, Client, Losses};
use interpres_decoders::{
    can::Frame,
    j1939::{
        self, Assembler, Definition, Event, Faults, Header, Lamp, Message, Table, Value as Reading,
    },
};
use serde_json::{Value, json};

use crate::{
    can::spaced,
    output::{self, Report, hex},
    traffic::{Input, Listener, loss_text},
};

#[derive(Subcommand)]
pub enum J1939 {
    /// Show the parameters and faults that devices send, from a bus or a recording.
    Monitor {
        #[command(flatten)]
        input: Input,
        #[command(flatten)]
        tables: Tables,
        /// Show only these messages. It can be repeated.
        #[arg(long = "pgn", value_name = "PGN")]
        pgns: Vec<u32>,
        /// Show a message only when its content changes.
        #[arg(long)]
        changes: bool,
    },
    /// List the known parameters and the document of each one.
    Table {
        #[command(flatten)]
        tables: Tables,
    },
}

#[derive(clap::Args)]
pub struct Tables {
    /// Add the definitions of a TOML file. It can be repeated.
    #[arg(long = "table", value_name = "FILE", value_parser = definitions)]
    files: Vec<String>,
}

/// The text of a file whose definitions are valid.
fn definitions(path: &str) -> Result<String, String> {
    let text = fs::read_to_string(PathBuf::from(path)).map_err(|error| error.to_string())?;
    Table::default().add(&text).map(|_| text)
}

impl Tables {
    /// Later files win, and the user knows it.
    fn load(&self) -> Table {
        let mut table = Table::base();
        for text in &self.files {
            // They were checked when the arguments were read.
            for conflict in table.add(text).unwrap_or_default() {
                eprintln!(
                    "warning: SPN {} of PGN {} is defined twice. Using the one of \"{}\" instead \
                     of \"{}\".",
                    conflict.spn,
                    conflict.pgn,
                    conflict.used.join("\", \""),
                    conflict.replaced.join("\", \""),
                );
            }
        }
        table
    }
}

impl J1939 {
    pub fn needs_daemon(&self) -> bool {
        matches!(self, Self::Monitor { input, .. } if !input.is_file())
    }
}

pub async fn execute(
    client: Option<&Client>,
    command: &J1939,
    json: bool,
) -> Result<Report, ApiError> {
    match command {
        J1939::Monitor {
            input,
            tables,
            pgns,
            changes,
        } => {
            let mut viewer = Viewer::new(tables.load(), pgns, *changes, json);
            input.run(client, None, &mut viewer).await?;
            Ok(Report::Nothing)
        }
        J1939::Table { tables } => {
            let table = tables.load();
            Ok(Report::Live {
                json: table.definitions().map(definition_json).collect(),
                text: table.definitions().map(definition_text).collect(),
            })
        }
    }
}

fn definition_json(definition: &Definition) -> Value {
    json!({
        "pgn": definition.pgn,
        "spn": definition.spn,
        "name": definition.name,
        "byte": definition.byte,
        "length": definition.length,
        "resolution": definition.resolution,
        "offset": definition.offset,
        "unit": definition.unit,
        "verified": definition.is_verified(),
        "sources": definition.sources,
    })
}

fn definition_text(definition: &Definition) -> String {
    format!(
        "PGN {:<6} SPN {:<6} {}, in {}{}\n    {}\n",
        definition.pgn,
        definition.spn,
        definition.name,
        definition.unit,
        note(definition),
        definition.sources.join("\n    "),
    )
}

fn note(definition: &Definition) -> &'static str {
    if definition.is_verified() {
        ""
    } else {
        "  (not verified)"
    }
}

pub struct Viewer<'a> {
    table: Table,
    pgns: &'a [u32],
    changes: bool,
    json: bool,
    assembler: Assembler,
    /// Content of the last message of each group, source and destination.
    last: BTreeMap<(u32, u8, Option<u8>), Vec<u8>>,
    first_ns: Option<u64>,
    /// Whether somebody reads the output.
    open: bool,
}

impl Listener for Viewer<'_> {
    fn frame(&mut self, time_ns: u64, frame: &Frame) -> bool {
        self.first_ns.get_or_insert(time_ns);
        for event in self.assembler.add(time_ns, frame) {
            self.event(&event);
        }
        self.open
    }

    fn lost(&mut self) {
        self.assembler.frames_lost();
    }

    fn end(&mut self, time_ns: u64, lost: Option<Losses>) {
        for event in self.assembler.finish(time_ns) {
            self.event(&event);
        }
        if let Some(text) = loss_text(lost) {
            eprintln!("warning: {text}");
        }
        if self.first_ns.is_none() {
            eprintln!("No traffic. Check the wiring, the speed and that the equipment is on.");
        }
    }
}

impl<'a> Viewer<'a> {
    pub fn new(table: Table, pgns: &'a [u32], changes: bool, json: bool) -> Self {
        Self {
            table,
            pgns,
            changes,
            json,
            assembler: Assembler::default(),
            last: BTreeMap::new(),
            first_ns: None,
            open: true,
        }
    }
}

impl Viewer<'_> {
    fn event(&mut self, event: &Event) {
        let (Event::Message(Message {
            time_ns, header, ..
        })
        | Event::Incomplete {
            time_ns, header, ..
        }
        | Event::Announced { time_ns, header }) = event;
        if !self.open || !(self.pgns.is_empty() || self.pgns.contains(&header.pgn)) {
            return;
        }
        let start = self.start(*time_ns, header);
        let (json, text) = match event {
            Event::Announced { .. } => return,
            Event::Message(message) => {
                let key = (header.pgn, header.source, header.destination);
                let last = self.last.insert(key, message.data.clone());
                if self.changes && last.as_ref() == Some(&message.data) {
                    return;
                }
                self.message(message, &start)
            }
            Event::Incomplete {
                missing,
                packets,
                reason,
                ..
            } => {
                // The next complete one is a change.
                self.last
                    .remove(&(header.pgn, header.source, header.destination));
                let mut json = header_json(*time_ns, header);
                json["incomplete"] = json!({
                    "reason": reason,
                    "missing_packets": missing,
                    "packets": packets,
                });
                let numbers: Vec<_> = missing.iter().map(u8::to_string).collect();
                let which = match numbers.len() {
                    0 => String::new(),
                    1 => format!(", packet {} of {packets} is missing", numbers[0]),
                    _ => format!(", packets {} of {packets} are missing", numbers.join(", ")),
                };
                (json, format!("{start}incomplete: {reason}{which}\n"))
            }
        };
        self.open = output::print_now(&Report::Live { json, text }, self.json);
    }

    /// Time, devices and message, which start every line.
    fn start(&self, time_ns: u64, header: &Header) -> String {
        let since = time_ns.saturating_sub(self.first_ns.unwrap_or(time_ns)) / 1000;
        let to = header
            .destination
            .map_or("  ".into(), |to| format!("{to:02X}"));
        format!(
            "{:>5}.{:06}  {:02X} {to}  {:<6}  ",
            since / 1_000_000,
            since % 1_000_000,
            header.source,
            header.pgn
        )
    }

    fn message(&self, message: &Message, start: &str) -> (Value, String) {
        let mut json = header_json(message.time_ns, &message.header);
        json["data"] = hex(&message.data).into();
        let pgn = message.header.pgn;
        if [j1939::ACTIVE_FAULTS, j1939::PREVIOUS_FAULTS].contains(&pgn)
            && let Some(faults) = j1939::faults(&message.data)
        {
            let kind = match pgn {
                j1939::ACTIVE_FAULTS => "active",
                _ => "previous",
            };
            json["faults"] = self.faults_json(&faults, kind);
            return (json, self.faults_text(&faults, kind, start));
        }
        let definitions = self.table.of(pgn);
        if definitions.is_empty() {
            let text = format!("{start}unknown: {}\n", spaced(&message.data));
            return (json, text);
        }
        let mut text = String::new();
        let mut parameters = Vec::new();
        for definition in definitions {
            let value = definition.value(&message.data);
            let (state, shown) = match value {
                Reading::Number(number) => {
                    let number = definition.format(number);
                    ("ok", format!("{number} {}", definition.unit))
                }
                Reading::NotAvailable => ("not_available", "not available".into()),
                Reading::Error => ("error", "the device reports an error".into()),
                Reading::Reserved => ("reserved", "reserved code".into()),
                Reading::Missing => ("missing", "the message is too short".into()),
            };
            text += &format!(
                "{start}{} (SPN {}): {shown}{}\n",
                definition.name,
                definition.spn,
                note(definition)
            );
            parameters.push(json!({
                "spn": definition.spn,
                "name": definition.name,
                "state": state,
                "value": match value {
                    Reading::Number(number) => Some(number),
                    _ => None,
                },
                "unit": definition.unit,
                "verified": definition.is_verified(),
                "sources": definition.sources,
            }));
        }
        json["parameters"] = parameters.into();
        (json, text)
    }

    fn faults_json(&self, faults: &Faults, kind: &str) -> Value {
        let lamps: Value = faults
            .lamps
            .iter()
            .map(|(name, lamp)| (name.replace(' ', "_"), Value::from(lamp_text(*lamp))))
            .collect();
        let list: Vec<_> = faults
            .faults
            .iter()
            .map(|fault| {
                json!({
                    "spn": fault.spn,
                    "name": self.table.name(fault.spn),
                    "fmi": fault.fmi,
                    "meaning": fault.failure(),
                    "occurrences": fault.occurrences,
                    "ambiguous_spn": fault.ambiguous_spn,
                })
            })
            .collect();
        json!({ "kind": kind, "lamps": lamps, "list": list })
    }

    fn faults_text(&self, faults: &Faults, kind: &str, start: &str) -> String {
        let lamps: Vec<_> = faults
            .lamps
            .iter()
            .filter(|(_, lamp)| matches!(lamp, Lamp::On | Lamp::Error))
            .map(|(name, lamp)| format!("{name} lamp {}", lamp_text(*lamp)))
            .collect();
        let lamps = if lamps.is_empty() {
            String::new()
        } else {
            format!(", {}", lamps.join(", "))
        };
        let mut text = match faults.faults.len() {
            0 => format!("{start}no {kind} faults{lamps}\n"),
            1 => format!("{start}1 {kind} fault{lamps}\n"),
            count => format!("{start}{count} {kind} faults{lamps}\n"),
        };
        for fault in &faults.faults {
            let name = self.table.name(fault.spn).unwrap_or("unknown parameter");
            let times = match fault.occurrences {
                None => String::new(),
                Some(1) => ", once".into(),
                Some(count) => format!(", {count} times"),
            };
            let old = if fault.ambiguous_spn {
                ", with an old numbering: the SPN can be another one"
            } else {
                ""
            };
            text += &format!(
                "{start}  SPN {} FMI {}: {name}, {}{times}{old}\n",
                fault.spn,
                fault.fmi,
                fault.failure()
            );
        }
        text
    }
}

fn lamp_text(lamp: Lamp) -> &'static str {
    match lamp {
        Lamp::Off => "off",
        Lamp::On => "on",
        Lamp::Error => "error",
        Lamp::NotAvailable => "not_available",
    }
}

fn header_json(time_ns: u64, header: &Header) -> Value {
    json!({
        "time_us": time_ns / 1000,
        "source": header.source,
        "destination": header.destination,
        "priority": header.priority,
        "pgn": header.pgn,
    })
}
