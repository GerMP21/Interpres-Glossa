// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The `remote` commands. The ones that look at another computer do not need a daemon
//! in this one, and cannot operate the other.

use std::{
    fmt::Write as _,
    io::{self, BufRead as _, IsTerminal as _},
    time::{Duration, SystemTime},
};

use clap::{Args, Subcommand, ValueEnum};
use interpres_client::{
    ApiError, Client, ErrorCode, Gap, Invitation, LiveStream, REMOTE_PORT, RecordFilter,
    RemoteLink, RemoteState, SharingState, StreamKind, StreamRecord,
};
use interpres_common::qr::Qr;
use interpres_decoders::j1939::Table;
use jiff::Timestamp;
use serde_json::{Value, json};

use crate::{
    can::{self, ended, spaced},
    gpio, j1939, lora, network,
    output::{self, Report, hex},
    radio, sensors, traffic,
    uart::{self, seconds, until},
};

/// Records that are asked for at once.
const PAGE: u32 = 200;

#[derive(Subcommand)]
pub enum Remote {
    /// Show this computer to another one of the same network, until Ctrl+C.
    Share {
        /// Interface of the network, such as `wlan0`. A tunnel is also valid.
        #[arg(long, value_name = "INTERFACE", default_value = "")]
        on: String,
        #[arg(long, default_value_t = REMOTE_PORT)]
        port: u16,
        /// How long the code is valid.
        #[arg(long, default_value = "480", value_parser = clap::value_parser!(u32).range(1..=1440))]
        minutes: u32,
        /// Show only this session, instead of the ones that are active meanwhile.
        #[arg(long, value_name = "ID", default_value = "")]
        session: String,
        /// Show the code also as a QR.
        #[arg(long)]
        qr: bool,
    },
    /// Create a code for another person, while this computer is shared.
    Invite {
        /// How long the code is valid.
        #[arg(long, default_value = "480", value_parser = clap::value_parser!(u32).range(1..=1440))]
        minutes: u32,
    },
    /// Say whether this computer is shared, and who looks at it.
    Status,
    /// Make a code useless and close its connection.
    Revoke {
        /// Number from `remote status`.
        number: u32,
    },
    /// Stop sharing this computer, whichever program started it.
    Stop,
    /// Show the equipment and the traffic of another computer.
    Look(Code),
    /// Show live what another computer listens to.
    Follow {
        /// Bus from `remote look`.
        bus: String,
        #[command(flatten)]
        code: Code,
        /// Show bytes instead of text.
        #[arg(long)]
        hex: bool,
        /// Decode CAN frames as J1939.
        #[arg(long)]
        j1939: bool,
        /// Stop after this many seconds. Without this, until Ctrl+C.
        #[arg(long, value_name = "SECONDS", value_parser = seconds)]
        seconds: Option<Duration>,
    },
    /// Show the operations of the session of another computer, one JSON in each line.
    Records {
        #[command(flatten)]
        code: Code,
        #[arg(long, value_enum, default_value = "all")]
        only: Only,
    },
}

#[derive(Args)]
pub struct Code {
    /// Code of the other computer. Other users of this one can see the arguments of a
    /// program, so without this it is read from `INTERPRES_REMOTE` or asked for.
    #[arg(long, value_name = "CODE")]
    code: Option<String>,
}

#[derive(Clone, Copy, ValueEnum)]
pub enum Only {
    All,
    Writes,
    Problems,
}

impl Code {
    async fn connect(&self) -> Result<interpres_client::Remote, ApiError> {
        let given = self.code.clone();
        let text = match given.or_else(|| std::env::var("INTERPRES_REMOTE").ok()) {
            Some(text) => text,
            None => {
                if io::stdin().is_terminal() {
                    eprintln!("Paste the code of the other computer and press Enter:");
                }
                let mut line = String::new();
                io::stdin().lock().read_line(&mut line).map_err(|error| {
                    let message = format!("The code was not read: {error}");
                    ApiError::new(ErrorCode::Unsupported, message, "Use `--code`.")
                })?;
                line
            }
        };
        let remote = interpres_client::Remote::connect(&text.parse::<Invitation>()?).await?;
        eprintln!(
            "Looking at {}, read only.",
            printable(&remote.status().state.computer)
        );
        Ok(remote)
    }
}

/// The other computer chooses its name.
fn printable(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).collect()
}

