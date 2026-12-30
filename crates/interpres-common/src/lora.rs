// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What LoRa nodes measure: the lines of the program that reads the board, and the files
//! of the sessions. It touches no hardware.
//!
//! That program has another license, so only the form of its lines is known here.

use std::io::{self, BufRead, Write};

use interpres_client::{
    LoraBoard, LoraMessage, LoraReading, LoraSummary, LoraTransmission, SensorValue,
};
use jiff::{Timestamp, tz::TimeZone};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::sensors::keep;

/// Longest text of a line that is kept, in characters.
const LONGEST: usize = 48;
/// More values than any message has.
const MOST_VALUES: usize = 32;

/// A line of the program.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// The settings of the board, or what a node measured, or something else.
    Message(Box<LoraMessage>),
    /// A message that was not whole.
    Damaged,
    /// The last line, with the reason.
    Ended(String),
}

/// Whether it can be the identifier of a node.
#[must_use]
pub fn is_node(text: &str) -> bool {
    let digits = text.strip_prefix('!');
    digits.is_some_and(|digits| {
        digits.len() == 8
            && digits
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    })
}

fn text(line: &Value, name: &str) -> String {
    let text = line[name].as_str().unwrap_or_default();
    let clean = text.chars().filter(|c| !c.is_control());
    clean.take(LONGEST).collect()
}

fn number(line: &Value, name: &str) -> Option<u32> {
    line[name].as_u64().and_then(|value| value.try_into().ok())
}

/// The identifier of a line, which has to be valid.
fn node(line: &Value) -> Result<String, String> {
    let node = text(line, "node");
    if is_node(&node) {
        return Ok(node);
    }
    Err("it does not say of which node it is".into())
}

/// Understands a line of the program. Nothing is saved yet.
///
/// # Errors
///
/// Fails if it is not one.
pub fn parse(line: &str) -> Result<Event, String> {
    let line: Value = serde_json::from_str(line).map_err(|_| "it is not a line of the reader")?;
    Ok(match line["event"].as_str() {
        Some("board") => Event::Message(Box::new(LoraMessage {
            board: Some(board(&line)?),
            reading: None,
        })),
        Some("telemetry") => Event::Message(Box::new(LoraMessage {
            board: None,
            reading: Some(reading(&line)?),
        })),
        Some("other") => Event::Message(Box::default()),
        Some("damaged") => Event::Damaged,
        Some("end") => Event::Ended(text(&line, "reason")),
        _ => return Err("its event is unknown".into()),
    })
}

fn board(line: &Value) -> Result<LoraBoard, String> {
    let region = text(line, "region");
    Ok(LoraBoard {
        node: node(line)?,
        firmware: text(line, "firmware"),
        role: text(line, "role"),
        preset: text(line, "preset"),
        bandwidth_khz: number(line, "bandwidth_khz").unwrap_or_default(),
        spread_factor: number(line, "spread_factor").unwrap_or_default(),
        coding_rate: number(line, "coding_rate").unwrap_or_default(),
        slot: number(line, "slot").unwrap_or_default(),
        frequency_mhz: line["frequency_mhz"].as_f64().unwrap_or_default(),
        transmission: match line["transmits"].as_bool() {
            None => LoraTransmission::Unknown,
            // Without a region the firmware does not transmit.
            Some(on) if on && !region.is_empty() => LoraTransmission::On,
            Some(_) => LoraTransmission::Off,
        },
        region,
    })
}

fn reading(line: &Value) -> Result<LoraReading, String> {
    let mut values = Vec::new();
    for own in line["values"].as_array().into_iter().flatten() {
        let value = own["value"].as_f64().filter(|value| value.is_finite());
        values.push(SensorValue {
            name: text(own, "name"),
            value: value.ok_or("a value is not a number")?,
            unit: text(own, "unit"),
        });
    }
    if values.is_empty() || values.len() > MOST_VALUES {
        return Err("it has no values".into());
    }
    let level = line["level_dbm"].as_i64();
    Ok(LoraReading {
        node: node(line)?,
        name: text(line, "name"),
        own: line["own"] == true,
        values,
        level_dbm: level.and_then(|level| level.try_into().ok()),
        over_noise_db: line["over_noise_db"].as_f64(),
        hops: number(line, "hops"),
        through_internet: line["through_internet"] == true,
        board_time: number(line, "board_time"),
        saved: false,
    })
}

/// One line of a file.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Stored {
    /// When it reached this computer, with the offset of the zone.
    pub time: String,
    /// When the board received it, by its own clock, or `null` if it has none.
    pub board_time: Option<String>,
    pub node: String,
    /// `null` if it gave none.
    pub name: Option<String>,
    pub values: Vec<SensorValue>,
    pub level_dbm: Option<i32>,
    pub over_noise_db: Option<f64>,
    /// Nodes that repeated it, or `null` if it does not say it.
    pub hops: Option<u32>,
    pub through_internet: bool,
}

