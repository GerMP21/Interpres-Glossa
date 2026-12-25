// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The `can` commands. There is none to send, on purpose.

use std::{collections::BTreeSet, fmt::Write as _, time::Duration};

use clap::{Args, Subcommand};
use interpres_client::{
    ApiError, CanStatistics, Client, ErrorCode, LiveStream, Losses, StreamRecord, TimeSource,
};
use interpres_decoders::can::{Filter, Frame};
use serde_json::{Value, json};

use crate::{
    output::{self, Report, hex},
    uart::{seconds, until},
};

#[derive(Subcommand)]
pub enum Can {
    /// Show the frames that arrive. Everything is recorded, also what is not shown.
    Monitor {
        #[command(flatten)]
        port: PortArguments,
        /// Show only these identifiers: 3 digits, 8 if extended, or `ID/MASK`.
        #[arg(long = "id", value_name = "ID")]
        filters: Vec<Filter>,
        /// Stop after this many seconds. Without this, until Ctrl+C.
        #[arg(long, value_name = "SECONDS", value_parser = seconds)]
        seconds: Option<Duration>,
    },
    /// Listen for some time and show the activity of each identifier.
    Stats {
        #[command(flatten)]
        port: PortArguments,
        #[arg(long, value_name = "SECONDS", default_value = "5", value_parser = seconds)]
        seconds: Duration,
    },
}

#[derive(Args)]
pub struct PortArguments {
    /// Bus from `bridges`, such as `candlelight-0001/can0`.
    pub bus: String,
    /// Speed in bits per second. J1939 and ISOBUS use 250000 in most machines.
    #[arg(short, long)]
    pub bitrate: u32,
}

pub async fn execute(client: &Client, command: &Can, json: bool) -> Result<Report, ApiError> {
    let (Can::Monitor { port, .. } | Can::Stats { port, .. }) = command;
    client.acquire(&port.bus).await?;
    let result = run(client, command, json).await;
    // Also after a failure, so that the adapter leaves the bus.
    let released = client.release(&port.bus).await;
    let report = result?;
    released.map(|()| report)
}

/// Starts to listen and shows what the user must know.
pub async fn open(client: &Client, port: &PortArguments) -> Result<LiveStream, ApiError> {
    let (opened, stream) = client.can_monitor(&port.bus, port.bitrate).await?;
    if !opened.reminder.is_empty() {
        eprintln!("safety: {}", opened.reminder);
    }
    let clock = match opened.time_source {
        TimeSource::Adapter => "the adapter",
        TimeSource::System => "this computer",
    };
    eprintln!(
        "Listening only, at {} bit/s, with the clock of {clock}.",
        opened.bitrate
    );
    Ok(stream)
}

async fn run(client: &Client, command: &Can, json: bool) -> Result<Report, ApiError> {
    match command {
        Can::Monitor {
            port,
            filters,
            seconds,
        } => {
            let stream = open(client, port).await?;
            show(&port.bus, stream, filters, *seconds, json).await?;
            Ok(Report::Nothing)
        }
        Can::Stats { port, seconds } => {
            let mut stream = open(client, port).await?;
            let ignore = async || match stream.next().await? {
                Some(StreamRecord::End { reason }) => Err(ended(&port.bus, &reason)),
                other => Ok(other.is_some()),
            };
            until(Some(*seconds), ignore).await?;
            let statistics = client.can_statistics(&port.bus).await?;
            Ok(Report::Live {
                json: statistics_json(&statistics),
                text: statistics_text(&statistics),
            })
        }
    }
}

/// Shows the frames of a stream until it ends.
pub async fn show(
    bus: &str,
    stream: LiveStream,
    filters: &[Filter],
    time: Option<Duration>,
    json: bool,
) -> Result<(), ApiError> {
    let mut viewer = Viewer {
        bus,
        stream,
        filters,
        json,
        first_ns: None,
        errors: BTreeSet::new(),
    };
    until(time, async || viewer.show_next().await).await
}

pub fn ended(bus: &str, reason: &str) -> ApiError {
    ApiError::new(
        ErrorCode::Disconnected,
        format!("The reception ended: {reason}"),
        "Check the cable. What arrived is in the session.",
    )
    .on_bus(bus)
}

struct Viewer<'a> {
    bus: &'a str,
    stream: LiveStream,
    filters: &'a [Filter],
    json: bool,
    first_ns: Option<u64>,
    /// Errors that were already explained.
    errors: BTreeSet<String>,
}

