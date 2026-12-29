// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The `gpio` commands.

use std::time::Duration;

use clap::{Subcommand, ValueEnum};
use interpres_client::{
    ApiError, ChangeKind, Client, EdgeEvent, EdgeRecord, EdgesStarted, ErrorCode, GpioEdge,
    LiveStream, StreamRecord, Watch,
};
use interpres_common::{Watched, edges::Totals, edges_ended};
use jiff::{Timestamp, tz::TimeZone};
use serde_json::json;

use crate::{
    agent::Agent,
    i2c::{declare, millivolts},
    notice,
    output::{self, Report},
    uart::until,
};

#[derive(Subcommand)]
pub enum Gpio {
    /// List the lines with their direction and use.
    List {
        /// Bus from `bridges`, such as `mcp2221-0001/gpio`.
        bus: String,
    },
    /// Read a line without changing it.
    Get {
        /// Bus from `bridges`, such as `mcp2221-0001/gpio`.
        bus: String,
        /// Number of the line, from 0.
        line: u32,
    },
    /// Make a line an output, after a confirmation, until this command ends.
    Set {
        /// Bus from `bridges`, such as `mcp2221-0001/gpio`.
        bus: String,
        /// Number of the line, from 0.
        line: u32,
        value: Level,
        /// Voltage of the circuit: 3.3 or 5.
        #[arg(long, value_parser = millivolts)]
        voltage: Option<u32>,
        /// Seconds to keep it. Without this, until Ctrl+C.
        #[arg(long, value_name = "SECONDS", value_parser = seconds)]
        hold: Option<Duration>,
    },
    /// Show every edge of some lines, or read one periodically.
    Watch {
        /// Bus from `bridges`, such as `pico-0001/gpio`.
        bus: String,
        /// Numbers of the lines, from 0. They are inputs meanwhile.
        #[arg(required = true)]
        lines: Vec<u32>,
        /// Which edges.
        #[arg(long, value_enum, default_value = "both", conflicts_with = "every")]
        edge: Edge,
        /// Stop after this many seconds. Without this, until Ctrl+C.
        #[arg(long, value_name = "SECONDS", value_parser = seconds)]
        seconds: Option<Duration>,
        /// For bridges without edges: read one line every this many milliseconds.
        /// Changes shorter than that are lost.
        #[arg(long, value_name = "MILLISECONDS",
              value_parser = clap::value_parser!(u64).range(20..=60_000))]
        every: Option<u64>,
    },
}

