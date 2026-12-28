// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Measures a bus through the daemon, for the bench. See `tests/bench/README.md`.
//!
//! The result is what a client gets, which is less than the clock on the wire.

pub mod conditions;
pub mod measurement;

use std::{
    path::PathBuf,
    process::ExitCode,
    time::{Duration, Instant},
};

use clap::{Parser, Subcommand};
use conditions::Conditions;
use interpres_client::{
    ApiError, Bridge, Client, I2cReadRequest, LiveStream, LogicCaptureRequest, SpiTransferRequest,
    StreamRecord, UartParity, UartSettings,
};
use measurement::{Reception, Run, repeat};
use serde_json::{Value, json};

#[derive(Parser)]
pub struct Arguments {
    /// Bus, such as `mcp2221-0001/i2c`
    bus: String,
    /// Independent runs
    #[arg(long, default_value_t = 3)]
    runs: usize,
    /// Directory of the results
    #[arg(long, default_value = "tests/bench/results")]
    output: PathBuf,
    /// What is connected, with its cables and resistors
    #[arg(long)]
    setup: String,
    #[command(subcommand)]
    what: What,
}

#[derive(Subcommand)]
enum What {
    /// Reads registers. It writes nothing.
    I2c {
        #[arg(long, value_parser = byte)]
        address: u8,
        #[arg(long, value_parser = byte)]
        register: u8,
        /// Bytes of each read
        #[arg(long, value_delimiter = ',', default_value = "1,8,32")]
        sizes: Vec<usize>,
        #[arg(long, default_value_t = 1000)]
        count: usize,
    },
    /// Sends a pattern with MOSI and MISO joined. **No chip can be connected:** the
    /// pattern could be an order to erase it
    Spi {
        /// Voltage of the bridge, in millivolts
        #[arg(long)]
        voltage: u32,
        /// Highest clock in Hz, or 0 for the bridge's own
        #[arg(long, default_value_t = 0)]
        clock: u32,
        #[arg(long, value_delimiter = ',', default_value = "1,32,256")]
        sizes: Vec<usize>,
        #[arg(long, default_value_t = 1000)]
        count: usize,
        /// The voltage of the signals was measured with a multimeter
        #[arg(long)]
        signals_checked: bool,
    },
    /// Counts what another adapter sends. Interpres only listens.
    Can {
        #[arg(long)]
        bitrate: u32,
        #[command(flatten)]
        reception: Listening,
    },
    /// Counts what another port sends, with 8 bits, no parity and 1 stop bit
    Uart {
        #[arg(long)]
        baud: u32,
        #[command(flatten)]
        reception: Listening,
    },
    /// Captures with a logic analyzer
    Logic {
        /// Samples per second
        #[arg(long)]
        rate: u64,
        #[arg(long)]
        samples: u64,
        /// Voltage of the circuit, in millivolts
        #[arg(long)]
        voltage: u32,
    },
}

#[derive(clap::Args)]
struct Listening {
    #[arg(long, default_value_t = 20)]
    seconds: u64,
    /// Frames or bytes that the other side sends in each run
    #[arg(long)]
    sent: Option<u64>,
}

fn byte(text: &str) -> Result<u8, String> {
    let number = match text.strip_prefix("0x") {
        Some(digits) => u8::from_str_radix(digits, 16),
        None => text.parse(),
    };
    number.map_err(|error| error.to_string())
}

/// One run of every size.
async fn i2c(client: &Client, bus: &str, request: I2cReadRequest, count: usize) -> Run {
    repeat(count, request.length as usize, async || {
        client.i2c_read(bus, request).await.map(drop)
    })
    .await
}

async fn spi(client: &Client, bus: &str, request: &SpiTransferRequest, count: usize) -> Run {
    repeat(count, request.data.len(), async || {
        let answer = client.spi_transfer(bus, request).await?;
        if answer.data == request.data {
            return Ok(());
        }
        Err(ApiError::new(
            interpres_client::ErrorCode::BusFailure,
            "what arrived is not what was sent",
            "Check that MOSI and MISO are joined.",
        ))
    })
    .await
}

/// Reads until the time ends. Returns the bytes, what was lost and how long the data took.
async fn listen(stream: &mut LiveStream, time: Duration) -> Result<(u64, u64, Duration), ApiError> {
    let end = tokio::time::Instant::now() + time;
    let (mut bytes, mut lost) = (0, 0);
    let (mut first, mut last) = (None, Instant::now());
    while let Ok(record) = tokio::time::timeout_at(end, stream.next()).await {
        match record? {
            Some(StreamRecord::Data { data, .. }) => {
                last = Instant::now();
                first.get_or_insert(last);
                bytes += data.len() as u64;
            }
            Some(StreamRecord::Loss(losses)) => lost = losses.client + losses.source,
            Some(StreamRecord::End { .. }) | None => break,
            Some(_) => {}
        }
    }
    Ok((bytes, lost, first.map_or(time, |first| last - first)))
}

