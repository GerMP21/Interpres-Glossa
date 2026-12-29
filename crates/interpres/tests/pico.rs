// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! A Raspberry Pi Pico with the firmware Pico USB I/O Board, with simulated buses.

mod common;

use std::sync::Arc;

use common::{client, serve};
use interpres::{
    hardware::Adapters,
    sim::{AdcInput, GpioChip, I2cBus, SerialLine, SpiBus, adapters},
};
use interpres_client::{
    Client, EdgeEvent, EdgeRecord, ErrorCode, GpioEdge, I2cReadRequest, LiveStream, Losses,
    ReceptionErrors, SpiTransferRequest, StreamKind, StreamRecord, UartParity, UartSettings,
};
use interpres_testing::{Bus, Sysfs};
use rustix::io::Errno;
use tokio::sync::mpsc::Sender;

const MODULE: [&str; 4] = ["pico-i2c", "dln2-spi", "pico-gpio", "pico-adc"];

struct Setup {
    bus: Bus,
    sysfs: Sysfs,
    i2c: I2cBus,
    spi: SpiBus,
    chip: GpioChip,
    service: Sender<()>,
}

fn plug(sysfs: &Sysfs) {
    sysfs.plug_pico("1-2", "0015", 0);
    sysfs.load_pico("1-2", MODULE, 9);
    sysfs.pico_spi("1-2", 9, 1);
}

async fn setup() -> Setup {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    plug(&sysfs);
    let (i2c, spi, chip) = (I2cBus::new(), SpiBus::joined(), GpioChip::new(29));
    let input = AdcInput::default();
    for channel in 0..4 {
        input.set(channel, 2048, Some(0.805_664_062));
    }
    let (chips, line) = (spi.clone(), SerialLine::new());
    line.set_errors(ReceptionErrors::default());
    let adapters = Adapters {
        spi: Arc::new(move |_| chips.adapter()),
        uart: Arc::new(move |_| line.adapter()),
        ..adapters(&i2c, &chip, &input)
    };
    let service = serve(&bus, &sysfs, "pico = true", adapters).await;
    Setup {
        bus,
        sysfs,
        i2c,
        spi,
        chip,
        service,
    }
}

async fn ready(client: &Client, bus: &str) {
    client.acquire(bus).await.expect("it is free");
    client.declare_voltage(bus, 3300).await.expect("valid");
}

#[tokio::test]
async fn its_pins_and_channels_are_only_the_ones_of_the_circuit() {
    let setup = setup().await;
    let client = client(&setup.bus).await;
    let gpio = "pico-e660/gpio";
    ready(&client, gpio).await;
    for (line, keeper) in [(4, "I2C"), (18, "SPI"), (8, "serial"), (23, "Pico")] {
        let error = client.gpio_set(gpio, line, true).await;
        let error = error.expect_err("it belongs to another bus");
        assert_eq!(error.code, ErrorCode::Unsupported);
        assert!(error.message.contains(keeper), "{error}");
        assert!(client.gpio_get(gpio, line).await.is_err());
    }
    assert_eq!(setup.chip.outputs(), [0_usize; 0]);
    client.gpio_set(gpio, 7, true).await.expect("it is free");
    let bridges = client.bridges().await.expect("it lists them");
    assert!(bridges[0].is_only_output(25) && !bridges[0].is_only_output(2));
    assert_eq!(setup.chip.outputs(), [7]);
    let error = client.declare_voltage(gpio, 5000).await;
    assert!(error.expect_err("5 V").message.contains("only 3.3 V"));

    let adc = "pico-e660/adc";
    client.acquire(adc).await.expect("it is free");
    assert_eq!(client.adc_channels(adc).await.expect("it lists"), [0, 1, 2]);
    let reading = client.adc_read(adc, 1, None).await.expect("it reads");
    assert!((reading.millivolts - 1650.0).abs() < 0.01, "{reading:?}");
    assert_eq!(reading.max_raw, 4095);
    assert!(reading.reference.starts_with("3.3 V"), "{reading:?}");
    assert_eq!(reading.notes, ["Channel 1 is GP27."]);
    let error = client.adc_read(adc, 3, None).await;
    let error = error.expect_err("it measures the supply of the board");
    assert!(error.message.contains("does not measure the circuit"));
}

