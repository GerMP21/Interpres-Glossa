// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! CAN traffic, from a bus or from a recording, for the decoders.

use std::{
    fs::{self, File},
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

use clap::Args;
use interpres_client::{ApiError, Client, ErrorCode, LiveStream, Losses, StreamRecord};
use interpres_decoders::can::{Frame, parse_candump};
use jiff::Timestamp;
use serde_json::Value;

use crate::{
    can::{self, PortArguments},
    uart::{seconds, until},
};

/// Interpres writes a loss shortly after it happens. Everything in this time
/// before it is doubtful.
const DOUBT_NS: u64 = 5_000_000_000;

#[derive(Args)]
pub struct Input {
    /// Bus from `bridges`, such as `candlelight-0001/can0`.
    #[arg(required_unless_present = "file")]
    bus: Option<String>,
    /// Speed in bits per second. Most machines use 250000, and some 500000.
    #[arg(short, long, default_value = "250000")]
    bitrate: u32,
    /// Read a recording, such as the `can0.log` of a session, instead of a bus.
    #[arg(long, value_name = "FILE", conflicts_with = "bus")]
    file: Option<PathBuf>,
    /// Stop after this many seconds.
    #[arg(long, value_name = "SECONDS", value_parser = seconds, conflicts_with = "file")]
    seconds: Option<Duration>,
}

/// What arrives. Times are in nanoseconds since 1970, with whole microseconds.
pub trait Listener {
    /// Returns whether to continue.
    fn frame(&mut self, time_ns: u64, frame: &Frame) -> bool;

    /// Some frames were lost near the last one.
    fn lost(&mut self);

    /// Nothing else will come. `lost` is missing if nobody knows it.
    fn end(&mut self, time_ns: u64, lost: Option<Losses>);
}

impl Input {
    /// Recordings do not need the daemon.
    pub fn is_file(&self) -> bool {
        self.file.is_some()
    }

    /// Gives the traffic to `listener`, live for `default` unless the user chose
    /// another time.
    pub async fn run(
        &self,
        client: Option<&Client>,
        default: Option<Duration>,
        listener: &mut impl Listener,
    ) -> Result<(), ApiError> {
        if let Some(file) = &self.file {
            return read(file, listener).map_err(|message| {
                let action = "Check the path. It must be a recording in the format of candump.";
                let message = format!("{}: {message}", file.display());
                ApiError::new(ErrorCode::Internal, message, action)
            });
        }
        let (Some(client), Some(bus)) = (client, &self.bus) else {
            let action = "Give a bus or a recording.";
            return Err(ApiError::new(
                ErrorCode::Internal,
                "Nothing to read",
                action,
            ));
        };
        client.acquire(bus).await?;
        let time = self.seconds.or(default);
        let result = self.listen(client, bus, time, listener).await;
        // Also after a failure, so that the adapter leaves the bus.
        let released = client.release(bus).await;
        result?;
        released
    }

    async fn listen(
        &self,
        client: &Client,
        bus: &str,
        time: Option<Duration>,
        listener: &mut impl Listener,
    ) -> Result<(), ApiError> {
        let port = PortArguments {
            bus: bus.into(),
            bitrate: self.bitrate,
        };
        follow(bus, can::open(client, &port).await?, time, false, listener).await
    }
}

/// Gives the frames of a stream to `listener`. The times of another computer are of its
/// own clock.
pub async fn follow(
    bus: &str,
    stream: LiveStream,
    time: Option<Duration>,
    other_clock: bool,
    listener: &mut impl Listener,
) -> Result<(), ApiError> {
    let mut live = Live {
        stream,
        bus,
        losses: Losses::default(),
        doubtful_until_ns: 0,
        ahead: other_clock.then_some(None),
        listener,
    };
    let result = until(time, async || live.next().await).await;
    // What was understood is useful even if the adapter was disconnected.
    let (losses, now) = (Some(live.losses), live.now());
    listener.end(now, losses);
    result
}

pub fn now_ns() -> u64 {
    let now = SystemTime::UNIX_EPOCH.elapsed().unwrap_or_default();
    u64::try_from(now.as_nanos()).unwrap_or(u64::MAX)
}

struct Live<'a, L> {
    stream: LiveStream,
    bus: &'a str,
    losses: Losses,
    /// The daemon tells a loss before the frames that it read together with it.
    doubtful_until_ns: u64,
    /// For another clock, how much later it is than this one, once it is known.
    ahead: Option<Option<i128>>,
    listener: &'a mut L,
}