#[derive(Clone, Copy, Debug, ValueEnum)]
pub enum Edge {
    Rising,
    Falling,
    Both,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
pub enum Level {
    High,
    Low,
}

pub fn seconds(text: &str) -> Result<Duration, String> {
    let seconds: f64 = text.parse().map_err(|_| "it is not a number")?;
    Duration::try_from_secs_f64(seconds).map_err(|error| error.to_string())
}

pub async fn execute(client: &Client, command: &Gpio, json: bool) -> Result<Report, ApiError> {
    match command {
        Gpio::List { bus } => {
            notice::acquire(client, bus).await?;
            Ok(Report::GpioLines(client.gpio_lines(bus).await?))
        }
        Gpio::Get { bus, line } => {
            notice::acquire(client, bus).await?;
            let high = client.gpio_get(bus, *line).await?;
            Ok(Report::GpioLevel { line: *line, high })
        }
        Gpio::Set {
            bus,
            line,
            value,
            voltage,
            hold,
        } => {
            notice::acquire(client, bus).await?;
            declare(client, bus, *voltage).await?;
            let agent = Agent::start();
            let high = matches!(value, Level::High);
            let changes = client.watch().await?;
            client.gpio_set(bus, *line, high).await?;
            drop(agent);
            let bridges = client.bridges().await?;
            let mut buses = bridges.iter().filter(|own| {
                let mut buses = own.buses.iter();
                buses.any(|own| own.id == *bus)
            });
            let only_output = buses.any(|own| own.is_only_output(*line));
            let report = Report::GpioHeld {
                line: *line,
                high,
                only_output,
            };
            output::print_now(&report, json);
            keep(client, bus, changes, *hold).await?;
            Ok(Report::GpioReleased {
                line: *line,
                only_output,
            })
        }
        Gpio::Watch {
            bus,
            lines,
            edge,
            seconds,
            every,
        } => {
            let Some(every) = every else {
                notice::acquire(client, bus).await?;
                return watch(client, bus, lines, *edge, *seconds, json).await;
            };
            let [line] = lines[..] else {
                return Err(ApiError::new(
                    ErrorCode::Unsupported,
                    "Only one line can be read periodically",
                    "Choose one line, or remove `--every` if the bridge announces edges.",
                )
                .on_bus(bus));
            };
            notice::acquire(client, bus).await?;
            let mut last = None;
            let mut ticks = tokio::time::interval(Duration::from_millis(*every));
            until(*seconds, async || {
                ticks.tick().await;
                let high = client.gpio_get(bus, line).await?;
                if last.replace(high) == Some(high) {
                    return Ok(true);
                }
                Ok(output::print_now(&Report::GpioLevel { line, high }, json))
            })
            .await?;
            Ok(Report::Nothing)
        }
    }
}

/// Waits for this time or, without it, for Ctrl+C, while an output or a signal is on. Then
/// it releases the bus, which turns it off.
///
/// If the daemon or the bridge leave, it is not on any more and nothing should say that it
/// is.
pub async fn keep(
    client: &Client,
    bus: &str,
    mut changes: Watch,
    time: Option<Duration>,
) -> Result<(), ApiError> {
    let end = async {
        match time {
            Some(time) => tokio::time::sleep(time).await,
            None => std::future::pending().await,
        }
    };
    let own = bus.split('/').next().unwrap_or_default();
    let left = async {
        loop {
            let change = changes.next().await?;
            if change.kind == ChangeKind::Disconnected && change.bridge.id == own {
                return Err::<(), _>(
                    ApiError::new(
                        ErrorCode::Disconnected,
                        "The bridge was disconnected, so it makes nothing any more",
                        "Connect it again.",
                    )
                    .on_bus(bus),
                );
            }
        }
    };
    tokio::select! {
        () = end => {}
        _ = tokio::signal::ctrl_c() => {}
        left = left => left?,
    }
    // The daemon would do it anyway, but this way a failure is shown.
    client.release(bus).await
}

/// Shows every edge until Ctrl+C or the end of the time, and then what they add up to.
async fn watch(
    client: &Client,
    bus: &str,
    lines: &[u32],
    edge: Edge,
    time: Option<Duration>,
    json: bool,
) -> Result<Report, ApiError> {
    let edge = match edge {
        Edge::Rising => GpioEdge::Rising,
        Edge::Falling => GpioEdge::Falling,
        Edge::Both => GpioEdge::Both,
    };
    let (started, mut stream) = client.gpio_watch_edges(bus, lines, edge).await?;
    let mut watched = Watched {
        started,
        totals: Totals::of(lines),
        not_received: 0,
    };
    show(bus, &mut stream, time, json, &mut watched).await?;
    client.gpio_stop_edges(bus).await?;
    // What was on its way.
    while let Some(record) = stream.next().await? {
        show_edge(&mut watched, record, json);
    }
    Ok(Report::Edges(watched))
}

/// Shows the edges that another program watches.
pub async fn follow(
    bus: &str,
    mut stream: LiveStream,
    time: Option<Duration>,
    json: bool,
) -> Result<(), ApiError> {
    let mut watched = Watched {
        started: EdgesStarted::default(),
        totals: Totals::default(),
        not_received: 0,
    };
    show(bus, &mut stream, time, json, &mut watched).await?;
    output::print_now(&Report::Edges(watched), json);
    Ok(())
}

async fn show(
    bus: &str,
    stream: &mut LiveStream,
    time: Option<Duration>,
    json: bool,
    watched: &mut Watched,
) -> Result<(), ApiError> {
    until(time, async || match stream.next().await? {
        Some(StreamRecord::End { reason }) => Err(edges_ended(bus, &reason)),
        Some(record) => Ok(show_edge(watched, record, json)),
        None => Ok(false),
    })
    .await
}

/// Shows a record. Returns whether somebody is reading.
fn show_edge(watched: &mut Watched, record: StreamRecord, json: bool) -> bool {
    let warn = |value: serde_json::Value, text: &str| {
        if json {
            let text = String::new();
            return output::print_now(&Report::Live { json: value, text }, true);
        }
        eprintln!("warning: {text}");
        true
    };
    let (time_ns, data) = match record {
        StreamRecord::Data { time_ns, data, .. } => (time_ns, data),
        StreamRecord::Loss(losses) if losses.client > watched.not_received => {
            let more = losses.client - watched.not_received;
            watched.not_received = losses.client;
            return warn(
                json!({ "not_received": more }),
                &format!("this program was slow and did not show {more}, which are in the session"),
            );
        }
        _ => return true,
    };
    let Some(record) = EdgeRecord::decode(&data) else {
        return true;
    };
    watched.totals.add(&record);
    let EdgeRecord { event, line, lost } = record;
    if event == EdgeEvent::BridgeLost {
        return warn(
            json!({ "arrived_us": time_ns / 1000, "times_that_the_bridge_lost_some": lost }),
            "the bridge lost some edges of any line, and nobody knows how many",
        );
    }
    if lost > 0 && !json {
        eprintln!("warning: Linux lost {lost} edges of line {line} before the next one");
    }
    let direction = if event == EdgeEvent::Rising {
        "rising"
    } else {
        "falling"
    };
    let time = Timestamp::from_nanosecond(time_ns.into()).map_or_else(
        |_| "?".into(),
        |time| {
            let time = time.to_zoned_datetime(TimeZone::system());
            time.strftime("%H:%M:%S%.3f").to_string()
        },
    );
    let report = Report::Live {
        json: json!({
            "arrived_us": time_ns / 1000, "line": line, "edge": direction, "lost_before": lost,
        }),
        text: format!("{time}  line {line}  {direction}\n"),
    };
    output::print_now(&report, json)
}
