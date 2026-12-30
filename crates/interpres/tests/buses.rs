// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Every bus has its object, with its own state.

mod common;

use std::{
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use common::client;
use interpres::{hardware::Adapters, sim::CanBus};
use interpres_client::{
    BUS_NAME, BusState, BusStatus, ChangeKind, ErrorCode, StateWatch, bus_path,
};
use interpres_testing::{Bus, Sysfs};
use tokio::time::timeout;
use zbus::Connection;

const I2C: &str = "mcp2221-0001/i2c";
const CAN: &str = "candlelight-0001/can0";

async fn introspect(connection: &Connection, bus: &str) -> Result<String, String> {
    let interface = Some("org.freedesktop.DBus.Introspectable");
    let path = bus_path(bus);
    let reply = connection
        .call_method(Some(BUS_NAME), path.as_str(), interface, "Introspect", &())
        .await
        .map_err(|error| error.to_string())?;
    Ok(reply.body().deserialize().expect("it is text"))
}

/// The interfaces of the object of a bus that belong to Interpres.
async fn interfaces(connection: &Connection, bus: &str) -> Vec<String> {
    let xml = introspect(connection, bus).await.expect("it exists");
    let names = xml.split("<interface name=\"eco.interpres.").skip(1);
    let mut names: Vec<_> = names
        .filter_map(|rest| rest.split('"').next().map(str::to_owned))
        .collect();
    names.sort();
    names
}

async fn next(watch: &mut StateWatch) -> BusStatus {
    timeout(Duration::from_secs(20), watch.next())
        .await
        .expect("the change is announced")
        .expect("the daemon runs")
}

#[tokio::test]
async fn each_bus_has_an_object_with_the_interfaces_of_its_protocol() {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    let notify = common::serve(&bus, &sysfs, "", CanBus::new().adapters()).await;
    let client = client(&bus).await;
    let connection = bus.connect().await;
    let mut watch = client.watch().await.expect("it subscribes");
    let missing = introspect(&connection, I2C).await;
    assert!(missing.is_err_and(|error| error.contains("UnknownObject")));

    sysfs.plug_mcp2221("1-2", Some("0001"), 8);
    sysfs.plug_can("1-3", Some("0001"), 0);
    notify.send(()).await.expect("the service runs");
    for _ in 0..2 {
        let change = watch.next().await.expect("the daemon runs");
        assert_eq!(change.kind, ChangeKind::Connected);
    }
    for (bus, expected) in [
        (I2C, &["Bus", "I2c"][..]),
        ("mcp2221-0001/gpio", &["Bus", "Gpio", "Stream"]),
        ("mcp2221-0001/adc", &["Adc", "Bus"]),
        (
            "mcp2221-0001/uart0",
            &["Bus", "Lora", "Modbus", "Stream", "Uart"],
        ),
        (CAN, &["Bus", "Can", "Stream"]),
    ] {
        assert_eq!(interfaces(&connection, bus).await, expected, "{bus}");
    }

    // Any object that is not there gives the same error.
    client.acquire(I2C).await.expect("it is free");
    sysfs.unplug("1-2");
    notify.send(()).await.expect("the service runs");
    let change = watch.next().await.expect("the daemon runs");
    assert_eq!(change.kind, ChangeKind::Disconnected);
    let missing = introspect(&connection, I2C).await;
    assert!(missing.is_err_and(|error| error.contains("UnknownObject")));
    let error = client.i2c_scan(I2C).await.expect_err("it is gone");
    assert_eq!(error.code, ErrorCode::UnknownBus);
    assert_eq!(error.bus.as_deref(), Some(I2C));
    assert!(error.action.contains("Check the connection"), "{error}");
    assert_eq!(interfaces(&connection, CAN).await.len(), 3);
}

#[tokio::test]
async fn capabilities_say_the_bridge_the_limits_and_the_voltage_of_each_bus() {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_mcp2221("1-2", Some("0001"), 8);
    let _notify = common::serve(&bus, &sysfs, "", CanBus::new().adapters()).await;
    let (owner, other) = (client(&bus).await, client(&bus).await);
    owner.acquire(I2C).await.expect("it is free");
    let check = owner.declare_voltage(I2C, 3300).await;
    check.expect("it is a valid voltage");

    let found = other.capabilities().await.expect("it answers");
    let bridge = &found.bridges[0];
    assert_eq!(
        (bridge.id.as_str(), found.bridges.len()),
        ("mcp2221-0001", 1)
    );
    assert!(!bridge.limits.is_empty());
    assert_eq!(found.status.len(), bridge.buses.len());
    for status in &found.status {
        assert!(bridge.buses.iter().any(|bus| bus.id == status.bus));
        let expected = if status.bus == I2C {
            (BusState::InUse, 3300)
        } else {
            (BusState::Free, 0)
        };
        assert_eq!((status.state, status.voltage_mv), expected);
    }
}

#[tokio::test]
async fn every_client_hears_who_takes_and_leaves_a_bus() {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_mcp2221("1-2", Some("0001"), 8);
    let _notify = common::serve(&bus, &sysfs, "", CanBus::new().adapters()).await;
    let other = client(&bus).await;
    let mut watch = other.watch_states().await.expect("it subscribes");
    let label = format!("(PID {})", std::process::id());

    let owner = client(&bus).await;
    owner.acquire(I2C).await.expect("it is free");
    let status = next(&mut watch).await;
    assert_eq!((status.bus.as_str(), status.state), (I2C, BusState::InUse));
    assert!(status.client.contains(&label), "{}", status.client);
    owner.declare_voltage(I2C, 5000).await.expect("it is valid");
    assert_eq!(next(&mut watch).await.voltage_mv, 5000);
    owner.release(I2C).await.expect("it has it");
    let status = next(&mut watch).await;
    assert_eq!((status.state, status.voltage_mv), (BusState::Free, 0));
    assert_eq!(status.client, "");

    // A client that dies does not say goodbye.
    let connection = bus.connect().await;
    let dying = interpres_client::Client::with_connection(&connection).await;
    dying.expect("it answers").acquire(I2C).await.expect("free");
    assert_eq!(next(&mut watch).await.state, BusState::InUse);
    connection.close().await.expect("it closes");
    assert_eq!(next(&mut watch).await.state, BusState::Free);
}

#[tokio::test]
async fn a_stuck_bus_is_announced_until_the_kernel_returns() {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_can("1-3", Some("0001"), 0);
    let stuck = Arc::new(AtomicBool::new(true));
    let blocked = Arc::clone(&stuck);
    let adapters = Adapters {
        can: Arc::new(move |_| {
            while blocked.load(Ordering::SeqCst) {
                thread::sleep(Duration::from_millis(10));
            }
            Box::new(CanBus::new())
        }),
        ..CanBus::new().adapters()
    };
    let _notify = common::serve(&bus, &sysfs, "can_listen = true", adapters).await;
    let (owner, other) = (client(&bus).await, client(&bus).await);
    let mut watch = other.watch_states().await.expect("it subscribes");
    owner.acquire(CAN).await.expect("it is free");
    assert_eq!(next(&mut watch).await.state, BusState::InUse);

    let error = owner.can_monitor(CAN, 250_000).await;
    assert_eq!(error.expect_err("it is stuck").code, ErrorCode::Timeout);
    let started = Instant::now();
    assert_eq!(next(&mut watch).await.state, BusState::Degraded);
    assert!(started.elapsed() < Duration::from_secs(2));

    stuck.store(false, Ordering::SeqCst);
    let started = Instant::now();
    assert_eq!(next(&mut watch).await.state, BusState::InUse);
    assert!(started.elapsed() < Duration::from_secs(2));
}

/// The commands of the guide that need a bridge.
#[tokio::test]
async fn the_documented_commands_work() {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_mcp2221("1-2", Some("0001"), 8);
    let _notify = common::serve(&bus, &sysfs, "", CanBus::new().adapters()).await;
    let guide = include_str!("../../../docs/api.md");
    let mut outputs = Vec::new();
    for line in guide.lines().filter(|line| line.contains("/Bus/")) {
        let Some(command) = line.strip_prefix("busctl --system ") else {
            continue;
        };
        let mut busctl = Command::new("busctl");
        busctl
            .arg(format!("--address={}", bus.address()))
            .arg("--no-pager")
            .args(command.split(' '));
        let output = tokio::task::spawn_blocking(move || busctl.output());
        let output = output.await.expect("it ends").expect("busctl is installed");
        assert!(output.status.success(), "{line}: {output:?}");
        outputs.push(String::from_utf8(output.stdout).expect("it is text"));
    }
    assert_eq!(outputs.len(), 3);
    assert!(
        guide.contains(&format!("```\n{}```", outputs[0])),
        "{}",
        outputs[0]
    );
    assert!(outputs[1].contains("eco.interpres.I2c"), "{}", outputs[1]);
    assert!(outputs[2].contains("eco.interpres.Uart"), "{}", outputs[2]);
}
