// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The `net` commands.

use std::time::Duration;

use clap::{Args, Subcommand};
use interpres_client::{
    ApiError, Client, LiveStream, NetworkEvent, NetworkPort, NetworkRecord, StreamRecord, lookup,
};
use serde_json::json;

use crate::{
    agent::Agent,
    output::{self, Report, hex},
    uart::{Ending, message, seconds, until},
};

#[derive(Subcommand)]
pub enum Net {
    /// Exchange UDP datagrams.
    #[command(subcommand)]
    Udp(Udp),
    /// Use TCP connections.
    #[command(subcommand)]
    Tcp(Tcp),
}

#[derive(Subcommand)]
pub enum Udp {
    /// Show the datagrams that arrive at a port.
    Listen(Listen),
    /// Send one datagram and show what arrives after it.
    Send {
        /// Destination, such as `192.168.1.50:5005`.
        to: String,
        #[command(flatten)]
        data: Data,
        /// Port of this computer. Without this, the system chooses one.
        #[arg(long, value_name = "PORT", default_value_t = 0)]
        from_port: u16,
        /// How long to wait for answers.
        #[arg(long, value_name = "SECONDS", default_value = "1", value_parser = seconds)]
        seconds: Duration,
        /// Show bytes instead of text.
        #[arg(long)]
        hex: bool,
    },
}

#[derive(Subcommand)]
pub enum Tcp {
    /// Accept connections at a port and show what arrives.
    Listen(Listen),
    /// Connect to a device and show what arrives.
    Connect {
        /// Destination, such as `192.168.1.50:23`.
        to: String,
        /// Show bytes instead of text.
        #[arg(long)]
        hex: bool,
        /// Stop after this many seconds. Without this, until Ctrl+C.
        #[arg(long, value_name = "SECONDS", value_parser = seconds)]
        seconds: Option<Duration>,
    },
    /// Connect to a device, send something once and show what arrives.
    Send {
        /// Destination, such as `192.168.1.50:23`.
        to: String,
        #[command(flatten)]
        data: Data,
        /// How long to wait for an answer.
        #[arg(long, value_name = "SECONDS", default_value = "1", value_parser = seconds)]
        seconds: Duration,
        /// Show bytes instead of text.
        #[arg(long)]
        hex: bool,
    },
}

#[derive(Args)]
pub struct Listen {
    port: u16,
    /// Address or interface of this computer, such as `wlan0`. Without this, all.
    #[arg(long, value_name = "ADDRESS", default_value = "")]
    on: String,
    /// Show bytes instead of text.
    #[arg(long)]
    hex: bool,
    /// Stop after this many seconds. Without this, until Ctrl+C.
    #[arg(long, value_name = "SECONDS", value_parser = seconds)]
    seconds: Option<Duration>,
}

#[derive(Args)]
pub struct Data {
    /// Text to send, or bytes such as "02 31 03" with `--bytes`.
    data: String,
    /// `data` is hexadecimal bytes.
    #[arg(long)]
    bytes: bool,
    /// What to send after the data.
    #[arg(long, value_enum, default_value = "none")]
    ending: Ending,
}

impl Data {
    fn message(&self) -> Result<Vec<u8>, ApiError> {
        message(&self.data, self.bytes, self.ending)
    }
}

pub async fn execute(client: &Client, command: &Net, json: bool) -> Result<Report, ApiError> {
    match command {
        Net::Udp(Udp::Listen(listen)) => {
            let opened = client.udp_listen(&listen.on, listen.port).await?;
            wait(client, opened, listen, json).await
        }
        Net::Tcp(Tcp::Listen(listen)) => {
            let opened = client.tcp_listen(&listen.on, listen.port).await?;
            wait(client, opened, listen, json).await
        }
        Net::Udp(Udp::Send {
            to,
            data,
            from_port,
            seconds,
            hex,
        }) => {
            let (data, to) = (data.message()?, resolve(to).await?);
            let (port, stream) = client.udp_listen("", *from_port).await?;
            let sending = Some((to.as_str(), &data[..]));
            exchange(client, &port, stream, sending, Some(*seconds), (*hex, json)).await
        }
        Net::Tcp(Tcp::Connect { to, hex, seconds }) => {
            let (port, stream) = client.tcp_connect(&resolve(to).await?).await?;
            exchange(client, &port, stream, None, *seconds, (*hex, json)).await
        }
        Net::Tcp(Tcp::Send {
            to,
            data,
            seconds,
            hex,
        }) => {
            let data = data.message()?;
            let (port, stream) = client.tcp_connect(&resolve(to).await?).await?;
            let sending = Some(("", &data[..]));
            exchange(client, &port, stream, sending, Some(*seconds), (*hex, json)).await
        }
    }
}

