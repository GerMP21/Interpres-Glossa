// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The `lora` commands. None of them can make the board transmit.

use std::{fmt::Write as _, time::Duration};

use clap::Subcommand;
use interpres_client::{
    ApiError, Client, ErrorCode, LiveStream, LoraBoard, LoraCapture, LoraMessage, LoraReading,
    LoraRequest, LoraTransmission, StreamRecord,
};
use interpres_common::{
    lora::{is_node, node_text, radio_text},
    sensors::value_text,
};
use serde_json::{Value, json};

use crate::{
    can::ended,
    notice,
    output::{self, Exit, Report},
    radio::duration,
    sensors::clock,
    uart::until,
};

#[derive(Subcommand)]
pub enum Lora {
    /// Ask a board for its state: region, settings and whether it transmits by itself.
    ///
    /// This sends a few bytes through the port, so choose the one of the board.
    Show {
        /// Serial port of the board from `bridges`, such as `cp210x-usb1-3/uart0`.
        bus: String,
    },
    /// Read what the nodes of the mesh measure. Only the ones that you name with `--save`
    /// go to the session.
    ///
    /// This sends a few bytes through the port, so choose the one of the board.
    Sensors {
        /// Serial port of the board from `bridges`, such as `cp210x-usb1-3/uart0`.
        bus: String,
        /// Node to save, as it is shown, such as `!a1b2c3d4`. The `!` can be missing. It
        /// can be repeated.
        #[arg(long, value_parser = node)]
        save: Vec<String>,
        /// How long, such as 5m or 2h, up to 24h.
        #[arg(long, value_parser = duration, default_value = "30m")]
        time: u32,
    },
}

/// Reads an identifier, also without its first sign, which means something for a shell.
fn node(text: &str) -> Result<String, String> {
    let node = format!("!{}", text.trim_start_matches('!').to_ascii_lowercase());
    if is_node(&node) {
        return Ok(node);
    }
    Err("write its identifier as it is shown, such as a1b2c3d4".into())
}

pub async fn execute(client: &Client, command: &Lora, json: bool) -> Result<Report, ApiError> {
    match command {
        Lora::Show { bus } => {
            notice::acquire(client, bus).await?;
            Ok(Report::LoraBoard(client.lora_describe(bus).await?))
        }
        Lora::Sensors { bus, save, time } => {
            let request = LoraRequest {
                seconds: *time,
                saved: save.clone(),
            };
            receive(client, bus, request, json).await
        }
    }
}

/// Shows every message until the time ends. Ctrl+C stops it, and what was saved stays.
async fn receive(
    client: &Client,
    bus: &str,
    request: LoraRequest,
    json: bool,
) -> Result<Report, ApiError> {
    notice::acquire(client, bus).await?;
    if request.saved.is_empty() {
        eprintln!("note: nothing is saved. Name your nodes with --save, as they are shown here.");
    }
    let (started, mut stream) = tokio::select! {
        started = client.lora_receive(bus, request) => started?,
        _ = tokio::signal::ctrl_c() => {
            client.lora_stop(bus).await?;
            return Ok(Report::Ended(Exit::Bus));
        }
    };
    if let Some(warning) = warning(&started.board) {
        eprintln!("{warning}");
    }
    loop {
        let record = tokio::select! {
            record = stream.next() => record?,
            _ = tokio::signal::ctrl_c() => {
                client.lora_stop(bus).await?;
                continue;
            }
        };
        match record {
            Some(StreamRecord::End { .. }) | None => break,
            Some(record) => {
                if let Some(report) = live(record)?
                    && !output::print_now(&report, json)
                {
                    client.lora_stop(bus).await?;
                }
            }
        }
    }
    let capture = client.lora_result(bus).await?;
    let good = capture.complete;
    output::print_now(&Report::LoraNodes(capture), json);
    Ok(Report::Ended(if good { Exit::Success } else { Exit::Bus }))
}

/// Shows the nodes that another computer saves.
pub async fn follow(
    bus: &str,
    mut stream: LiveStream,
    time: Option<Duration>,
    json: bool,
) -> Result<(), ApiError> {
    until(time, async || match stream.next().await? {
        Some(StreamRecord::End { reason }) => Err(ended(bus, &reason)),
        None => Ok(false),
        Some(record) => Ok(live(record)?.is_none_or(|report| output::print_now(&report, json))),
    })
    .await
}

