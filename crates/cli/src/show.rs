// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `session show`: with what a session was recorded.

use std::fmt::Write as _;

use interpres_client::{ApiError, Client, ErrorCode, RS232_MV, RS485_MV, SessionState};
use interpres_common::session::{METADATA, Metadata, UsedBridge, UsedBus, parse_metadata};
use serde_json::json;

use crate::output::Report;

const UNKNOWN: &str = "not recorded";

/// Shows a session, or the newest one.
pub async fn show(client: &Client, id: Option<&str>) -> Result<Report, ApiError> {
    let id = match id {
        Some(id) => id.to_owned(),
        None => {
            let newest = client.sessions().await?.into_iter().next();
            let none = "There are no sessions";
            let action = "The first operation on a bus starts one.";
            newest
                .ok_or_else(|| ApiError::new(ErrorCode::Unsupported, none, action))?
                .id
        }
    };
    let text = client.session_metadata(&id).await?;
    let metadata = parse_metadata(&text, METADATA).map_err(|error| {
        let action = "Use the same version of both programs.";
        ApiError::new(ErrorCode::Internal, error.to_string(), action)
    })?;
    Ok(Report::Live {
        json: json!(metadata),
        text: describe(&metadata),
    })
}

fn describe(metadata: &Metadata) -> String {
    let known = |value: Option<&String>| value.map_or(UNKNOWN, String::as_str).to_owned();
    let computer = metadata.computer.as_ref();
    let count = |value: Option<u64>| value.map_or(UNKNOWN.into(), |n| n.to_string());
    let state = match metadata.state {
        SessionState::Open => "open, so its counters are behind",
        SessionState::Closed => "closed",
        SessionState::Interrupted => "interrupted",
        SessionState::Unreadable => "unreadable",
    };
    let flags: Vec<_> = metadata
        .flags
        .iter()
        .map(|(name, state)| format!("{name} {state}"))
        .collect();
    let mut rows = vec![
        ("State", state.to_owned()),
        ("Started", metadata.started.clone()),
        ("Ended", metadata.ended.clone().unwrap_or_default()),
        ("Operations", metadata.operations.to_string()),
        ("Losses", metadata.losses.to_string()),
        ("Writes", count(metadata.writes)),
        ("Requests sent", count(metadata.requests)),
        ("Opened by", known(metadata.client.as_ref())),
        ("Computer", known(computer.and_then(|c| c.model.as_ref()))),
        ("Kernel", known(computer.and_then(|c| c.kernel.as_ref()))),
        (
            "Architecture",
            known(computer.and_then(|c| c.architecture.as_ref())),
        ),
        ("Interpres", metadata.program_version.clone()),
        ("API", known(metadata.api_version.as_ref())),
        (
            "Flags",
            if flags.is_empty() {
                UNKNOWN.into()
            } else {
                flags.join(", ")
            },
        ),
    ];
    if metadata.describes_equipment() {
        rows.extend(metadata.bridges.iter().map(|b| ("Bridge", bridge(b))));
        rows.extend(metadata.buses.iter().map(|b| ("Bus", bus(b))));
    } else {
        rows.push(("Bridges", UNKNOWN.into()));
    }
    let mut text = metadata.id.clone();
    if !metadata.name.is_empty() {
        let _ = write!(text, "  {}", metadata.name);
    }
    text.push('\n');
    for (name, value) in rows.iter().filter(|(_, value)| !value.is_empty()) {
        let _ = writeln!(text, "  {name:<15}{value}");
    }
    text
}

fn bridge(bridge: &UsedBridge) -> String {
    let mut text = bridge.id.clone();
    if let Some(model) = &bridge.model {
        let _ = write!(text, ", {model}");
    }
    if let (Some(vendor), Some(product)) = (&bridge.vendor, &bridge.product) {
        let _ = write!(text, ", USB {vendor}:{product}");
    }
    match bridge.serial.as_deref() {
        None => text += ", serial number not recorded",
        Some("") => text += ", without a serial number",
        Some(serial) => {
            let _ = write!(text, ", serial {serial}");
        }
    }
    text
}

fn bus(bus: &UsedBus) -> String {
    let mut text = bus.id.clone();
    match bus.voltage_mv {
        None => {}
        Some(RS232_MV) => text += ", RS-232 declared",
        Some(RS485_MV) => text += ", RS-485 declared",
        Some(millivolts) => {
            let _ = write!(text, ", {} V declared", f64::from(millivolts) / 1000.0);
        }
    }
    for (name, value) in &bus.settings {
        let value = value.as_str().map_or(value.to_string(), str::to_owned);
        let _ = write!(text, ", {name} {value}");
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(kind: &str) -> String {
        let samples = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/data/sessions");
        let path = format!("{samples}/{kind}/20261223-093000/{METADATA}");
        let text = std::fs::read_to_string(path).expect("it exists");
        describe(&parse_metadata(&text, METADATA).expect("it is valid"))
    }

    #[test]
    fn the_equipment_is_shown_and_what_is_missing_too() {
        let text = sample("complete");
        for line in [
            "  Bridge         mcp2221-0001, MCP2221, USB 04d8:00dd, serial 0001\n",
            "  Bridge         candlelight-usb1-3, candleLight, USB 1d50:606f, without a serial \
             number\n",
            "  Bus            mcp2221-0001/i2c, 3.3 V declared, clock_hz 400000\n",
            "  Flags          can_listen off, usb_bridges on\n",
            "  Writes         1\n",
        ] {
            assert!(text.contains(line), "{line}{text}");
        }
        assert!(!text.contains(UNKNOWN));
        let old = sample("format-1");
        for name in ["Computer", "Bridges", "Flags", "Writes", "Opened by"] {
            let line = format!("  {name:<15}{UNKNOWN}\n");
            assert!(old.contains(&line), "{line}{old}");
        }
    }
}
