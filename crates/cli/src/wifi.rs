// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The `wifi` commands. There is none to connect or change a network.

use std::{fmt::Write as _, time::Duration};

use clap::Subcommand;
use interpres_client::{
    ApiError, Client, ErrorCode, RadioState, WifiNetwork, WifiScan, WifiStatus,
};
use serde_json::{Value, json};

use crate::{
    output::{self, Report},
    uart::{seconds, until},
};

#[derive(Subcommand)]
pub enum Wifi {
    /// Show the WiFi interfaces and what they are connected to.
    Status,
    /// Show the networks that are heard here. The connection does not change.
    Scan {
        /// Interface, such as `wlan0`. Without this, the first one.
        #[arg(long, value_name = "NAME", default_value = "")]
        interface: String,
    },
    /// Follow the signal of an access point, for example while moving an antenna.
    Watch {
        /// Address of the access point from `wifi scan`. Without this, the connected one.
        #[arg(default_value = "")]
        bssid: String,
        /// Interface, such as `wlan0`. Without this, the first one.
        #[arg(long, value_name = "NAME", default_value = "")]
        interface: String,
        /// Time between readings.
        #[arg(long, value_name = "SECONDS", default_value = "1", value_parser = seconds)]
        every: Duration,
        /// Stop after this many seconds. Without this, until Ctrl+C.
        #[arg(long, value_name = "SECONDS", value_parser = seconds)]
        seconds: Option<Duration>,
    },
}

pub async fn execute(client: &Client, command: &Wifi, json: bool) -> Result<Report, ApiError> {
    match command {
        Wifi::Status => {
            let all = client.wifi_status().await?;
            Ok(Report::Live {
                text: all.iter().map(status_text).collect(),
                json: all.iter().map(status_json).collect(),
            })
        }
        Wifi::Scan { interface } => {
            let scan = client.wifi_scan(interface).await?;
            if !scan.fresh {
                eprintln!("warning: there is no new scan: {}", scan.note);
            }
            Ok(Report::Live {
                text: scan_text(&scan),
                json: json!({
                    "interface": scan.interface,
                    "fresh": scan.fresh,
                    "note": (!scan.note.is_empty()).then_some(&scan.note),
                    "networks": scan.networks.iter().map(network_json).collect::<Vec<_>>(),
                }),
            })
        }
        Wifi::Watch {
            bssid,
            interface,
            every,
            seconds,
        } => {
            let start = tokio::time::Instant::now();
            let mut ticks = tokio::time::interval(*every);
            ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            until(*seconds, async || {
                ticks.tick().await;
                let since = start.elapsed().as_secs_f64();
                let (json_value, text) = match client.wifi_signal(interface, bssid).await {
                    Ok(network) => (network_json(&network), signal_text(&network)),
                    // It can come back while the antenna moves.
                    Err(error) if error.code == ErrorCode::NoResponse => {
                        (Value::Null, "not heard".into())
                    }
                    Err(error) => return Err(error),
                };
                let report = Report::Live {
                    json: json!({ "seconds": since, "network": json_value }),
                    text: format!("{since:>7.0} s  {text}\n"),
                };
                Ok(output::print_now(&report, json))
            })
            .await?;
            Ok(Report::Nothing)
        }
    }
}

fn network_json(network: &WifiNetwork) -> Value {
    json!({
        "name": network.name,
        "ssid": network.ssid,
        "bssid": network.bssid,
        "frequency_mhz": network.frequency_mhz,
        "channel": (network.channel != 0).then_some(network.channel),
        "band": (!network.band.is_empty()).then_some(&network.band),
        "security": network.security,
        "strength_percent": network.strength_percent,
        "age_s": network.age_known.then_some(network.age_s),
        "signal_dbm": network.signal_known.then_some(network.signal_dbm),
        "signal_age_ms": network.signal_known.then_some(network.signal_age_ms),
        "connected": network.connected,
    })
}

fn status_json(status: &WifiStatus) -> Value {
    json!({
        "interface": (!status.interface.is_empty()).then_some(&status.interface),
        "state": status.state,
        "action": (!status.action.is_empty()).then_some(&status.action),
        "connected": status.connected,
        "network": status.connected.then(|| network_json(&status.network)),
        "bitrate_kbps": status.connected.then_some(status.bitrate_kbps),
    })
}

fn signal_text(network: &WifiNetwork) -> String {
    let percent = format!("{:>3} %", network.strength_percent);
    if network.signal_known {
        format!("{percent}  {:>4} dBm", network.signal_dbm)
    } else {
        format!("{percent}     - dBm")
    }
}

fn place(network: &WifiNetwork) -> String {
    if network.channel == 0 {
        format!("{} MHz", network.frequency_mhz)
    } else {
        format!("channel {} ({})", network.channel, network.band)
    }
}

fn name(network: &WifiNetwork) -> &str {
    if network.name.is_empty() {
        "(hidden)"
    } else {
        &network.name
    }
}

fn status_text(status: &WifiStatus) -> String {
    let state = match status.state {
        RadioState::On if status.connected => "connected",
        RadioState::On => "not connected",
        RadioState::Off => "off",
        RadioState::Blocked => "blocked",
        RadioState::Missing => "no WiFi interface",
        RadioState::NoService => "NetworkManager is not running",
    };
    let mut text = if status.interface.is_empty() {
        format!("{state}\n")
    } else {
        format!("{}: {state}\n", status.interface)
    };
    // Writing to a `String` cannot fail.
    if !status.action.is_empty() {
        let _ = writeln!(text, "  {}", status.action);
    }
    if status.connected {
        let network = &status.network;
        let _ = writeln!(text, "  Network   {}", name(network));
        let _ = writeln!(text, "  BSSID     {}", network.bssid);
        let _ = writeln!(text, "  Channel   {}", place(network));
        let _ = writeln!(text, "  Signal    {}", signal_text(network).trim_start());
        let _ = writeln!(text, "  Security  {}", network.security);
    }
    text
}

fn scan_text(scan: &WifiScan) -> String {
    if scan.networks.is_empty() {
        return "No network was heard.\n".into();
    }
    let mut text = String::from("BSSID              Signal           Seen  Channel  Network\n");
    for network in &scan.networks {
        let age = if network.age_known {
            format!("{} s", network.age_s)
        } else {
            "-".into()
        };
        let channel = match network.channel {
            0 => network.frequency_mhz.to_string(),
            channel => channel.to_string(),
        };
        let connected = if network.connected { "  connected" } else { "" };
        let _ = writeln!(
            text,
            "{}  {}  {age:>6}  {channel:>7}  {}  [{}]{connected}",
            network.bssid,
            signal_text(network),
            name(network),
            network.security,
        );
    }
    text
}
