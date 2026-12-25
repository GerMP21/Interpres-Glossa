// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Listening to CAN through the daemon.

mod common;

use std::{fs, path::PathBuf, time::Duration};

use interpres::sim::CanBus;
use interpres_client::{Client, ErrorCode, LiveStream, StreamRecord, TimeSource, bus_path};
use interpres_decoders::can::{Frame, parse_candump};
use interpres_testing::{Bus, Sysfs};
use tokio::sync::mpsc::Sender;

const CAN: &str = "candlelight-0001/can0";
const ON: &str = "can_listen = true";

struct Setup {
    bus: Bus,
    can: CanBus,
    _sysfs: Sysfs,
    _service: Sender<()>,
}

async fn setup(flags: &str) -> Setup {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_can("1-3", Some("0001"), 0);
    let can = CanBus::new();
    let service = common::serve(&bus, &sysfs, flags, can.adapters()).await;
    Setup {
        bus,
        can,
        _sysfs: sysfs,
        _service: service,
    }
}

impl Setup {
    async fn owner(&self) -> Client {
        let client = common::client(&self.bus).await;
        client.acquire(CAN).await.expect("it is free");
        client
    }

    /// Directories of the sessions, from the oldest.
    fn sessions(&self) -> Vec<PathBuf> {
        let list = fs::read_dir(self.bus.directory().join("sessions")).expect("it exists");
        let mut list: Vec<_> = list.map(|entry| entry.expect("valid").path()).collect();
        list.sort();
        list
    }
}

/// The text of the next `count` frames.
async fn frames(stream: &mut LiveStream, count: usize) -> Vec<String> {
    let mut found = Vec::new();
    while found.len() < count {
        let next = tokio::time::timeout(Duration::from_secs(10), stream.next());
        match next.await.expect("in time").expect("it works") {
            Some(StreamRecord::Data { data, .. }) => {
                found.push(Frame::decode(&data).expect("it is a frame").text());
            }
            Some(_) => {}
            None => panic!("it ended"),
        }
    }
    found
}

#[tokio::test]
async fn listening_is_off_by_default() {
    let setup = setup("").await;
    let client = setup.owner().await;
    let error = client
        .can_monitor(CAN, 250_000)
        .await
        .expect_err("it is off");
    assert_eq!(error.code, ErrorCode::Unsupported);
    assert!(error.action.contains("can_listen"), "{error:?}");
    assert!(setup.can.log().is_empty());
}

#[tokio::test]
async fn an_adapter_without_the_mode_is_not_opened() {
    let setup = setup(ON).await;
    setup.can.announce(None);
    let client = setup.owner().await;
    let error = client.can_monitor(CAN, 250_000).await.expect_err("refused");
    assert_eq!(error.code, ErrorCode::Unsupported);
    assert!(error.message.contains("listen-only"), "{error:?}");
    assert_eq!(setup.can.log(), ["state"]);
}

#[tokio::test]
async fn traffic_is_shown_recorded_and_summarized() {
    let setup = setup(ON).await;
    let client = setup.owner().await;
    let (port, mut stream) = client.can_monitor(CAN, 250_000).await.expect("it opens");
    assert_eq!((port.interface.as_str(), port.bitrate), ("can0", 250_000));
    assert_eq!(port.time_source, TimeSource::System);
    assert!(port.reminder.contains("isolation"));

    let sent = ["123#0102", "18FEF100#FF", "123#0304", "00000123#", "123#R2"];
    for frame in sent {
        setup.can.send(frame);
    }
    setup.can.lose(12);
    assert_eq!(frames(&mut stream, sent.len()).await, sent);
    let loss = stream.next();
    let loss = tokio::time::timeout(Duration::from_secs(5), loss).await;
    // It can also come before the frames.
    if let Ok(record) = loss {
        assert!(matches!(record, Ok(Some(StreamRecord::Loss(l))) if l.source == 12));
    }

    let summary = client.can_statistics(CAN).await.expect("it answers");
    assert_eq!(
        (summary.frames, summary.lost, summary.ids.len()),
        (5, 12, 3)
    );
    assert_eq!((summary.ids[0].id, summary.ids[0].count), (0x123, 3));
    assert!(summary.ids[0].remote && !summary.ids[0].extended);

    client.release(CAN).await.expect("it is released");
    assert!(!setup.can.is_up());
    let session = &setup.sessions()[0];
    let log = fs::read_to_string(session.join("can0.log")).expect("it exists");
    let lines: Vec<_> = log
        .lines()
        .map(|line| parse_candump(line).expect("it is valid"))
        .collect();
    let recorded: Vec<_> = lines.iter().map(|(_, _, frame)| frame.text()).collect();
    assert_eq!(recorded, sent);
    assert!(lines.iter().all(|(_, interface, _)| *interface == "can0"));
    let records = fs::read_to_string(session.join("transacciones.jsonl")).expect("it exists");
    for expected in [
        r#""operation":"can.monitor""#,
        r#""time_source":"system""#,
        r#""file":"can0.log""#,
        r#""reason":"overrun","amount":12"#,
        r#""operation":"can.stop""#,
    ] {
        assert!(records.contains(expected), "{expected} is not in {records}");
    }
}

