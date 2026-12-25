// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The tool that measures on the bench, with a bus that takes a known time.

#[path = "../../interpres/tests/common/mod.rs"]
mod common;
// The whole program, so that it is compiled with the tests.
#[path = "../examples/measure/main.rs"]
#[allow(dead_code, reason = "the tests do not start it")]
mod program;

use std::{fs, time::Duration};

use clap::Parser;
use interpres::sim::{Accident, I2cBus, SpiBus};
use interpres_client::{Client, SpiTransferRequest};
use interpres_testing::{Bus, Sysfs};
use program::{
    Arguments,
    conditions::{self, Conditions},
    measurement::{Reception, Run, repeat},
};
use serde_json::Value;

const SPI: &str = "ch341a-usb1-2/spi";

async fn measure(chip: &SpiBus, count: usize) -> Run {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_ch341a("1-2", 3);
    let _notify = common::serve(&bus, &sysfs, "", chip.adapters()).await;
    let client = common::client(&bus).await;
    let buses = client.bus_status().await.expect("it answers");
    assert!(buses.iter().any(|status| status.bus == SPI), "{buses:?}");
    client.acquire(SPI).await.expect("it is free");
    let voltage = client.declare_voltage(SPI, 3300).await;
    voltage.expect("it is a valid voltage");
    let request = SpiTransferRequest {
        data: vec![0; 32],
        mode: 0,
        clock_hz: 0,
        cs_high: false,
        signals_checked: true,
    };
    repeat(count, 32, async || {
        client.spi_transfer(SPI, &request).await.map(drop)
    })
    .await
}

#[tokio::test]
async fn a_known_duration_is_measured() {
    const DURATION: Duration = Duration::from_millis(40);
    let chip = SpiBus::joined();
    chip.after(0, Accident::Slow(DURATION));
    let run = measure(&chip, 20).await;
    assert_eq!((run.completed, &run.error), (20, &None));
    let expected = DURATION.as_secs_f64() * 1e6;
    // Never less than what the bus takes. The rest is the way to the daemon.
    assert!(run.percentile_5_us >= expected, "{run:?}");
    assert!(run.median_us < expected * 1.5, "{run:?}");
    assert!(run.percentile_95_us >= run.median_us, "{run:?}");
    assert!(run.bytes_per_second <= 32.0 / DURATION.as_secs_f64());
    assert!(run.bytes_per_second > 32.0 / DURATION.as_secs_f64() / 2.0);
}

#[tokio::test]
async fn an_error_ends_the_run_and_nothing_is_repeated() {
    let chip = SpiBus::joined();
    chip.after(5, Accident::Failed(rustix::io::Errno::IO));
    let run = measure(&chip, 20).await;
    assert_eq!((run.requested, run.completed), (20, 5));
    assert!(run.error.is_some());
    assert_eq!(chip.log().len(), 6);
}

/// Runs the program with these arguments. Returns if it was good, and its file.
async fn program(client: &Client, arguments: &[&str]) -> (bool, Value) {
    let directory = tempfile::tempdir().expect("there is a place for files");
    let output = directory.path().to_str().expect("it is text");
    let options = [
        "measure",
        "--runs",
        "2",
        "--setup",
        "simulated",
        "--output",
        output,
    ];
    let arguments = Arguments::parse_from(options.iter().chain(arguments));
    // The other tests use the processor at the same time.
    let quiet = |_| {
        Ok(Conditions {
            kernel: String::new(),
            processor: String::new(),
            power_profile: String::new(),
            governor: String::new(),
            power: String::new(),
            load: 0.0,
        })
    };
    let good = program::run(client, &arguments, quiet).await;
    let mut files = fs::read_dir(directory.path()).expect("it exists");
    let file = files
        .next()
        .expect("there is a result")
        .expect("it is there");
    assert!(files.next().is_none());
    let text = fs::read_to_string(file.path()).expect("it can be read");
    let document = serde_json::from_str(&text).expect("it is JSON");
    (good.expect("it measured"), document)
}

#[tokio::test]
async fn the_program_writes_every_run_in_a_file() {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_mcp2221("1-2", Some("0001"), 8);
    let i2c = I2cBus::new();
    i2c.add(0x76, &[(0xd0, &[0x60; 8])]);
    let _notify = common::serve(&bus, &sysfs, "", i2c.adapters()).await;
    let client = common::client(&bus).await;
    let i2c = [
        "mcp2221-0001/i2c",
        "i2c",
        "--address",
        "0x76",
        "--register",
        "0xd0",
    ];
    let short = ["--sizes", "1,8", "--count", "5"];
    let (good, document) = program(&client, &[i2c.as_slice(), &short].concat()).await;
    assert!(good, "{document:#}");
    assert_eq!(document["bridge"]["model"], "MCP2221");
    assert_eq!(document["setup"], "simulated");
    let runs = document["runs"].as_array().expect("there are runs");
    assert_eq!(runs.len(), 2);
    for run in runs {
        assert_eq!(run["results"][0]["completed"], 5, "{run:#}");
        assert_eq!(run["results"][1]["bytes"], 8, "{run:#}");
    }
}

#[tokio::test]
async fn a_failed_run_is_written_and_is_not_good() {
    let chip = SpiBus::joined();
    chip.after(3, Accident::Failed(rustix::io::Errno::IO));
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_ch341a("1-2", 3);
    let _notify = common::serve(&bus, &sysfs, "", chip.adapters()).await;
    let client = common::client(&bus).await;
    let arguments = [
        SPI,
        "spi",
        "--voltage",
        "3300",
        "--signals-checked",
        "--sizes",
        "4",
        "--count",
        "5",
    ];
    let (good, document) = program(&client, &arguments).await;
    assert!(!good, "{document:#}");
    assert!(
        document["runs"][0]["results"][0]["error"].is_string(),
        "{document:#}"
    );
    assert_eq!(document["good"], false);
}

#[test]
fn a_busy_computer_is_refused() {
    let before = "cpu  100 0 100 800 0 0 0 0 0 0\ncpu0 1 1 1 1\n";
    // Of 1000 units, 100 and 600 were of work.
    let quiet = "cpu  150 0 150 1700 0 0 0 0 0 0\n";
    let busy = "cpu  500 0 300 1200 0 0 0 0 0 0\n";
    let load = |after| conditions::load_between(before, after);
    assert_eq!(conditions::accept(load(quiet)), Ok(0.1));
    let error = conditions::accept(load(busy)).expect_err("it is too much");
    assert!(error.contains("60 %"), "{error}");
    for unknown in ["", "cpu  1 2\n", before] {
        assert!(conditions::accept(load(unknown)).is_err());
    }
}

#[test]
fn what_is_neither_received_nor_counted_is_noticed() {
    let reception = |lost, sent| {
        let time = Duration::from_secs(2);
        Reception::new("frames", time, 900, lost, sent)
    };
    assert_eq!(reception(100, Some(1000)).accounted_for, Some(true));
    assert_eq!(reception(0, Some(1000)).accounted_for, Some(false));
    assert_eq!(reception(0, None).accounted_for, None);
    assert!((reception(0, None).per_second - 450.0).abs() < 1e-6);
}