impl<L: Listener> Live<'_, L> {
    /// The present, in the clock of the frames.
    fn now(&self) -> u64 {
        let ahead = self.ahead.flatten().unwrap_or(0);
        u64::try_from(i128::from(now_ns()) + ahead).unwrap_or(0)
    }

    async fn next(&mut self) -> Result<bool, ApiError> {
        match self.stream.next().await? {
            Some(StreamRecord::Data { time_ns, data, .. }) => {
                let Some(frame) = Frame::decode(&data) else {
                    return Ok(true);
                };
                // The frame that took less to arrive tells it best.
                if let Some(ahead) = &mut self.ahead {
                    let new = i128::from(time_ns) - i128::from(now_ns());
                    *ahead = Some(ahead.map_or(new, |last| last.max(new)));
                }
                // The same precision as a recording.
                let more = self.listener.frame(time_ns / 1000 * 1000, &frame);
                if time_ns <= self.doubtful_until_ns {
                    self.listener.lost();
                }
                Ok(more)
            }
            Some(StreamRecord::Loss(losses)) => {
                self.losses = losses;
                self.doubtful_until_ns = self.now();
                self.listener.lost();
                Ok(true)
            }
            Some(StreamRecord::End { reason }) => Err(can::ended(self.bus, &reason)),
            Some(StreamRecord::Hello { .. } | StreamRecord::Errors(_)) => Ok(true),
            None => Ok(false),
        }
    }
}

fn read(path: &Path, listener: &mut impl Listener) -> Result<(), String> {
    let text = |error: std::io::Error| error.to_string();
    let mut lines = BufReader::new(File::open(path).map_err(text)?);
    let mut line = String::new();
    let (mut number, mut last_ns, mut others) = (0_u64, 0, 0_u64);
    let mut recording: Option<Recording> = None;
    loop {
        line.clear();
        if lines.read_line(&mut line).map_err(text)? == 0 {
            break;
        }
        number += 1;
        if line.trim().is_empty() {
            continue;
        }
        // A crash can cut the last line, and the rest is still good.
        let Some((time_ns, interface, frame)) = parse_candump(&line) else {
            if !line.ends_with('\n') {
                eprintln!("warning: line {number} is cut and was ignored");
                break;
            }
            return Err(format!("line {number} is not a CAN frame"));
        };
        let recording = recording.get_or_insert_with(|| Recording::of(path, interface));
        if recording.interface != interface {
            others += 1;
            continue;
        }
        last_ns = last_ns.max(time_ns);
        if !listener.frame(time_ns, &frame) {
            return Ok(());
        }
        if recording.is_doubtful(time_ns) {
            listener.lost();
        }
    }
    let Some(recording) = recording else {
        return Err("it has no frames".into());
    };
    if others > 0 {
        eprintln!(
            "warning: {others} frames of other interfaces were ignored. Only {} was read.",
            recording.interface
        );
    }
    listener.end(last_ns.max(recording.end_ns), recording.losses);
    Ok(())
}

/// What a session says about one of its recordings.
#[derive(Debug, Default)]
struct Recording {
    interface: String,
    /// Missing if the session is not next to the recording.
    losses: Option<Losses>,
    /// When each loss was written.
    lost_ns: Vec<u64>,
    /// When the capture ended, or 0.
    end_ns: u64,
}

impl Recording {
    fn of(path: &Path, interface: &str) -> Self {
        let mut recording = Self {
            interface: interface.into(),
            ..Self::default()
        };
        // Another program's recording has no session.
        let Ok(text) = fs::read_to_string(path.with_file_name("transacciones.jsonl")) else {
            return recording;
        };
        let mut losses = Losses::default();
        for line in text.lines() {
            let Ok(line) = serde_json::from_str::<Value>(line) else {
                continue;
            };
            let field = |name: &str| line[name].as_str().unwrap_or_default();
            let ours = |bus: &str| bus.rsplit('/').next() == Some(interface);
            let time_ns = field("time")
                .parse::<Timestamp>()
                .ok()
                .and_then(|time| u64::try_from(time.as_nanosecond()).ok())
                .unwrap_or_default();
            if field("operation") == "can.stop" && ours(field("bus")) {
                recording.end_ns = time_ns;
            }
            // Without a source, the whole session lost something.
            if field("type") == "loss" && (line["source"].is_null() || ours(field("source"))) {
                recording.lost_ns.push(time_ns);
                match line["amount"].as_u64() {
                    Some(amount) => losses.source += amount,
                    None => losses.source_unknown = true,
                }
            }
        }
        recording.losses = Some(losses);
        recording
    }

    fn is_doubtful(&self, time_ns: u64) -> bool {
        let near = |lost: &u64| (lost.saturating_sub(DOUBT_NS)..=*lost).contains(&time_ns);
        self.lost_ns.iter().any(near)
    }
}

/// A sentence about what is missing, or nothing.
pub fn loss_text(losses: Option<Losses>) -> Option<String> {
    let Some(losses) = losses else {
        return Some(
            "Nobody knows whether this recording lost frames: its session is not next to it."
                .into(),
        );
    };
    let known = losses.source + losses.client;
    match (known, losses.source_unknown) {
        (0, false) => None,
        (0, true) => Some("Frames were lost, and nobody knows how many.".into()),
        (known, false) => Some(format!("{known} frames were lost.")),
        (known, true) => Some(format!("At least {known} frames were lost.")),
    }
}
