// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The `modbus tcp` commands.

use std::{path::PathBuf, time::Duration};

use clap::{Args, Subcommand};
use interpres_client::{ApiError, Client};
use interpres_decoders::modbus::DIRECT_UNIT;
use tokio::time::{MissedTickBehavior, interval};

use crate::{
    agent::Agent,
    modbus::{Table, answered, asked, questions, shown, wrong},
    output::{self, Report},
    sensors::clock,
    traffic::now_ns,
    uart::{seconds, until},
};

/// Any device, since the unit of the network is written apart.
const ANY_DEVICE: u8 = 1;
const SHORTEST: Duration = Duration::from_secs(1);

#[derive(Subcommand)]
pub enum Tcp {
    /// Read coils or registers from a device. This sends requests to it.
    Read(TcpArguments),
}

#[derive(Args)]
pub struct TcpArguments {
    /// Address or name of the device, such as `192.168.1.50`. The port is 502, unless
    /// it is written as in `192.168.1.50:1502`.
    address: String,
    /// What to read.
    #[arg(required_unless_present = "map", requires = "start")]
    table: Option<Table>,
    /// First address, with the number that travels on the network, from 0.
    start: Option<u16>,
    /// How many.
    #[arg(default_value = "1")]
    count: u16,
    /// Read the values of a file, with their names and units.
    #[arg(long, value_name = "FILE", conflicts_with_all = ["table", "start"])]
    map: Option<PathBuf>,
    /// 255 if the device is directly on the network, or the one behind a gateway.
    #[arg(short, long, default_value_t = DIRECT_UNIT)]
    unit: u8,
    /// Repeat every so many seconds, at least 1, until Ctrl+C or a failure.
    #[arg(short, long, value_name = "SECONDS", value_parser = seconds)]
    every: Option<Duration>,
    /// Seconds that the device has to answer.
    #[arg(long, value_name = "SECONDS", default_value = "1", value_parser = seconds)]
    wait: Duration,
}

pub async fn read(
    client: &Client,
    arguments: &TcpArguments,
    json: bool,
) -> Result<Report, ApiError> {
    if arguments.every.is_some_and(|every| every < SHORTEST) {
        return Err(wrong("The shortest interval is 1 second".into()));
    }
    let (map, requests) = questions(
        arguments.map.as_deref(),
        ANY_DEVICE,
        arguments.table,
        arguments.start,
        arguments.count,
    )?;
    eprintln!(
        "Reading sends requests to the device. Interpres cannot know who else uses it: check \
         that it accepts one more connection.\nSome devices change when they are read. Check \
         the manual."
    );
    if arguments.unit != DIRECT_UNIT {
        eprintln!(
            "The unit {} can be behind a gateway, on a serial network that has another master.",
            arguments.unit
        );
    }
    let agent = Agent::start();
    let device = client
        .modbus_tcp_connect(&arguments.address, arguments.unit)
        .await?;
    drop(agent);
    eprintln!("Connected to {}, unit {}.", device.address, device.unit);
    let mut turns = interval(arguments.every.unwrap_or(SHORTEST));
    // After a slow answer, the next one also waits.
    turns.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let result = until(None, async || {
        turns.tick().await;
        if arguments.every.is_some() && !json {
            let header = Report::Live {
                json: serde_json::Value::Null,
                text: format!("{}\n", clock(now_ns())),
            };
            if !output::print_now(&header, json) {
                return Ok(false);
            }
        }
        for request in &requests {
            let mut question = asked(request, arguments.wait);
            question.device = arguments.unit;
            let time_ns = now_ns();
            let answer = client.modbus_tcp_read(&device.bus, &question).await?;
            let mut report = shown(map.as_ref(), request, &answered(request, answer));
            if let Report::Live { json, .. } = &mut report {
                json["time_us"] = (time_ns / 1000).into();
                json["address"] = device.address.clone().into();
                json["device"] = arguments.unit.into();
            }
            // Now, so that a later failure does not hide it.
            if !output::print_now(&report, json) {
                return Ok(false);
            }
        }
        Ok(arguments.every.is_some())
    })
    .await;
    // A failure already closed it.
    let closed = client.modbus_tcp_close(&device.bus).await;
    result?;
    closed.map(|()| Report::Nothing)
}