/// Finds the address of a name, and says it.
async fn resolve(to: &str) -> Result<String, ApiError> {
    let address = lookup(to).await?.to_string();
    if address != to {
        eprintln!("{to} is {address}.");
    }
    Ok(address)
}

async fn wait(
    client: &Client,
    (port, stream): (NetworkPort, LiveStream),
    listen: &Listen,
    json: bool,
) -> Result<Report, ApiError> {
    eprintln!("Listening on {}, reachable at:", port.local);
    for address in &port.exposed {
        eprintln!("  {address}");
    }
    exchange(
        client,
        &port,
        stream,
        None,
        listen.seconds,
        (listen.hex, json),
    )
    .await
}

/// Sends, if there is something to send, and shows what arrives.
async fn exchange(
    client: &Client,
    port: &NetworkPort,
    mut stream: LiveStream,
    sending: Option<(&str, &[u8])>,
    time: Option<Duration>,
    (hex, json): (bool, bool),
) -> Result<Report, ApiError> {
    let work = async {
        if let Some((to, data)) = sending {
            let agent = Agent::start(&client.name());
            let sent = client.net_send(&port.bus, to, data).await?;
            drop(agent);
            eprintln!("Sent {sent} bytes. This does not mean that they arrived.");
        }
        let mut arrived = false;
        until(time, async || {
            show_next(&mut stream, &mut arrived, hex, json).await
        })
        .await?;
        if !arrived {
            eprintln!(
                "Nothing arrived. Check the address and the port in the device, and that the \
                 firewall of this computer permits it."
            );
        }
        Ok(Report::Nothing)
    };
    let result: Result<Report, ApiError> = work.await;
    // Also after a failure, so that the port is free.
    let closed = client.net_close(&port.bus).await;
    let report = result?;
    closed.map(|()| report)
}

/// Returns whether to continue.
pub async fn show_next(
    stream: &mut LiveStream,
    arrived: &mut bool,
    as_hex: bool,
    json: bool,
) -> Result<bool, ApiError> {
    let record = match stream.next().await? {
        Some(StreamRecord::Data { time_ns, data, .. }) => {
            NetworkRecord::decode(&data).map(|record| (time_ns, record))
        }
        Some(StreamRecord::Loss(losses)) => {
            let value = json!({ "lost": {
                "by_this_program": losses.client,
                "by_interpres": losses.source,
                "unknown_amount": losses.source_unknown,
            }});
            if json {
                let text = String::new();
                return Ok(output::print_now(&Report::Live { json: value, text }, true));
            }
            eprintln!(
                "warning: {} were not shown and {} were lost",
                losses.client, losses.source
            );
            None
        }
        // The last event already said why.
        Some(StreamRecord::End { .. }) | None => return Ok(false),
        Some(StreamRecord::Hello { .. } | StreamRecord::Errors(_)) => None,
    };
    let Some((time_ns, record)) = record else {
        return Ok(true);
    };
    let (event, what) = match record.event {
        NetworkEvent::Opened => ("opened", "connected".into()),
        NetworkEvent::Closed => ("closed", "closed the connection".into()),
        NetworkEvent::Failed => {
            let why = String::from_utf8_lossy(&record.data).into_owned();
            ("failed", format!("connection failed: {why}"))
        }
        NetworkEvent::Data => {
            *arrived = true;
            (
                "data",
                format!(
                    "{:>5}  {}",
                    record.data.len(),
                    content(&record.data, as_hex)
                ),
            )
        }
    };
    let mut value = json!({
        "time_us": time_ns / 1000,
        "event": event,
        "from": record.source,
    });
    match record.event {
        NetworkEvent::Data => value["data"] = hex(&record.data).into(),
        NetworkEvent::Failed => value["error"] = what.clone().into(),
        _ => {}
    }
    let text = format!("{}  {what}\n", record.source);
    Ok(output::print_now(&Report::Live { json: value, text }, json))
}

/// Text that cannot control the terminal, or bytes.
fn content(data: &[u8], as_hex: bool) -> String {
    if as_hex {
        let bytes: Vec<_> = data.iter().map(|byte| format!("{byte:02x}")).collect();
        return bytes.join(" ");
    }
    data.escape_ascii().to_string()
}