#[tokio::test]
async fn an_unfinished_spi_transfer_ends_the_use_of_spi() {
    let setup = setup().await;
    let client = client(&setup.bus).await;
    let (first, second) = ("pico-e660/spi", "pico-e660/spi-cs1");
    ready(&client, first).await;
    ready(&client, second).await;
    let request = SpiTransferRequest {
        data: vec![1, 2, 3],
        ..SpiTransferRequest::default()
    };
    client.spi_transfer(first, &request).await.expect("works");
    setup.spi.fail_with(Some(Errno::TIMEDOUT));
    let error = client.spi_transfer(first, &request).await;
    let error = error.expect_err("the board did not answer");
    assert_eq!(error.code, ErrorCode::Timeout);
    assert!(error.message.contains("unknown"));

    // The board could answer now, and it would look like another answer.
    setup.spi.fail_with(None);
    let sent = setup.spi.log().len();
    for bus in [first, second] {
        let error = client.spi_transfer(bus, &request).await;
        let error = error.expect_err("the late answer can arrive");
        assert_eq!(error.code, ErrorCode::Degraded);
        assert!(error.message.contains("nothing was sent"), "{error}");
    }
    client.release(first).await.expect("it is ours");
    ready(&client, first).await;
    assert!(client.spi_transfer(first, &request).await.is_err());
    assert_eq!(setup.spi.log().len(), sent, "nothing reached the board");
    // The rest goes on.
    let gpio = "pico-e660/gpio";
    client.acquire(gpio).await.expect("it is free");
    client.gpio_get(gpio, 7).await.expect("it works");

    let mut watch = client.watch().await.expect("it subscribes");
    setup.sysfs.unplug("1-2");
    plug(&setup.sysfs);
    setup.service.send(()).await.expect("the service runs");
    for _ in 0..2 {
        watch.next().await.expect("it is announced");
    }
    ready(&client, first).await;
    client.spi_transfer(first, &request).await.expect("works");
}

#[tokio::test]
async fn i2c_looks_for_devices_without_writing_and_repeats_nothing() {
    let setup = setup().await;
    // What the driver announces: no writes without data.
    setup.i2c.set_functions(0x0efe_0001);
    setup.i2c.add(0x76, &[(0xd0, &[0x60])]);
    let client = client(&setup.bus).await;
    let bus = "pico-e660/i2c";
    client.acquire(bus).await.expect("it is free");
    let scan = client.i2c_scan(bus).await.expect("it works");
    assert_eq!(scan.present, [0x76]);
    assert_eq!(scan.probed_by_reading.len(), 112);
    assert!(
        !setup
            .i2c
            .log()
            .iter()
            .any(|entry| entry.starts_with("Quick"))
    );

    let before = setup.i2c.log().len();
    setup.i2c.fail_with(Some(Errno::AGAIN));
    let request = I2cReadRequest {
        address: 0x76,
        register: 0xd0,
        register_bytes: 1,
        length: 1,
        clock_hz: 0,
    };
    let error = client.i2c_read(bus, request).await;
    let error = error.expect_err("another master won");
    assert!(error.message.contains("Another master"), "{error}");
    assert_eq!(setup.i2c.log().len(), before + 1, "it was not repeated");
}

#[tokio::test]
async fn its_serial_ports_refuse_the_speeds_that_it_changes() {
    let setup = setup().await;
    let client = client(&setup.bus).await;
    let settings = |baud| UartSettings {
        baud,
        data_bits: 8,
        parity: UartParity::None,
        stop_bits: 1,
    };
    for bus in ["uart1", "uart3", "uart5", "uart7"].map(|port| format!("pico-e660/{port}")) {
        client.acquire(&bus).await.expect("it is free");
        let error = client.uart_monitor(&bus, &settings(75)).await;
        let error = error.expect_err("it is too slow");
        assert!(error.message.contains("96 baud"), "{error}");
        let (port, _stream) = client
            .uart_monitor(&bus, &settings(96))
            .await
            .expect("opens");
        assert!(port.errors_available);
        client.release(&bus).await.expect("it is ours");
    }
    let error = client.acquire("pico-e660/uart9").await;
    assert_eq!(error.expect_err("not serial").code, ErrorCode::UnknownBus);
}

const GPIO: &str = "pico-e660/gpio";
/// More edges than the queue of a program in the daemon.
const TOTAL: usize = 60_000;

fn rising(line: u32, lost: u64) -> EdgeRecord {
    EdgeRecord {
        event: EdgeEvent::Rising,
        line,
        lost,
    }
}

fn falling(line: u32) -> EdgeRecord {
    EdgeRecord {
        event: EdgeEvent::Falling,
        line,
        lost: 0,
    }
}