impl Viewer<'_> {
    /// Returns whether to continue.
    async fn show_next(&mut self) -> Result<bool, ApiError> {
        Ok(match self.stream.next().await? {
            Some(StreamRecord::Data { time_ns, data, .. }) => match Frame::decode(&data) {
                Some(frame) => self.frame(time_ns, &frame),
                None => true,
            },
            Some(StreamRecord::Loss(losses)) if self.json => print(
                json!({ "lost": {
                    "by_this_program": losses.client,
                    "by_interpres": losses.source,
                    "unknown_amount": losses.source_unknown,
                }}),
                String::new(),
                true,
            ),
            Some(StreamRecord::Loss(losses)) => {
                eprintln!("warning: {}", loss_text(losses));
                true
            }
            Some(StreamRecord::End { reason }) => return Err(ended(self.bus, &reason)),
            Some(StreamRecord::Hello { .. } | StreamRecord::Errors(_)) => true,
            None => false,
        })
    }

    fn frame(&mut self, time_ns: u64, frame: &Frame) -> bool {
        let first = *self.first_ns.get_or_insert(time_ns);
        if let Some(error) = frame.error_text().filter(|_| !self.json) {
            // A wrong speed gives thousands of them. The session has them all.
            if self.errors.insert(error.clone()) {
                eprintln!("warning: the adapter reports: {error}");
            }
            return true;
        }
        if !self.filters.is_empty() && !self.filters.iter().any(|f| f.accepts(frame)) {
            return true;
        }
        let since = Duration::from_nanos(time_ns.saturating_sub(first)).as_secs_f64();
        let data = if frame.is_remote() {
            "remote request".into()
        } else {
            spaced(frame.data())
        };
        let text = format!(
            "{since:>12.6}  {:>8}  [{}]  {data}\n",
            frame.id_text(),
            frame.length()
        );
        print(frame_json(time_ns, frame), text, self.json)
    }
}

fn loss_text(losses: Losses) -> String {
    let mut parts = Vec::new();
    if losses.client > 0 {
        parts.push(format!(
            "this program was slow and did not show {} frames, which are in the session",
            losses.client
        ));
    }
    if losses.source > 0 {
        parts.push(format!("{} frames were lost", losses.source));
    }
    if losses.source_unknown {
        parts.push("the adapter lost frames without saying how many".into());
    }
    parts.join("; ")
}

fn print(json: Value, text: String, as_json: bool) -> bool {
    output::print_now(&Report::Live { json, text }, as_json)
}

pub fn spaced(bytes: &[u8]) -> String {
    let bytes: Vec<_> = bytes.iter().map(|byte| format!("{byte:02X}")).collect();
    bytes.join(" ")
}

fn frame_json(time_ns: u64, frame: &Frame) -> Value {
    let time_us = time_ns / 1000;
    if let Some(error) = frame.error_text() {
        return json!({ "time_us": time_us, "error": error, "frame": frame.text() });
    }
    json!({
        "time_us": time_us,
        "id": frame.id(),
        "extended": frame.is_extended(),
        "remote": frame.is_remote(),
        "length": frame.length(),
        "data": hex(frame.data()),
    })
}

fn statistics_json(statistics: &CanStatistics) -> Value {
    let ids: Vec<_> = statistics
        .ids
        .iter()
        .map(|activity| {
            json!({
                "id": activity.id,
                "extended": activity.extended,
                "count": activity.count,
                "period_us": (activity.period_us != 0).then_some(activity.period_us),
                "age_us": activity.age_us,
                "remote": activity.remote,
                "data": hex(&activity.data),
            })
        })
        .collect();
    json!({
        "frames": statistics.frames,
        "errors": statistics.errors,
        "lost": statistics.lost,
        "unlisted": statistics.unlisted,
        "time_source": statistics.time_source,
        "ids": ids,
    })
}

fn statistics_text(statistics: &CanStatistics) -> String {
    if statistics.frames == 0 && statistics.errors == 0 {
        return "No traffic. Check the wiring, the speed and that the equipment is on.\n".into();
    }
    let mut text = String::from("      ID    Frames  Period ms    Last s  Data\n");
    for activity in &statistics.ids {
        let width = if activity.extended { 8 } else { 3 };
        let id = format!("{:0width$X}", activity.id);
        let period = match activity.period_us {
            0 => "-".into(),
            period => format!(
                "{:.1}",
                Duration::from_micros(period).as_secs_f64() * 1000.0
            ),
        };
        let data = if activity.remote {
            "remote request".into()
        } else {
            spaced(&activity.data)
        };
        // Writing to a `String` cannot fail.
        let _ = writeln!(
            text,
            "{id:>8}  {:>8}  {period:>9}  {:>8.1}  {data}",
            activity.count,
            Duration::from_micros(activity.age_us).as_secs_f64(),
        );
    }
    let _ = writeln!(
        text,
        "{} frames, {} lost, {} errors",
        statistics.frames, statistics.lost, statistics.errors
    );
    if statistics.unlisted > 0 {
        let _ = writeln!(
            text,
            "{} frames of other identifiers did not fit in this list. They are in the session.",
            statistics.unlisted
        );
    }
    if statistics.frames == 0 {
        text.push_str("Only errors arrived, so the speed is probably wrong.\n");
    }
    text
}
