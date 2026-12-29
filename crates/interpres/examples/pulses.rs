// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Watches a line while another one of the same bus changes, and says how many edges there
//! were. `tests/vm` uses it with the emulator of the Pico, and it also serves on the bench,
//! with a wire from the output to the line.
//!
//! `pulses BUS OUTPUT LINE`: the output goes high once.

use std::{env, time::Duration};

use interpres_client::{Client, EdgeRecord, GpioEdge, StreamRecord};
use interpres_common::edges::Totals;

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let arguments: Vec<_> = env::args().skip(1).collect();
    let [bus, output, line] = &arguments[..] else {
        return Err("pulses BUS OUTPUT LINE".into());
    };
    let (output, line) = (output.parse()?, line.parse()?);
    let client = Client::connect().await?;
    client.acquire(bus).await?;
    client.declare_voltage(bus, 3300).await?;
    let (_, mut stream) = client
        .gpio_watch_edges(bus, &[line], GpioEdge::Both)
        .await?;
    client.gpio_set(bus, output, true).await?;
    tokio::time::sleep(Duration::from_secs(2)).await;
    client.gpio_stop_edges(bus).await?;
    let mut totals = Totals::of(&[line]);
    while let Some(record) = stream.next().await? {
        match record {
            StreamRecord::Data { data, .. } => {
                totals.add(&EdgeRecord::decode(&data).ok_or("it is not an edge")?);
            }
            StreamRecord::Loss(losses) if losses.client > 0 => {
                return Err("this program was too slow".into());
            }
            _ => {}
        }
    }
    let own = totals.lines[&line];
    println!(
        "{} rising, {} falling, {} lost by Linux, {} times lost by the bridge",
        own.rising, own.falling, own.lost, totals.bridge_lost
    );
    client.release(bus).await?;
    Ok(())
}