/// What to know about a board before using it.
fn warning(board: &LoraBoard) -> Option<&'static str> {
    if board.region.is_empty() {
        return Some(
            "warning: the board has no region. Choose the one of your country with the \
             application of Meshtastic. Interpres changes nothing in it.",
        );
    }
    match board.transmission {
        LoraTransmission::On => Some(
            "warning: this board transmits by itself, as part of its mesh. Never let it do it \
             without its antenna. To turn it off, use the LoRa settings of the application of \
             Meshtastic.",
        ),
        LoraTransmission::Off => None,
        LoraTransmission::Unknown => {
            Some("warning: the board did not say whether it transmits by itself.")
        }
    }
}

/// What a record says, if it says something.
fn live(record: StreamRecord) -> Result<Option<Report>, ApiError> {
    match record {
        StreamRecord::Data { time_ns, data, .. } => {
            let message = LoraMessage::decode(&data).map_err(|error| {
                let message = format!("A message was not understood: {error}");
                let action = "Install the same version of the daemon and this program.";
                ApiError::new(ErrorCode::Internal, message, action)
            })?;
            Ok(Some(Report::Live {
                json: message_json(time_ns, &message),
                text: message_text(time_ns, &message),
            }))
        }
        StreamRecord::Loss(losses) => {
            eprintln!("warning: {} messages were not shown", losses.client);
            Ok(None)
        }
        _ => Ok(None),
    }
}

fn message_json(time_ns: u64, message: &LoraMessage) -> Value {
    json!({
        "time_us": time_ns / 1000,
        "board": message.board.as_ref().map(board_json),
        "reading": message.reading,
    })
}

/// How a message arrived.
fn signal(own: &LoraReading) -> String {
    let mut parts = Vec::new();
    if own.own {
        parts.push("this board".to_owned());
    }
    match own.hops {
        Some(0) => {}
        Some(1) => parts.push("repeated by 1 node".into()),
        Some(hops) => parts.push(format!("repeated by {hops} nodes")),
        None if own.own => {}
        None => parts.push("not known whether it was repeated".into()),
    }
    if let Some(level) = own.level_dbm {
        // It is not the one of the node then.
        let last = if own.hops == Some(0) {
            ""
        } else {
            " from the last one"
        };
        parts.push(format!("{level} dBm{last}"));
    }
    if own.through_internet {
        parts.push("through the Internet".into());
    }
    parts.join(", ")
}

fn message_text(time_ns: u64, message: &LoraMessage) -> String {
    let time = clock(time_ns);
    if let Some(board) = &message.board {
        let state = warning(board).unwrap_or("it does not transmit, by its settings");
        return format!("{time}  the settings of the board changed: {state}\n");
    }
    let Some(own) = &message.reading else {
        return format!("{time}  other traffic of the mesh\n");
    };
    let values = own.values.iter();
    let values = values.map(|value| format!("{} {}", value.name, value_text(value)));
    let mut text = format!(
        "{time}  {:<24}  {}",
        node_text(&own.node, &own.name),
        values.collect::<Vec<_>>().join(", ")
    );
    let signal = signal(own);
    if !signal.is_empty() {
        let _ = write!(text, "  ({signal})");
    }
    if own.saved {
        text.push_str("  [saved]");
    }
    text.push('\n');
    text
}

fn known(text: &str) -> Option<&str> {
    (!text.is_empty()).then_some(text)
}

pub fn board_json(board: &LoraBoard) -> Value {
    let number = |number: u32| (number > 0).then_some(number);
    json!({
        "node": board.node,
        "firmware": known(&board.firmware),
        "role": known(&board.role),
        "region": known(&board.region),
        "preset": known(&board.preset),
        "bandwidth_khz": number(board.bandwidth_khz),
        "spread_factor": number(board.spread_factor),
        "coding_rate": number(board.coding_rate),
        "slot": number(board.slot),
        "frequency_mhz": (board.frequency_mhz > 0.0).then_some(board.frequency_mhz),
        "transmission": board.transmission,
    })
}

pub fn board_text(board: &LoraBoard) -> String {
    let or = |text: &str, other: &str| known(text).unwrap_or(other).to_owned();
    let transmission = match board.transmission {
        LoraTransmission::On => "on: it transmits by itself, as part of its mesh",
        LoraTransmission::Off => "off, by its settings",
        LoraTransmission::Unknown => "not known: the board did not say it",
    };
    let mut text = String::new();
    for (name, value) in [
        ("Node", board.node.clone()),
        ("Firmware", or(&board.firmware, "not known")),
        ("Role", or(&board.role, "not known")),
        (
            "Region",
            or(
                &board.region,
                "not set: choose it with the application of Meshtastic",
            ),
        ),
        ("Radio", or(&radio_text(board), "not known")),
        ("Transmission", transmission.into()),
    ] {
        // Writing to a `String` cannot fail.
        let _ = writeln!(text, "{name:<13} {value}");
    }
    if board.transmission != LoraTransmission::Off {
        text.push_str("\nNever let it transmit without its antenna, which damages the radio.\n");
    }
    text
}