/// Writes what a chosen node measured. Any other is not written.
///
/// # Errors
///
/// Fails if it cannot be written.
pub fn write(output: &mut impl Write, time_ns: u64, message: &LoraMessage) -> io::Result<()> {
    let Some(own) = message.reading.as_ref().filter(|own| own.saved) else {
        return Ok(());
    };
    let time = Timestamp::from_nanosecond(time_ns.into()).map_err(io::Error::other)?;
    let time = time.to_zoned_datetime(TimeZone::system());
    let stored = Stored {
        time: time.strftime("%Y-%m-%dT%H:%M:%S%.6f%:z").to_string(),
        board_time: own.board_time.and_then(board_time),
        node: own.node.clone(),
        name: Some(own.name.clone()).filter(|name| !name.is_empty()),
        values: own.values.clone(),
        level_dbm: own.level_dbm,
        over_noise_db: own.over_noise_db,
        hops: own.hops,
        through_internet: own.through_internet,
    };
    let mut line = serde_json::to_vec(&stored)?;
    line.push(b'\n');
    output.write_all(&line)
}

fn board_time(seconds: u32) -> Option<String> {
    let time = Timestamp::from_second(seconds.into()).ok()?;
    let time = time.to_zoned_datetime(TimeZone::system());
    Some(time.strftime("%Y-%m-%dT%H:%M:%S%:z").to_string())
}

/// Reads the whole lines of a file and gives each one. Returns the bytes until the end
/// of the last one: what follows was cut.
///
/// # Errors
///
/// Fails if it cannot be read or a whole line is not valid.
pub fn read(input: impl BufRead, each: impl FnMut(Stored)) -> io::Result<u64> {
    crate::sensors::read_lines(input, "nodes", each)
}

/// Takes what a chosen node measured into account.
pub fn summarize(nodes: &mut Vec<LoraSummary>, reading: &LoraReading) {
    let place = nodes.iter().position(|own| own.node == reading.node);
    let place = place.unwrap_or_else(|| {
        nodes.push(LoraSummary {
            node: reading.node.clone(),
            ..LoraSummary::default()
        });
        nodes.len() - 1
    });
    let Some(own) = nodes.get_mut(place) else {
        return;
    };
    if !reading.name.is_empty() {
        own.name.clone_from(&reading.name);
    }
    own.messages = own.messages.saturating_add(1);
    own.repeated += u32::from(reading.hops.is_some_and(|hops| hops > 0));
    for new in &reading.values {
        keep(&mut own.first, new, |_| false);
        keep(&mut own.last, new, |_| true);
        keep(&mut own.lowest, new, |old| new.value < old);
        keep(&mut own.highest, new, |old| new.value > old);
    }
}

/// Name and identifier, for people.
#[must_use]
pub fn node_text(node: &str, name: &str) -> String {
    if name.is_empty() {
        return node.into();
    }
    format!("{name} ({node})")
}

