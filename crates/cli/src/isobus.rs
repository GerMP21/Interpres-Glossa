// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The `isobus` commands. They only listen, and never ask for a name.

use std::{fmt::Write as _, time::Duration};

use clap::Subcommand;
use interpres_client::{ApiError, Client, Losses};
use interpres_decoders::{
    can::Frame,
    isobus::{Name, Network},
    j1939::Assembler,
};
use serde_json::{Value, json};

use crate::{
    output::Report,
    traffic::{Input, Listener, loss_text},
    uart::seconds,
};

/// Time to listen if the user does not choose one.
const DEFAULT: Duration = Duration::from_secs(10);

#[derive(Subcommand)]
pub enum Isobus {
    /// Listen for 10 seconds, or read a recording, and show who is heard.
    Nodes {
        #[command(flatten)]
        input: Input,
        /// Seconds that a device has to answer a request.
        #[arg(long, value_name = "SECONDS", default_value = "1.25", value_parser = seconds)]
        wait: Duration,
    },
}

impl Isobus {
    pub fn needs_daemon(&self) -> bool {
        let Self::Nodes { input, .. } = self;
        !input.is_file()
    }
}

pub async fn execute(client: Option<&Client>, command: &Isobus) -> Result<Report, ApiError> {
    let Isobus::Nodes { input, wait } = command;
    let mut observer = Observer {
        assembler: Assembler::default(),
        network: Network::new(u64::try_from(wait.as_nanos()).unwrap_or(u64::MAX)),
        wait: *wait,
        first_ns: None,
        end_ns: 0,
        frames: 0,
        lost: None,
    };
    let result = input.run(client, Some(DEFAULT), &mut observer).await;
    if let Err(error) = result {
        if observer.frames == 0 {
            return Err(error);
        }
        eprintln!("warning: {}. This is what was heard before.", error.message);
    }
    Ok(Report::Live {
        json: observer.json(),
        text: observer.text(),
    })
}

struct Observer {
    assembler: Assembler,
    network: Network,
    wait: Duration,
    first_ns: Option<u64>,
    end_ns: u64,
    frames: u64,
    lost: Option<Losses>,
}

impl Listener for Observer {
    fn frame(&mut self, time_ns: u64, frame: &Frame) -> bool {
        self.first_ns.get_or_insert(time_ns);
        if !frame.is_error() {
            self.frames += 1;
        }
        self.network.frame(time_ns, frame);
        for event in self.assembler.add(time_ns, frame) {
            self.network.add(&event);
        }
        true
    }

    fn lost(&mut self) {
        self.assembler.frames_lost();
        self.network.frames_lost();
    }

    fn end(&mut self, time_ns: u64, lost: Option<Losses>) {
        self.network.advance(time_ns);
        self.end_ns = time_ns;
        self.lost = lost;
    }
}

fn describe(name: Name) -> String {
    let function = match name.function_name() {
        Some(function) => function.into(),
        None => format!("function {}", name.function()),
    };
    let instance = match name.function_instance() {
        0 => String::new(),
        instance => format!(" number {}", instance + 1),
    };
    format!(
        "{function}{instance}, {}, manufacturer {}, serial {}",
        name.industry(),
        name.manufacturer(),
        name.identity()
    )
}

fn name_json(name: Name) -> Value {
    json!({
        "name": format!("{:016x}", name.0),
        "function": name.function(),
        "function_name": name.function_name(),
        "function_instance": name.function_instance(),
        "device_class": name.device_class(),
        "industry_group": name.industry_group(),
        "manufacturer": name.manufacturer(),
        "identity": name.identity(),
    })
}

fn doubtful(frames_lost: bool, unknown: bool) -> &'static str {
    match (frames_lost, unknown) {
        (true, _) => ". Frames were lost then, so there could have been one",
        (false, true) => ". The recording could have lost it",
        (false, false) => "",
    }
}

impl Observer {
    fn since(&self, time_ns: u64) -> f64 {
        let first = self.first_ns.unwrap_or(time_ns);
        Duration::from_nanos(time_ns.saturating_sub(first)).as_secs_f64()
    }