#[tokio::test]
async fn a_new_session_gets_its_own_file_and_reminder() {
    let setup = setup(ON).await;
    let client = setup.owner().await;
    client.open_session("first").await.expect("it opens");
    let (_, mut stream) = client.can_monitor(CAN, 250_000).await.expect("it opens");
    setup.can.send("001#");
    frames(&mut stream, 1).await;
    client.release(CAN).await.expect("it is released");
    client.acquire(CAN).await.expect("it is free");
    let (port, mut stream) = client.can_monitor(CAN, 250_000).await.expect("it opens");
    assert_eq!(port.reminder, "", "once in each session is enough");
    client.close_session().await.expect("it closes");
    setup.can.send("002#");
    frames(&mut stream, 1).await;
    client.release(CAN).await.expect("it is released");

    let sessions = setup.sessions();
    assert_eq!(sessions.len(), 2);
    for (session, frame) in sessions.iter().zip(["001#", "002#"]) {
        let log = fs::read_to_string(session.join("can0.log")).expect("it exists");
        assert!(log.lines().count() == 1 && log.contains(frame), "{log}");
        let records = fs::read_to_string(session.join("transacciones.jsonl")).expect("exists");
        assert!(records.contains(r#""operation":"can.monitor""#));
    }
    client.acquire(CAN).await.expect("it is free");
    let (port, _) = client.can_monitor(CAN, 250_000).await.expect("it opens");
    assert_ne!(port.reminder, "");
}

#[tokio::test]
async fn an_external_change_ends_the_capture() {
    let setup = setup(ON).await;
    let client = setup.owner().await;
    let (_, mut stream) = client.can_monitor(CAN, 250_000).await.expect("it opens");
    setup.can.leave_up_in_normal_mode();
    let reason = loop {
        let next = tokio::time::timeout(Duration::from_secs(10), stream.next());
        match next.await.expect("in time").expect("it works") {
            Some(StreamRecord::End { reason }) => break reason,
            Some(_) => {}
            None => panic!("without a reason"),
        }
    };
    assert!(reason.contains("listen-only"), "{reason}");
    assert!(!setup.can.is_up());
    let path = setup.sessions()[0].join("transacciones.jsonl");
    let records = fs::read_to_string(path).expect("it exists");
    assert!(
        records.contains("may no longer be in listen-only"),
        "{records}"
    );
}

/// PRU-21 for CAN: there is no way to ask for a transmission.
#[tokio::test]
async fn no_method_of_the_api_sends_frames() {
    let setup = setup(ON).await;
    let client = setup.owner().await;
    client.can_monitor(CAN, 250_000).await.expect("it opens");
    let connection = setup.bus.connect().await;
    let call = |interface: &'static str, method: &'static str| {
        let connection = connection.clone();
        async move {
            let to = Some("eco.interpres");
            let body = (0x123_u32, vec![1_u8]);
            let path = bus_path(CAN);
            let result = connection.call_method(to, path.as_str(), Some(interface), method, &body);
            result.await.expect_err("it does not exist").to_string()
        }
    };
    for method in ["Send", "Transmit", "Write", "SendFrame"] {
        let error = call("eco.interpres.Can", method).await;
        assert!(error.contains("UnknownMethod"), "{error}");
    }
    let to = Some("eco.interpres");
    let interface = Some("org.freedesktop.DBus.Introspectable");
    let description: String = connection
        .call_method(to, bus_path(CAN).as_str(), interface, "Introspect", &())
        .await
        .and_then(|reply| reply.body().deserialize())
        .expect("it answers");
    let can = description
        .split("<interface name=\"eco.interpres.Can\">")
        .nth(1)
        .and_then(|rest| rest.split("</interface>").next())
        .expect("the interface exists");
    let methods: Vec<_> = can
        .split("<method name=\"")
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
        .collect();
    assert_eq!(methods, ["Monitor", "GetStatistics"]);
    // Neither does the interface for serial ports accept a CAN bus.
    let error = client.uart_send(CAN, &[1]).await.expect_err("it is CAN");
    assert_eq!(error.code, ErrorCode::Unsupported);
}
