// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Several clients watch, share and lose bridges.

mod common;

use std::time::Duration;

use common::client;
use interpres::sim::I2cBus;
use interpres_client::{
    BridgeChange, BusState, ChangeKind, Client, ErrorCode, RecordFilter, SessionState, Watch,
};
use interpres_common::session::{Line, Record};
use interpres_testing::{Bus, Sysfs};
use tokio::{sync::mpsc::Sender, time::timeout};

async fn serve(bus: &Bus, sysfs: &Sysfs, flags: &str) -> Sender<()> {
    common::serve(bus, sysfs, flags, I2cBus::new().adapters()).await
}

async fn next(watch: &mut Watch) -> BridgeChange {
    timeout(Duration::from_secs(10), watch.next())
        .await
        .expect("a change arrives in time")
        .expect("the daemon runs")
}

#[tokio::test]
async fn every_client_receives_the_same_changes() {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    let notify = serve(&bus, &sysfs, "").await;
    let (first, second) = (client(&bus).await, client(&bus).await);
    let mut watches = [
        first.watch().await.expect("it subscribes"),
        second.watch().await.expect("it subscribes"),
    ];

    sysfs.plug_mcp2221("1-2", Some("0001"), 8);
    notify.send(()).await.expect("the service runs");
    let changes = [next(&mut watches[0]).await, next(&mut watches[1]).await];
    assert_eq!(changes[0], changes[1]);
    assert_eq!(changes[0].kind, ChangeKind::Connected);
    assert_eq!(changes[0].bridge.id, "mcp2221-0001");
    assert_eq!(changes[0].bridge.buses.len(), 4);
}

#[tokio::test]
async fn overcurrent_is_announced_recorded_and_remembered() {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_mcp2221("1-2", Some("0001"), 8);
    sysfs.plug_cp2112("1-3", None, 9);
    sysfs.overcurrent("usb1", 2, 4);
    let notify = serve(&bus, &sysfs, "").await;
    let client = client(&bus).await;
    let mut watch = client.watch_power().await.expect("it subscribes");
    let id = client.open_session("Short").await.expect("it opens").id;

    sysfs.overcurrent("usb1", 2, 5);
    notify.send(()).await.expect("the service runs");
    let warning = timeout(Duration::from_secs(10), watch.next()).await;
    let warning = warning.expect("in time").expect("the daemon runs");
    assert_eq!(
        (&*warning.port, warning.events, warning.number),
        ("1-2", 1, 1)
    );
    assert_eq!(warning.bridges, ["cp2112-usb1-3", "mcp2221-0001"]);
    // Whoever connects later also knows.
    let capabilities = client.capabilities().await.expect("it answers");
    assert_eq!(capabilities.power_warnings, [warning]);
    let records = client
        .session_records::<Line>(&id, 0, 10, RecordFilter::Problems)
        .await
        .expect("it is readable");
    assert!(matches!(
        &records[0].record,
        Record::Overcurrent { port, events: 1, bridges } if port == "1-2" && bridges.len() == 2
    ));
    // The bridges were not touched.
    assert_eq!(capabilities.bridges.len(), 2);

    // A short circuit usually disconnects the bridge at the same time.
    sysfs.overcurrent("usb1", 2, 6);
    sysfs.unplug("1-2");
    notify.send(()).await.expect("the service runs");
    let warning = timeout(Duration::from_secs(10), watch.next()).await;
    let warning = warning.expect("in time").expect("the daemon runs");
    assert_eq!(warning.number, 2);
    assert_eq!(warning.bridges, ["cp2112-usb1-3", "mcp2221-0001"]);
}

#[tokio::test]
async fn twenty_reconnections_do_not_affect_other_bridges() {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_cp2112("1-3", None, 7);
    let notify = serve(&bus, &sysfs, "").await;
    let client = client(&bus).await;
    let mut watch = client.watch().await.expect("it subscribes");

    for number in 0..20 {
        // The kernel gives another name to the nodes every time.
        sysfs.plug_mcp2221("1-2", None, 8 + number);
        notify.send(()).await.expect("the service runs");
        let change = next(&mut watch).await;
        assert_eq!(change.kind, ChangeKind::Connected);
        assert_eq!(change.bridge.id, "mcp2221-usb1-2");

        sysfs.unplug("1-2");
        notify.send(()).await.expect("the service runs");
        let change = next(&mut watch).await;
        assert_eq!(change.kind, ChangeKind::Disconnected);
        assert_eq!(change.bridge.id, "mcp2221-usb1-2");
    }
    let bridges = client.bridges().await.expect("the daemon answers");
    assert_eq!(bridges.len(), 1);
    assert_eq!(bridges[0].id, "cp2112-usb1-3");
}