async fn measure(client: &Client, arguments: &Arguments) -> Result<Vec<Value>, ApiError> {
    let bus = arguments.bus.as_str();
    let mut results = Vec::new();
    match &arguments.what {
        What::I2c {
            address,
            register,
            sizes,
            count,
        } => {
            for size in sizes {
                let request = I2cReadRequest {
                    address: *address,
                    register: (*register).into(),
                    register_bytes: 1,
                    length: u32::try_from(*size).unwrap_or(u32::MAX),
                    clock_hz: 0,
                };
                results.push(json!(i2c(client, bus, request, *count).await));
            }
        }
        What::Spi {
            voltage,
            clock,
            sizes,
            count,
            signals_checked,
        } => {
            client.declare_voltage(bus, *voltage).await?;
            let request = |size| SpiTransferRequest {
                // Zeros would also arrive through a loose cable.
                data: (0..=255).cycle().skip(0xa5).take(size).collect(),
                mode: 0,
                clock_hz: *clock,
                cs_high: false,
                signals_checked: *signals_checked,
            };
            // The first one asks for a confirmation, which is not part of the time.
            client.spi_transfer(bus, &request(1)).await?;
            for size in sizes {
                results.push(json!(spi(client, bus, &request(*size), *count).await));
            }
        }
        What::Can { bitrate, reception } => {
            let (_, mut stream) = client.can_monitor(bus, *bitrate).await?;
            println!("Send now, for less than {} s", reception.seconds);
            let time = Duration::from_secs(reception.seconds);
            let (_, _, active) = listen(&mut stream, time).await?;
            let totals = client.can_statistics(bus).await?;
            results.push(json!(Reception::new(
                "frames",
                active,
                totals.frames,
                totals.lost,
                reception.sent
            )));
        }
        What::Uart { baud, reception } => {
            let settings = UartSettings {
                baud: *baud,
                data_bits: 8,
                parity: UartParity::None,
                stop_bits: 1,
            };
            let (_, mut stream) = client.uart_monitor(bus, &settings).await?;
            println!("Send now, for less than {} s", reception.seconds);
            let time = Duration::from_secs(reception.seconds);
            let (bytes, lost, active) = listen(&mut stream, time).await?;
            results.push(json!(Reception::new(
                "bytes",
                active,
                bytes,
                lost,
                reception.sent
            )));
        }
        What::Logic {
            rate,
            samples,
            voltage,
        } => {
            client.declare_voltage(bus, *voltage).await?;
            let request = LogicCaptureRequest {
                channels: Vec::new(),
                rate_hz: *rate,
                samples: *samples,
                ..LogicCaptureRequest::default()
            };
            let start = Instant::now();
            let capture = client.logic_capture(bus, &request).await?;
            results.push(json!({
                "rate_hz": capture.rate_hz,
                "problem": capture.problem,
                "reception": Reception::new(
                    "samples",
                    start.elapsed(),
                    capture.samples,
                    0,
                    Some(capture.requested),
                ),
            }));
        }
    }
    Ok(results)
}

/// The version that the bridge says over USB, which changes with its firmware.
fn usb_release(bridge: &Bridge) -> String {
    let path = format!("/sys/bus/usb/devices/{}/bcdDevice", bridge.port);
    std::fs::read_to_string(path).map_or_else(|_| "unknown".into(), |text| text.trim().into())
}

/// Whether a run has an error, or loses something without saying it.
fn failed(result: &Value) -> bool {
    let reception = result.get("reception").unwrap_or(result);
    result.get("error").is_some_and(|error| !error.is_null())
        || reception.get("accounted_for") == Some(&Value::Bool(false))
}

pub async fn run(
    client: &Client,
    arguments: &Arguments,
    check: impl Fn(Duration) -> Result<Conditions, String>,
) -> Result<bool, String> {
    let show = |error: ApiError| error.to_string();
    let capabilities = client.capabilities().await.map_err(show)?;
    let bridge = capabilities
        .bridges
        .iter()
        .find(|bridge| bridge.buses.iter().any(|bus| bus.id == arguments.bus))
        .ok_or_else(|| format!("{} is not connected", arguments.bus))?;

    let mut runs = Vec::new();
    let mut good = true;
    for number in 1..=arguments.runs {
        let conditions = check(Duration::from_secs(2))?;
        client.acquire(&arguments.bus).await.map_err(show)?;
        let results = measure(client, arguments).await;
        let released = client.release(&arguments.bus).await;
        let (results, error) = match results {
            Ok(results) => (results, released.err()),
            Err(error) => (Vec::new(), Some(error)),
        };
        let error = error.map(|error| error.to_string());
        good &= error.is_none() && !results.iter().any(failed);
        println!("run {number}: {}", json!(results));
        if let Some(error) = &error {
            println!("run {number}: {error}");
        }
        runs.push(json!({"conditions": conditions, "results": results, "error": error}));
    }

    let now = jiff::ZonedDateTime::now();
    let document = json!({
        "format": 1,
        "date": now.timestamp().to_string(),
        "program": capabilities.program_version,
        "command": std::env::args().skip(1).collect::<Vec<_>>(),
        "bridge": {
            "model": bridge.model,
            "usb_id": bridge.usb_id,
            "usb_release": usb_release(bridge),
        },
        "bus": arguments.bus,
        "setup": arguments.setup,
        "good": good,
        "runs": runs,
    });
    let name = format!(
        "{}-measure-{}.json",
        now.strftime("%Y%m%d-%H%M%S"),
        arguments.bus.replace('/', "-")
    );
    let path = arguments.output.join(name);
    std::fs::create_dir_all(&arguments.output)
        .and_then(|()| std::fs::write(&path, format!("{document:#}\n")))
        .map_err(|error| format!("{}: {error}", path.display()))?;
    println!("{}", path.display());
    Ok(good)
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let arguments = Arguments::parse();
    let result = match Client::connect().await {
        Ok(client) => run(&client, &arguments, conditions::check).await,
        Err(error) => Err(error.to_string()),
    };
    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => {
            eprintln!("A run failed. Keep the file, and find out why before measuring again.");
            ExitCode::FAILURE
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::from(2)
        }
    }
}