/// Reads until it has some edges, or the end, whose reason it returns too.
async fn edges(stream: &mut LiveStream, count: usize) -> (Vec<EdgeRecord>, Losses, String) {
    let (mut found, mut losses) = (Vec::new(), Losses::default());
    while found.len() < count {
        match stream.next().await.expect("it is valid") {
            Some(StreamRecord::Data { data, .. }) => {
                found.push(EdgeRecord::decode(&data).expect("it is an edge"));
            }
            Some(StreamRecord::Loss(totals)) => losses = totals,
            Some(StreamRecord::End { reason }) => return (found, losses, reason),
            _ => {}
        }
    }
    (found, losses, String::new())
}

fn session(setup: &Setup, id: &str, file: &str) -> String {
    let path = setup.bus.directory().join("sessions").join(id).join(file);
    std::fs::read_to_string(path).unwrap_or_default()
}

/// The last operation with a name.
fn operation(setup: &Setup, id: &str, name: &str) -> serde_json::Value {
    let text = session(setup, id, "transacciones.jsonl");
    let mut lines = text
        .lines()
        .map(|line| serde_json::from_str(line).expect("valid"));
    lines
        .rfind(|line: &serde_json::Value| line["operation"] == name)
        .unwrap_or_default()
}

#[tokio::test]
async fn every_edge_arrives_and_is_recorded_with_its_losses() {
    let setup = setup().await;
    setup.sysfs.pico_edges("1-2", 7);
    let client = client(&setup.bus).await;
    ready(&client, GPIO).await;
    let (started, mut stream) = client
        .gpio_watch_edges(GPIO, &[2, 6], GpioEdge::Both)
        .await
        .expect("they can be watched");
    assert_eq!(started.file, "flancos-1.csv");
    assert_eq!(stream.kind(), StreamKind::Edges);
    setup.chip.drive(2, true);
    setup.chip.drive(6, true);
    setup.chip.drive(2, false);
    // It can be read meanwhile, but not be an output.
    let (first, losses, _) = edges(&mut stream, 3).await;
    assert_eq!(first, [rising(2, 0), rising(6, 0), falling(2)]);
    assert_eq!(losses, Losses::default());
    assert!(client.gpio_get(GPIO, 6).await.expect("it reads"));
    let error = client.gpio_set(GPIO, 2, true).await.expect_err("watched");
    assert!(error.message.contains("being watched"), "{error}");
    let again = client.gpio_watch_edges(GPIO, &[7], GpioEdge::Both).await;
    assert!(again.is_err());
    // Another line can be an output, and stays when it ends.
    client.gpio_set(GPIO, 7, true).await.expect("it is free");

    setup.chip.drop_edges(2, 20);
    setup.sysfs.pico_edges("1-2", 9);
    setup.chip.drive(2, true);
    let (second, losses, _) = edges(&mut stream, 2).await;
    let lost = EdgeRecord {
        event: EdgeEvent::BridgeLost,
        line: 0,
        lost: 2,
    };
    assert_eq!(second, [rising(2, 20), lost]);
    assert_eq!((losses.source, losses.source_unknown), (20, true));
    client.gpio_stop_edges(GPIO).await.expect("it stops");
    let (_, _, reason) = edges(&mut stream, 1).await;
    assert_eq!(reason, "stopped");
    assert_eq!(setup.chip.outputs(), [7]);
    assert!(!setup.chip.is_watched());

    let file = session(&setup, &started.session, "flancos-1.csv");
    let events: Vec<_> = file
        .lines()
        .map(|line| line.split_once(',').expect("it has fields").1)
        .collect();
    assert_eq!(
        events,
        [
            "line,event,lost",
            "2,rising,0",
            "6,rising,0",
            "2,falling,0",
            "2,rising,20",
            ",bridge_lost,2",
        ]
    );
    let end = operation(&setup, &started.session, "gpio.edges");
    assert_eq!(end["result"], "ok", "{end}");
    let details = &end["details"];
    assert_eq!(
        details["lines"],
        serde_json::json!([
            { "line": 2, "rising": 2, "falling": 1, "lost": 20 },
            { "line": 6, "rising": 1, "falling": 0, "lost": 0 },
        ])
    );
    assert_eq!(
        (&details["bridge_lost"], &details["last_unknown"]),
        (&2.into(), &true.into())
    );
    let text = session(&setup, &started.session, "transacciones.jsonl");
    for reason in ["kernel_queue_full", "bridge_queue_full"] {
        assert!(text.contains(reason), "{text}");
    }
    // Each request says what it watches, and one that arrives late has another file.
    let begin = operation(&setup, &started.session, "gpio.watch");
    assert_eq!(begin["parameters"]["lines"], serde_json::json!([2, 6]));
    let (started, _stream) = client
        .gpio_watch_edges(GPIO, &[6], GpioEdge::Falling)
        .await
        .expect("they can be watched again");
    assert_eq!(started.file, "flancos-2.csv");
}