pub fn capture_json(capture: &LoraCapture) -> Value {
    json!({
        "session": capture.session,
        "file": known(&capture.file),
        "board": board_json(&capture.board),
        "seconds": capture.request.seconds,
        "chosen": capture.request.saved,
        "complete": capture.complete,
        "nodes": capture.nodes,
        "saved": capture.saved,
        "not_chosen": capture.not_chosen,
        "others": capture.others,
        "damaged": capture.damaged,
        "not_stored": capture.not_stored,
        "sha256": known(&capture.sha256),
        "problem": known(&capture.problem),
        "action": known(&capture.action),
    })
}

pub fn capture_text(capture: &LoraCapture) -> String {
    let state = if capture.complete { "" } else { "INCOMPLETE: " };
    let mut text = format!("\n{state}{} messages saved.\n", capture.saved);
    if !capture.problem.is_empty() {
        let _ = writeln!(text, "{}. {}", capture.problem, capture.action);
    }
    if capture.saved + capture.not_chosen == 0 {
        text.push_str(
            "No node said what it measures. They usually do it every 30 minutes, so this does \
             not mean that they are off.\n",
        );
    }
    for (count, what) in [
        (capture.not_chosen, "of nodes that you did not choose"),
        (capture.others, "of something else in the mesh"),
        (capture.damaged, "damaged and discarded"),
        (capture.not_stored, "that did not reach the disk"),
    ] {
        if count > 0 {
            let _ = writeln!(text, "{count} more {what}.");
        }
    }
    let chosen = capture.request.saved.iter();
    for node in chosen.filter(|node| capture.nodes.iter().all(|own| own.node != **node)) {
        let _ = writeln!(
            text,
            "{node} was not heard since you chose it. Nodes usually send every 30 minutes."
        );
    }
    for own in &capture.nodes {
        let name = node_text(&own.node, &own.name);
        let _ = writeln!(text, "\n{name}  {} messages", own.messages);
        let limits = own.last.iter().zip(own.lowest.iter().zip(&own.highest));
        for (last, (lowest, highest)) in limits {
            let _ = writeln!(
                text,
                "  {:<16} last {}, from {} to {}",
                last.name,
                value_text(last),
                value_text(lowest),
                value_text(highest)
            );
        }
        if own.repeated > 0 {
            let _ = writeln!(text, "  {} repeated by other nodes", own.repeated);
        }
    }
    if !capture.file.is_empty() {
        let _ = writeln!(
            text,
            "\nFile     {} of the session {}\nSHA-256  {}",
            capture.file, capture.session, capture.sha256
        );
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_node_is_read_with_or_without_its_sign() {
        for text in ["!a1b2c3d4", "a1b2c3d4", "A1B2C3D4"] {
            assert_eq!(node(text).as_deref(), Ok("!a1b2c3d4"));
        }
        for text in ["", "!", "Roof", "a1b2c3d", "a1b2c3d4e"] {
            assert!(node(text).is_err(), "{text}");
        }
    }

    #[test]
    fn a_silent_node_is_not_called_off() {
        let mut capture = LoraCapture {
            complete: true,
            ..LoraCapture::default()
        };
        capture.request.saved = vec!["!a1b2c3d4".into()];
        let text = capture_text(&capture);
        assert!(text.contains("does not mean that they are off"), "{text}");
        assert!(text.contains("!a1b2c3d4 was not heard since"), "{text}");
    }

    #[test]
    fn a_board_says_whether_it_transmits() {
        let mut board = LoraBoard {
            node: "!11111111".into(),
            transmission: LoraTransmission::On,
            ..LoraBoard::default()
        };
        assert!(board_text(&board).contains("it transmits by itself"));
        assert!(
            board_text(&board).contains("not set: choose it with the application of Meshtastic")
        );
        assert_eq!(board_json(&board)["region"], Value::Null);
        board.transmission = LoraTransmission::Off;
        assert!(!board_text(&board).contains("antenna"));
        assert_eq!(board_json(&board)["transmission"], "off");
    }

    #[test]
    fn the_signal_of_a_repeated_message_is_not_the_one_of_its_node() {
        let mut own = LoraReading {
            level_dbm: Some(-97),
            hops: Some(0),
            ..LoraReading::default()
        };
        assert_eq!(signal(&own), "-97 dBm");
        own.hops = Some(2);
        assert_eq!(
            signal(&own),
            "repeated by 2 nodes, -97 dBm from the last one"
        );
    }
}