impl Remote {
    pub fn needs_daemon(&self) -> bool {
        !matches!(
            self,
            Self::Look(_) | Self::Follow { .. } | Self::Records { .. }
        )
    }
}

pub async fn execute(client: &Client, command: &Remote, json: bool) -> Result<Report, ApiError> {
    match command {
        Remote::Share {
            on,
            port,
            minutes,
            session,
            qr,
        } => {
            let mut changes = client.watch_sharing().await?;
            let (state, code) = client.sharing_start(on, *port, *minutes, session).await?;
            if state.tunnel {
                eprintln!(
                    "warning: {} is a tunnel, so whoever is at its other end can try the code",
                    state.interface
                );
            }
            eprintln!(
                "Whoever has this code can look at this computer until {}, and operate nothing.\n\
                 Send it only to that person. Ctrl+C stops it.",
                state.guests.first().map_or("", |guest| &guest.expires)
            );
            let shown = Report::Live {
                json: json!({ "code": code, "state": state }),
                text: format!("{code}\n"),
            };
            let mut open = output::print_now(&shown, json);
            if *qr
                && !json
                && let Some(qr) = Qr::new(&code)
            {
                eprint!("{}", qr.terminal());
            }
            let watching = until(None, async || {
                let state = changes.next().await?;
                open &= state.active;
                if json {
                    let (json, text) = (json!({ "state": state }), String::new());
                    open &= output::print_now(&Report::Live { json, text }, true);
                } else {
                    eprint!("{}", state_text(&state));
                }
                Ok(open)
            });
            let result = watching.await;
            client.sharing_stop().await?;
            result.map(|()| Report::Nothing)
        }
        Remote::Status => {
            let state = client.sharing_state().await?;
            Ok(Report::Live {
                text: state_text(&state),
                json: json!(state),
            })
        }
        Remote::Invite { minutes } => {
            let code = client.sharing_invite(*minutes).await?;
            Ok(Report::Live {
                text: format!("{code}\n"),
                json: json!({ "code": code }),
            })
        }
        Remote::Revoke { number } => {
            client.sharing_revoke(*number).await?;
            Ok(Report::Nothing)
        }
        Remote::Stop => client.sharing_stop().await.map(|()| Report::Nothing),
        _ => look(command, json).await,
    }
}

fn state_text(state: &SharingState) -> String {
    if !state.active {
        return "This computer is not shared.\n".into();
    }
    let mut text = format!("Shared at {} ({})\n", state.address, state.interface);
    for guest in &state.guests {
        let who = match guest.address.as_str() {
            "" => "nobody is connected".into(),
            address => format!("{address} looks since {}", guest.since),
        };
        // Writing to a `String` cannot fail.
        let _ = writeln!(
            text,
            "  {}  {who}. Valid until {}",
            guest.number, guest.expires
        );
    }
    if state.guests.is_empty() {
        text.push_str("  There are no valid codes.\n");
    }
    if state.refused > 0 {
        let _ = writeln!(text, "  {} connections were refused.", state.refused);
    }
    text
}

/// The commands about another computer.
pub async fn look(command: &Remote, json: bool) -> Result<Report, ApiError> {
    match command {
        Remote::Look(code) => {
            let state = code.connect().await?.status().state;
            Ok(Report::Live {
                text: remote_text(&state),
                json: json!(state),
            })
        }
        Remote::Records { code, only } => records(&code.connect().await?, *only).await,
        Remote::Follow {
            bus,
            code,
            hex,
            j1939,
            seconds,
        } => {
            let mut remote = code.connect().await?;
            let stream = remote.subscribe(bus).await?;
            let show = follow(bus, stream, *seconds, (*hex, *j1939, json));
            tokio::select! {
                result = show => result?,
                error = notices(&mut remote) => return Err(error),
            }
            Ok(Report::Nothing)
        }
        _ => unreachable!("the rest needs a daemon"),
    }
}

/// Says when the connection is interrupted and returns, and ends when it cannot return.
async fn notices(remote: &mut interpres_client::Remote) -> ApiError {
    let mut told = remote.status();
    loop {
        remote.changed().await;
        let status = remote.status();
        if status.link != told.link {
            match &status.link {
                RemoteLink::Interrupted { reason, .. } => {
                    eprintln!("warning: {reason}. Trying again...");
                }
                RemoteLink::Ended(error) => return error.clone(),
                RemoteLink::Connected => {}
            }
        }
        for gap in &status.gaps[told.gaps.len()..] {
            eprintln!("warning: {}", gap_text(gap));
        }
        told = status;
    }
}