/// The settings of the radio, for people: `LONG_FAST`, or its numbers.
#[must_use]
pub fn radio_text(board: &LoraBoard) -> String {
    let mut parts = Vec::new();
    if !board.preset.is_empty() {
        parts.push(board.preset.clone());
    } else if board.spread_factor > 0 {
        parts.push(format!(
            "{} kHz, SF{}, 4/{}",
            board.bandwidth_khz, board.spread_factor, board.coding_rate
        ));
    }
    if board.frequency_mhz > 0.0 {
        parts.push(format!("{} MHz", board.frequency_mhz));
    } else if board.slot > 0 {
        parts.push(format!("slot {}", board.slot));
    }
    parts.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Both lines are as the reader of the board gives them in its own tests.
    const BOARD: &str = r#"{"bandwidth_khz":null,"coding_rate":null,"event":"board","firmware":"2.7.15.abcdef","frequency_mhz":null,"node":"!11111111","preset":"LONG_FAST","region":"ANZ","role":"CLIENT_MUTE","slot":20,"spread_factor":null,"transmits":true}"#;
    const NODE: &str = r#"{"board_time":1798327458,"event":"telemetry","hops":0,"level_dbm":-97,"name":"Roof","node":"!a1b2c3d4","over_noise_db":6.25,"own":false,"through_internet":false,"values":[{"name":"temperature","unit":"°C","value":21.2},{"name":"humidity","unit":"%","value":40.0}]}"#;

    fn message(line: &str) -> LoraMessage {
        match parse(line) {
            Ok(Event::Message(message)) => *message,
            other => panic!("{other:?}"),
        }
    }

    fn node(line: &str) -> LoraReading {
        message(line).reading.expect("it measures")
    }

    #[test]
    fn the_state_of_a_board_is_understood() {
        let board = |line: &str| message(line).board.expect("its state");
        let own = board(BOARD);
        assert_eq!(
            (own.node.as_str(), own.region.as_str()),
            ("!11111111", "ANZ")
        );
        assert_eq!(own.transmission, LoraTransmission::On);
        assert_eq!(radio_text(&own), "LONG_FAST, slot 20");
        let off = board(&BOARD.replace("true", "false"));
        assert_eq!(off.transmission, LoraTransmission::Off);
        // It is on, but without a region nothing leaves.
        let missing = board(&BOARD.replace("\"ANZ\"", "null"));
        assert_eq!(missing.transmission, LoraTransmission::Off);
        assert!(missing.region.is_empty());
        let unknown = board(&BOARD.replace("true", "null"));
        assert_eq!(unknown.transmission, LoraTransmission::Unknown);
        let manual = LoraBoard {
            bandwidth_khz: 125,
            spread_factor: 11,
            coding_rate: 8,
            frequency_mhz: 915.5,
            ..LoraBoard::default()
        };
        assert_eq!(radio_text(&manual), "125 kHz, SF11, 4/8, 915.5 MHz");
    }

    #[test]
    fn a_node_is_understood() {
        let own = node(NODE);
        assert_eq!(node_text(&own.node, &own.name), "Roof (!a1b2c3d4)");
        assert_eq!(
            (own.values[0].value, own.values[0].unit.as_str()),
            (21.2, "°C")
        );
        assert_eq!(
            (own.level_dbm, own.over_noise_db, own.hops),
            (Some(-97), Some(6.25), Some(0))
        );
        assert!(!own.saved && !own.own && !own.through_internet);
        let unknown = node(&NODE.replace("\"hops\":0", "\"hops\":null"));
        assert_eq!(unknown.hops, None);
    }

    #[test]
    fn what_is_not_known_is_said_without_its_content() {
        assert_eq!(message(r#"{"event":"other"}"#), LoraMessage::default());
        // Even if the other program made a mistake.
        let more = message(r#"{"event":"other","text":"secret","node":"!00000001"}"#);
        assert!(!String::from_utf8_lossy(&more.encode()).contains("secret"));
        let more = message(&NODE.replacen('{', r#"{"latitude":-34.9,"#, 1));
        assert!(!String::from_utf8_lossy(&more.encode()).contains("34.9"));
        assert_eq!(parse(r#"{"event":"damaged"}"#), Ok(Event::Damaged));
        let ended = Event::Ended("restarted".into());
        assert_eq!(parse(r#"{"event":"end","reason":"restarted"}"#), Ok(ended));
    }

    #[test]
    fn a_line_that_is_not_valid_is_rejected() {
        for line in [
            "",
            &NODE[..60],
            r#"{"event":"news"}"#,
            &NODE.replace("!a1b2c3d4", "!A1B2C3D4"),
            &NODE.replace("!a1b2c3d4", "/etc"),
            &NODE.replace("21.2", "null"),
            &NODE.replace("21.2", "\"warm\""),
            &BOARD.replace("!11111111", ""),
        ] {
            assert!(parse(line).is_err(), "{line}");
        }
        let empty = r#"{"event":"telemetry","node":"!a1b2c3d4","values":[]}"#;
        assert!(parse(empty).is_err());
        let long = NODE.replace("Roof", &"\\u0007A".repeat(200));
        assert_eq!(node(&long).name, "A".repeat(LONGEST));
    }

    #[test]
    fn only_a_chosen_node_is_written() {
        let mut message = message(NODE);
        let mut file = Vec::new();
        let time = 1_798_327_458_000_000_000;
        write(&mut file, time, &message).expect("it is written");
        assert!(file.is_empty() && !message.is_shared());
        if let Some(own) = &mut message.reading {
            own.saved = true;
        }
        assert!(message.is_shared());
        for _ in 0..2 {
            write(&mut file, time, &message).expect("it is written");
        }
        let half = file.len() / 2;
        let mut stored = Vec::new();
        // The second one is cut.
        let whole = read(&file[..file.len() - 5], |own| stored.push(own));
        assert_eq!(whole.expect("it is valid"), half as u64);
        assert_eq!((stored.len(), stored[0].node.as_str()), (1, "!a1b2c3d4"));
        assert_eq!(stored[0].name.as_deref(), Some("Roof"));
        let board_time = stored[0].board_time.as_deref().expect("it has a clock");
        assert_eq!(board_time[..19], stored[0].time[..19]);
        file[3] = b'!';
        assert!(read(&file[..], |_| {}).is_err());
    }

    #[test]
    fn a_summary_counts_what_others_repeated() {
        let mut nodes = Vec::new();
        for (value, hops) in [("5", "0"), ("-2", "2"), ("9", "null")] {
            let line = NODE
                .replace("21.2", value)
                .replace("\"hops\":0", &format!("\"hops\":{hops}"));
            summarize(&mut nodes, &node(&line));
        }
        let own = &nodes[0];
        assert_eq!((nodes.len(), own.messages, own.repeated), (1, 3, 1));
        let numbers = [&own.first, &own.last, &own.lowest, &own.highest].map(|v| v[0].value);
        assert_eq!(numbers, [5.0, 9.0, -2.0, 9.0]);
    }
}