    fn json(&self) -> Value {
        let nodes: Vec<_> = self
            .network
            .nodes()
            .map(|node| {
                json!({
                    "address": node.address,
                    "name": node.name.map(name_json),
                    "frames": node.frames,
                    "first_us": node.first_ns / 1000,
                    "last_us": node.last_ns / 1000,
                })
            })
            .collect();
        let claims: Vec<_> = self
            .network
            .claims()
            .iter()
            .map(|claim| {
                json!({
                    "time_us": claim.time_ns / 1000,
                    "address": claim.address,
                    "name": name_json(claim.name),
                })
            })
            .collect();
        let conflicts: Vec<_> = self
            .network
            .conflicts()
            .into_iter()
            .map(|(address, names)| {
                let names: Vec<_> = names.into_iter().map(name_json).collect();
                json!({ "address": address, "names": names })
            })
            .collect();
        let unanswered: Vec<_> = self
            .network
            .unanswered()
            .iter()
            .map(|request| {
                json!({
                    "time_us": request.time_ns / 1000,
                    "source": request.source,
                    "destination": request.destination,
                    "pgn": request.pgn,
                    "frames_lost": request.frames_lost,
                })
            })
            .collect();
        json!({
            "frames": self.frames,
            "duration_us": self.end_ns.saturating_sub(self.first_ns.unwrap_or(self.end_ns)) / 1000,
            "lost": self.lost.map(|lost| json!({
                "frames": lost.source + lost.client,
                "unknown_amount": lost.source_unknown,
            })),
            "nodes": nodes,
            "claims": claims,
            "conflicts": conflicts,
            "unanswered": unanswered,
            "unlisted_unanswered": self.network.more_unanswered(),
            "still_waiting": self.network.waiting(),
        })
    }

    /// Writing to a `String` cannot fail.
    fn text(&self) -> String {
        let mut text = String::new();
        if self.frames == 0 {
            text.push_str(
                "No traffic. Check the wiring, the speed and that the equipment is on.\n",
            );
        } else {
            let _ = writeln!(
                text,
                "{} frames in {:.1} s",
                self.frames,
                self.since(self.end_ns)
            );
        }
        if let Some(lost) = loss_text(self.lost) {
            let _ = writeln!(text, "{lost}");
        }
        let mut unnamed = false;
        if self.network.nodes().next().is_some() {
            text.push_str("\nAddress    Frames    Silent s  Name\n");
        }
        for node in self.network.nodes() {
            let name = node.name.map(describe);
            unnamed |= name.is_none();
            let _ = writeln!(
                text,
                "     {:02X}  {:>8}  {:>10.1}  {}",
                node.address,
                node.frames,
                Duration::from_nanos(self.end_ns.saturating_sub(node.last_ns)).as_secs_f64(),
                name.as_deref().unwrap_or("unknown"),
            );
        }
        if unnamed {
            text.push_str(
                "\nDevices usually say their name only when they start, so an unknown name is not \
                 a problem.\n",
            );
        }
        self.claims_text(&mut text);
        self.requests_text(&mut text);
        text
    }

    fn claims_text(&self, text: &mut String) {
        let claims = self.network.claims();
        if !claims.is_empty() {
            text.push_str("\nAddresses announced\n");
        }
        for claim in claims {
            let address = match claim.address {
                Some(address) => format!("{address:02X}"),
                None => "none, it could not get one".into(),
            };
            let _ = writeln!(
                text,
                "{:>12.6}  {address}: {}",
                self.since(claim.time_ns),
                describe(claim.name)
            );
        }
        for (address, names) in self.network.conflicts() {
            let _ = writeln!(text, "\nSeveral devices announced address {address:02X}:");
            for (number, name) in (1..).zip(names) {
                let _ = writeln!(text, "  {number}. {}", describe(name));
            }
        }
    }

    fn requests_text(&self, text: &mut String) {
        let requests = self.network.unanswered();
        if !requests.is_empty() {
            let _ = writeln!(
                text,
                "\nRequests with no response observed in {} s",
                self.wait.as_secs_f64()
            );
        }
        for request in requests {
            let to = match request.destination {
                Some(to) => format!("{to:02X}"),
                None => "everybody".into(),
            };
            let _ = writeln!(
                text,
                "{:>12.6}  {:02X} asked {to} for PGN {}: no response observed{}",
                self.since(request.time_ns),
                request.source,
                request.pgn,
                doubtful(request.frames_lost, self.lost.is_none())
            );
        }
        if self.network.more_unanswered() > 0 {
            let _ = writeln!(text, "And {} more.", self.network.more_unanswered());
        }
        if self.network.waiting() > 0 {
            let _ = writeln!(
                text,
                "\n{} requests were too recent to know whether they have a response.",
                self.network.waiting()
            );
        }
    }
}