fn gap_text(gap: &Gap) -> String {
    let clock = |time: SystemTime| match Timestamp::try_from(time) {
        Ok(time) => time.strftime("%H:%M:%SZ").to_string(),
        Err(_) => "?".into(),
    };
    format!(
        "there was no connection from {} to {}. What was lost is counted, and is in the session \
         of the other computer",
        clock(gap.from),
        clock(gap.to)
    )
}

/// Shows a stream as the command of its own bus does.
async fn follow(
    bus: &str,
    mut stream: LiveStream,
    time: Option<Duration>,
    (as_hex, j1939, json): (bool, bool, bool),
) -> Result<(), ApiError> {
    match stream.kind() {
        StreamKind::CanFrames if j1939 => {
            let mut viewer = j1939::Viewer::new(Table::base(), &[], false, json);
            traffic::follow(bus, stream, time, true, &mut viewer).await
        }
        StreamKind::CanFrames => can::show(bus, stream, &[], time, json).await,
        StreamKind::Bytes => uart::show(bus, stream, as_hex, time, json).await,
        StreamKind::Network => {
            let mut arrived = false;
            until(time, async || {
                network::show_next(&mut stream, &mut arrived, as_hex, json).await
            })
            .await
        }
        StreamKind::Spectrum => radio::follow(bus, stream, time, json).await,
        StreamKind::RadioSensors => sensors::follow(bus, stream, time, json).await,
        StreamKind::LoraSensors => lora::follow(bus, stream, time, json).await,
        StreamKind::Edges => gpio::follow(bus, stream, time, json).await,
        StreamKind::Messages => {
            until(time, async || {
                let record = match stream.next().await? {
                    Some(StreamRecord::Data { time_ns, data, .. }) => Report::Live {
                        json: json!({ "time_us": time_ns / 1000, "data": hex(&data) }),
                        text: format!("{}\n", spaced(&data)),
                    },
                    Some(StreamRecord::Loss(losses)) => {
                        eprintln!("warning: {} messages were not shown", losses.client);
                        return Ok(true);
                    }
                    Some(StreamRecord::End { reason }) => return Err(ended(bus, &reason)),
                    Some(_) => return Ok(true),
                    None => return Ok(false),
                };
                Ok(output::print_now(&record, json))
            })
            .await
        }
    }
}

async fn records(remote: &interpres_client::Remote, only: Only) -> Result<Report, ApiError> {
    let Some(session) = remote.status().state.session else {
        eprintln!("The other computer has no session yet.");
        return Ok(Report::Nothing);
    };
    let filter = match only {
        Only::All => RecordFilter::All,
        Only::Writes => RecordFilter::Writes,
        Only::Problems => RecordFilter::Problems,
    };
    let mut after = 0;
    loop {
        let page: Vec<Value> = remote
            .session_records(&session.id, after, PAGE, filter)
            .await?;
        let Some(last) = page.last().and_then(|record| record["seq"].as_u64()) else {
            return Ok(Report::Nothing);
        };
        after = last;
        for json in page {
            let text = format!("{json}\n");
            if !output::print_now(&Report::Live { json, text }, false) {
                return Ok(Report::Nothing);
            }
        }
    }
}

fn remote_text(state: &RemoteState) -> String {
    let mut text = format!(
        "{}  Interpres {}  read only\n",
        printable(&state.computer),
        printable(&state.program_version)
    );
    // Writing to a `String` cannot fail.
    let _ = match &state.session {
        Some(session) => writeln!(
            text,
            "Session {} {}: {} operations, {} losses",
            session.id,
            printable(&session.name),
            session.operations,
            session.losses
        ),
        None => writeln!(text, "There is no session yet."),
    };
    if state.status.is_empty() {
        text.push_str("No bridge is connected.\n");
    }
    for status in &state.status {
        let _ = writeln!(
            text,
            "{:<32}  {}",
            status.bus,
            json!(status.state).as_str().unwrap_or("?")
        );
    }
    for capture in &state.captures {
        let _ = writeln!(text, "{:<32}  being listened to", capture.bus);
    }
    text
}
