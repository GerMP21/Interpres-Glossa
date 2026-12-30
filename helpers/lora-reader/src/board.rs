// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: GPL-3.0-only

//! What a board says, as lines of JSON for another program. Each line is made here
//! field by field, so nothing passes by accident.

use std::collections::HashMap;

use serde_json::{Value, json};

use crate::messages::{Content, Lora, Packet, Said};

/// Nodes whose name is remembered. A board knows fewer.
const MOST_NAMES: usize = 1000;

/// What to do after something that a board said.
#[derive(Debug, PartialEq)]
pub enum Next {
    Nothing,
    Say(Value),
    /// It restarted before it answered, so it never got the order.
    AskAgain,
    /// It restarted later, and its state may be another one.
    End,
}

/// A board that was asked for its state.
pub struct Board {
    /// The number of the order.
    asked: u32,
    /// Whether its state is whole.
    complete: bool,
    own: u32,
    firmware: Option<String>,
    role: Option<String>,
    lora: Option<Lora>,
    names: HashMap<u32, String>,
}

/// How Meshtastic writes the identifier of a node.
fn identifier(node: u32) -> String {
    format!("!{node:08x}")
}

/// The number that people expect: 21.2, and not 21.200000762939453.
fn number(value: f32) -> Value {
    value
        .to_string()
        .parse::<f64>()
        .map_or(Value::Null, Value::from)
}

impl Board {
    #[must_use]
    pub fn new(asked: u32) -> Self {
        Self {
            asked,
            complete: false,
            own: 0,
            firmware: None,
            role: None,
            lora: None,
            names: HashMap::new(),
        }
    }

    pub fn hear(&mut self, said: Said) -> Next {
        match said {
            Said::Own(node) => self.own = node,
            Said::Firmware(version) => self.firmware = Some(version),
            Said::Role(role) => {
                self.role = Some(role);
                return self.changed();
            }
            Said::Lora(lora) => {
                self.lora = Some(lora);
                return self.changed();
            }
            Said::Name(node, name) => self.name(node, name),
            Said::Complete(number) if number == self.asked => {
                self.complete = true;
                return self.changed();
            }
            Said::Restarted if self.complete => return Next::End,
            Said::Restarted => return Next::AskAgain,
            Said::Packet(packet) => return Next::Say(self.packet(packet)),
            Said::Complete(_) | Said::Other => {}
        }
        Next::Nothing
    }

    fn name(&mut self, node: u32, name: String) {
        if self.names.len() < MOST_NAMES || self.names.contains_key(&node) {
            self.names.insert(node, name);
        }
    }

    /// Somebody can change the settings from another program.
    fn changed(&self) -> Next {
        if !self.complete {
            return Next::Nothing;
        }
        let lora = self.lora.as_ref();
        Next::Say(json!({
            "event": "board",
            "node": identifier(self.own),
            "firmware": self.firmware,
            "role": self.role,
            "region": lora.and_then(|own| own.region.as_deref()),
            "preset": lora.and_then(|own| own.preset.as_deref()),
            "bandwidth_khz": lora.and_then(|own| own.bandwidth_khz),
            "spread_factor": lora.and_then(|own| own.spread_factor),
            "coding_rate": lora.and_then(|own| own.coding_rate),
            "slot": lora.and_then(|own| own.slot),
            "frequency_mhz": lora.and_then(|own| own.frequency_mhz).map(number),
            // Nothing if it did not say it.
            "transmits": lora.map(|own| own.transmits),
        }))
    }

    fn packet(&mut self, packet: Packet) -> Value {
        let values = match packet.content {
            Content::Telemetry(values) => values,
            Content::Name(name) => {
                self.name(packet.from, name);
                return other();
            }
            Content::Other => return other(),
        };
        let own = packet.from == self.own || packet.from == 0;
        let node = if own { self.own } else { packet.from };
        let values = values.into_iter().map(
            |(name, value, unit)| json!({ "name": name, "value": number(value), "unit": unit }),
        );
        json!({
            "event": "telemetry",
            "node": identifier(node),
            "name": self.names.get(&node).filter(|name| !name.is_empty()),
            // The board itself, which nobody had to hear.
            "own": own,
            "values": values.collect::<Vec<_>>(),
            "level_dbm": packet.signal.map(|signal| signal.0),
            "over_noise_db": packet.signal.map(|signal| number(signal.1)),
            "hops": packet.hops,
            "through_internet": packet.through_internet,
            "board_time": packet.time,
        })
    }
}

/// Something of the mesh that is not telemetry. Nobody learns what, nor whose.
#[must_use]
pub fn other() -> Value {
    json!({ "event": "other" })
}

#[must_use]
pub fn damaged() -> Value {
    json!({ "event": "damaged" })
}

/// The last line: `disconnected`, `restarted`, `blocked` if the board does not take what is
/// sent, or an error of the system.
#[must_use]
pub fn ended(reason: &str) -> Value {
    json!({ "event": "end", "reason": reason })
}