#[tokio::test]
async fn what_cannot_be_watched_is_refused() {
    let setup = setup().await;
    let client = client(&setup.bus).await;
    ready(&client, GPIO).await;
    let refused = async |lines: &[u32]| {
        let result = client.gpio_watch_edges(GPIO, lines, GpioEdge::Both).await;
        let error = result.expect_err("it is refused");
        assert_eq!(error.code, ErrorCode::Unsupported, "{error}");
        format!("{error}")
    };
    // An older driver hides its losses.
    let text = refused(&[2]).await;
    assert!(
        text.contains("newer version of its kernel module"),
        "{text}"
    );
    setup.sysfs.pico_edges("1-2", 0);
    client.gpio_set(GPIO, 7, true).await.expect("it is free");
    for (lines, reason) in [
        (&[2, 7][..], "your output"),
        (&[2, 18], "the SPI bus"),
        (&[2, 3, 2], "twice"),
        (&[25], "only be an output"),
        (&[], "From 1"),
    ] {
        let text = refused(lines).await;
        assert!(text.contains(reason), "{text}");
    }
    assert_eq!(setup.chip.outputs(), [7]);
    assert!(!setup.chip.is_watched());
}

#[tokio::test]
async fn watching_ends_with_the_board_and_with_its_client() {
    let setup = setup().await;
    setup.sysfs.pico_edges("1-2", 0);
    let first = client(&setup.bus).await;
    ready(&first, GPIO).await;
    let (started, mut stream) = first
        .gpio_watch_edges(GPIO, &[2], GpioEdge::Rising)
        .await
        .expect("it can be watched");
    setup.chip.drive(2, true);
    setup.chip.drive(2, false);
    assert_eq!(edges(&mut stream, 1).await.0, [rising(2, 0)]);
    setup.chip.unplug();
    let (rest, _, reason) = edges(&mut stream, 1).await;
    assert!(rest.is_empty() && reason != "stopped", "{reason}");
    let end = operation(&setup, &started.session, "gpio.edges");
    assert_eq!(end["error"]["code"], "disconnected", "{end}");
    assert_eq!(end["details"]["lines"][0]["rising"], 1);

    // Without any edge there is no file, but there is a record.
    drop(stream);
    let (started, stream) = first
        .gpio_watch_edges(GPIO, &[3], GpioEdge::Both)
        .await
        .expect("it can be watched");
    drop((first, stream));
    let second = client(&setup.bus).await;
    while second.acquire(GPIO).await.is_err() {
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert!(!setup.chip.is_watched());
    let end = operation(&setup, &started.session, "gpio.edges");
    assert_eq!(
        (&end["result"], &end["details"]["sha256"]),
        (&"ok".into(), &"".into())
    );
    assert_eq!(session(&setup, &started.session, &started.file), "");
}

#[tokio::test]
async fn a_stopped_program_only_loses_its_own_edges() {
    let setup = setup().await;
    setup.sysfs.pico_edges("1-2", 0);
    let client = client(&setup.bus).await;
    ready(&client, GPIO).await;
    let (started, mut stream) = client
        .gpio_watch_edges(GPIO, &[2], GpioEdge::Both)
        .await
        .expect("it can be watched");
    let mut slow = client.subscribe(GPIO).await.expect("it can look too");
    let reader = tokio::spawn(async move { edges(&mut stream, usize::MAX).await });
    for group in 0..TOTAL / 100 {
        for edge in 0..100 {
            setup.chip.drive(2, edge % 2 == 0);
        }
        if group % 5 == 0 {
            tokio::time::sleep(std::time::Duration::from_millis(2)).await;
        }
    }
    client.gpio_stop_edges(GPIO).await.expect("it stops");
    let (all, losses, _) = reader.await.expect("it reads");
    assert_eq!(losses.client, 0);
    let arrived = all.len() as u64 + all.iter().map(|edge| edge.lost).sum::<u64>();
    assert_eq!(arrived, TOTAL as u64);
    let (few, losses, reason) = edges(&mut slow, usize::MAX).await;
    assert_eq!(reason, "stopped");
    assert!(losses.client > 0);
    assert_eq!(few.len() as u64 + losses.client, all.len() as u64);
    let end = operation(&setup, &started.session, "gpio.edges");
    let line = &end["details"]["lines"][0];
    let count = |name: &str| line[name].as_u64().expect("a number");
    let recorded = count("rising") + count("falling") + count("lost");
    assert_eq!(
        recorded + end["details"]["not_stored"].as_u64().unwrap_or(0),
        arrived
    );
}