#[tokio::test]
async fn disabling_the_flag_hides_every_bridge() {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_mcp2221("1-2", None, 8);
    let _notify = serve(&bus, &sysfs, "usb_bridges = false").await;
    let bridges = client(&bus).await.bridges().await.expect("it answers");
    assert_eq!(bridges, []);
}

#[tokio::test]
async fn a_client_knows_when_the_daemon_stops() {
    let bus = Bus::start_for_current_user();
    let notify = serve(&bus, &Sysfs::new(), "").await;
    let client = client(&bus).await;
    let mut watch = client.watch().await.expect("it subscribes");
    drop(notify);
    let result = timeout(Duration::from_secs(10), watch.next()).await;
    assert!(result.expect("it is noticed in time").is_err());
}

const BUS: &str = "cp2112-usb1-3/i2c";

async fn state(client: &Client) -> BusState {
    let status = client.bus_status().await.expect("the daemon answers");
    let status = status.into_iter().find(|status| status.bus == BUS);
    status.expect("the bus is connected").state
}

#[tokio::test]
async fn a_bus_is_exclusive_and_freed_when_its_client_dies() {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_cp2112("1-3", None, 9);
    let _notify = serve(&bus, &sysfs, "").await;
    let connection = bus.connect().await;
    let first = Client::with_connection(&connection)
        .await
        .expect("it answers");
    let second = client(&bus).await;

    first.acquire(BUS).await.expect("the bus is free");
    let error = second.acquire(BUS).await.expect_err("it is in use");
    assert_eq!(error.code, ErrorCode::Busy);
    assert_eq!(error.bus.as_deref(), Some(BUS));
    let pid = format!("(PID {})", std::process::id());
    assert!(error.message.contains(&pid), "{error}");

    // Closing the socket is what the kernel does when a process is killed.
    drop(first);
    connection.close().await.expect("it closes");
    timeout(Duration::from_secs(10), async {
        while state(&second).await != BusState::Free {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("the bus is freed in time");
    second.acquire(BUS).await.expect("the bus is free");
}

#[tokio::test]
async fn unplugging_a_bridge_takes_its_bus_from_the_client() {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_cp2112("1-3", None, 9);
    let notify = serve(&bus, &sysfs, "").await;
    let client = client(&bus).await;
    let mut watch = client.watch().await.expect("it subscribes");
    client.acquire(BUS).await.expect("the bus is free");

    sysfs.unplug("1-3");
    notify.send(()).await.expect("the service runs");
    assert_eq!(next(&mut watch).await.kind, ChangeKind::Disconnected);
    let error = client.release(BUS).await.expect_err("it is gone");
    assert_eq!(error.code, ErrorCode::UnknownBus);
    assert_eq!(error.bus.as_deref(), Some(BUS));
    assert!(error.action.contains("Check the connection"), "{error}");
    let error = client.acquire(BUS).await.expect_err("it is gone");
    assert_eq!(error.code, ErrorCode::UnknownBus);
}

#[tokio::test]
async fn sessions_are_controlled_by_any_client_and_note_disconnections() {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_cp2112("1-3", None, 9);
    let notify = serve(&bus, &sysfs, "").await;
    let client = client(&bus).await;
    let mut watch = client.watch().await.expect("it subscribes");

    assert_eq!(client.close_session().await.expect("it answers"), None);
    let session = client.open_session("Client A").await.expect("it opens");
    assert_eq!(session.state, SessionState::Open);
    let error = client
        .open_session("Client B")
        .await
        .expect_err("one is open");
    assert_eq!(error.code, ErrorCode::SessionOpen);
    assert!(error.message.contains(&session.id));

    sysfs.unplug("1-3");
    notify.send(()).await.expect("the service runs");
    assert_eq!(next(&mut watch).await.kind, ChangeKind::Disconnected);
    let closed = client.close_session().await.expect("it closes");
    let closed = closed.expect("it was open");
    assert_eq!((closed.state, closed.losses), (SessionState::Closed, 1));
    assert_eq!(client.sessions().await.expect("it lists"), [closed]);
}
