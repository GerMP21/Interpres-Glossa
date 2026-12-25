// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! UDP and TCP through the API, only inside this computer.

mod common;

use std::{
    io::{Read as _, Write as _},
    net::{SocketAddr, TcpListener, TcpStream, UdpSocket},
    time::Duration,
};

use common::{client, serve_with_polkit};
use interpres::sim::I2cBus;
use interpres_client::{
    ErrorCode, LiveStream, NetworkEvent, NetworkRecord, StreamKind, StreamRecord,
};
use interpres_testing::{Answer, Bus, Polkit, Sysfs};
use serde_json::Value;
use tokio::sync::mpsc::Sender;

const HOME: &str = "127.0.0.1";

async fn setup() -> (Bus, Sender<()>, Polkit) {
    let bus = Bus::start_for_current_user();
    let adapters = I2cBus::new().adapters();
    let (service, polkit) = serve_with_polkit(&bus, &Sysfs::new(), "", adapters).await;
    (bus, service, polkit)
}

async fn next(stream: &mut LiveStream) -> NetworkRecord {
    let record = tokio::time::timeout(Duration::from_secs(10), stream.next()).await;
    match record.expect("in time").expect("it works") {
        Some(StreamRecord::Data { data, .. }) => NetworkRecord::decode(&data).expect("valid"),
        other => panic!("{other:?}"),
    }
}

fn session(bus: &Bus, file: &str) -> String {
    let sessions = std::fs::read_dir(bus.directory().join("sessions")).expect("it exists");
    let read = |path: std::path::PathBuf| std::fs::read_to_string(path.join(file));
    sessions
        .map(|session| read(session.expect("one").path()).expect("it exists"))
        .collect()
}

fn records(bus: &Bus) -> Vec<Value> {
    let text = session(bus, "transacciones.jsonl");
    let lines = text.lines();
    lines
        .map(|line| serde_json::from_str(line).expect("it is JSON"))
        .collect()
}

#[tokio::test]
async fn datagrams_are_whole_in_order_and_with_their_source() {
    let (bus, _service, _polkit) = setup().await;
    let client = client(&bus).await;
    let (port, mut stream) = client.udp_listen(HOME, 0).await.expect("it opens");
    assert_eq!(stream.kind(), StreamKind::Network);
    assert_eq!(port.exposed, [HOME]);
    assert_eq!(port.bus, format!("network/udp/{}", port.local));

    let boards = [(); 2].map(|()| UdpSocket::bind((HOME, 0)).expect("a socket"));
    let largest = vec![0xa5; 65_507];
    for (board, data) in [(0, &b"one"[..]), (0, b"two"), (1, b""), (1, &largest)] {
        let sent = boards[board]
            .send_to(data, &port.local)
            .expect("it is sent");
        assert_eq!(sent, data.len());
        let record = next(&mut stream).await;
        let source = boards[board].local_addr().expect("it has one");
        assert_eq!(record.source, source.to_string());
        assert_eq!((record.event, &record.data[..]), (NetworkEvent::Data, data));
    }
    client.net_close(&port.bus).await.expect("it closes");
    UdpSocket::bind(&port.local).expect("the port is free");
    let records = records(&bus);
    let received: Vec<_> = records.iter().filter(|r| r["type"] == "data").collect();
    assert_eq!(received.len(), 4);
    assert_eq!(received[1]["read"], "74776f");
    assert_eq!(received[3]["read"].as_str().map(str::len), Some(131_014));
    let end = records.last().expect("some");
    assert_eq!(end["operation"], "net.close");
    assert_eq!(end["details"]["received_bytes"], 65_513);
}

/// What does not arrive must be counted.
#[tokio::test]
async fn a_burst_of_datagrams_arrives_or_is_counted() {
    const SENT: u64 = 20_000;
    let (bus, _service, _polkit) = setup().await;
    let client = client(&bus).await;
    let (port, mut stream) = client.udp_listen(HOME, 0).await.expect("it opens");
    let local = port.local.clone();
    let board = std::thread::spawn(move || {
        let board = UdpSocket::bind((HOME, 0)).expect("a socket");
        for number in 0..SENT {
            board.send_to(&number.to_le_bytes(), &local).expect("sent");
        }
        // The kernel says what it lost with the next datagram.
        std::thread::sleep(Duration::from_millis(500));
        board.send_to(&SENT.to_le_bytes(), &local).expect("sent");
    });
    let (mut shown, mut lost, mut last) = (0, 0, None);
    while last != Some(SENT) {
        let record = tokio::time::timeout(Duration::from_secs(20), stream.next()).await;
        match record.expect("in time").expect("it works").expect("open") {
            StreamRecord::Data { data, .. } => {
                let record = NetworkRecord::decode(&data).expect("valid");
                let number = u64::from_le_bytes(record.data.try_into().expect("8 bytes"));
                assert!(last.is_none_or(|last| number > last), "out of order");
                last = Some(number);
                shown += 1;
            }
            StreamRecord::Loss(losses) => lost = losses.source + losses.client,
            _ => {}
        }
    }
    board.join().expect("it ends");
    client.net_close(&port.bus).await.expect("it closes");
    assert_eq!(shown + lost, SENT + 1);
}

#[tokio::test]
async fn sending_needs_a_confirmation_and_goes_only_where_it_says() {
    let (bus, _service, polkit) = setup().await;
    let client = client(&bus).await;
    let board = UdpSocket::bind((HOME, 0)).expect("a socket");
    let limit = Some(Duration::from_millis(200));
    board.set_read_timeout(limit).expect("it is set");
    let to = board.local_addr().expect("it has one").to_string();
    let (port, mut stream) = client.udp_listen(HOME, 0).await.expect("it opens");
    let mut buffer = [0; 16];

    polkit.answer(Answer::Decline);
    let error = client.net_send(&port.bus, &to, b"on").await;
    assert_eq!(
        error.expect_err("declined").code,
        ErrorCode::PermissionDenied
    );
    assert!(board.recv(&mut buffer).is_err(), "nothing was sent");
    assert!(!session(&bus, "transacciones.jsonl").contains("net.send"));

    polkit.answer(Answer::Allow);
    for wrong in ["", "127.0.0.1", "0.0.0.0:80"] {
        let error = client.net_send(&port.bus, wrong, b"on").await;
        assert_eq!(error.expect_err("no address").code, ErrorCode::Unsupported);
    }
    let sent = client.net_send(&port.bus, &to, b"on").await.expect("sent");
    assert_eq!(sent, 2);
    let (length, from) = board.recv_from(&mut buffer).expect("it arrives");
    assert_eq!(&buffer[..length], b"on");
    assert_eq!(from.to_string(), port.local);
    board.send_to(b"ok", from).expect("it is sent");
    assert_eq!(next(&mut stream).await.data, b"ok");

    let records = records(&bus);
    let intent = records.iter().position(|r| r["type"] == "intent");
    let intent = &records[intent.expect("it is before")];
    assert_eq!(intent["written"], "6f6e");
    assert_eq!(intent["parameters"]["to"], to);
    assert!(intent.get("voltage_mv").is_none());
    let log = session(&bus, "escrituras.log");
    assert!(log.contains("net.send") && log.contains("6f6e"), "{log}");
}

#[tokio::test]
async fn a_connection_shows_when_it_opens_closes_and_fails() {
    let (bus, _service, _polkit) = setup().await;
    let client = client(&bus).await;
    let device = TcpListener::bind((HOME, 0)).expect("a port");
    let address = device.local_addr().expect("it has one").to_string();

    let (port, mut stream) = client.tcp_connect(&address).await.expect("it connects");
    let (mut peer, _) = device.accept().expect("it arrives");
    assert_eq!(next(&mut stream).await.event, NetworkEvent::Opened);
    // TCP can divide it anywhere, so only the bytes count.
    peer.write_all(b"hel").expect("sent");
    peer.write_all(b"lo").expect("sent");
    let mut arrived = Vec::new();
    while arrived.len() < 5 {
        arrived.extend(next(&mut stream).await.data);
    }
    assert_eq!(arrived, b"hello");
    let sent = client.net_send(&port.bus, "", b"bye").await.expect("sent");
    assert_eq!(sent, 3);
    let mut buffer = [0; 3];
    peer.read_exact(&mut buffer).expect("it arrives");
    assert_eq!(&buffer, b"bye");
    drop(peer);
    let closed = next(&mut stream).await;
    assert_eq!(
        (closed.event, closed.source),
        (NetworkEvent::Closed, address.clone())
    );
    let end = stream.next().await.expect("it works");
    let Some(StreamRecord::End { reason }) = end else {
        panic!("{end:?}");
    };
    assert!(reason.contains("the other end closed"), "{reason}");
    client.net_close(&port.bus).await.expect("it closes");

    // Closing with data that nobody read is an error for the other end.
    let (port, mut stream) = client.tcp_connect(&address).await.expect("it connects");
    let (peer, _) = device.accept().expect("it arrives");
    client
        .net_send(&port.bus, "", b"unread")
        .await
        .expect("sent");
    tokio::time::sleep(Duration::from_millis(100)).await;
    drop(peer);
    assert_eq!(next(&mut stream).await.event, NetworkEvent::Opened);
    let failed = next(&mut stream).await;
    assert_eq!(failed.event, NetworkEvent::Failed);
    assert!(String::from_utf8_lossy(&failed.data).contains("reset"));
    client.net_close(&port.bus).await.expect("it closes");

    drop(device);
    let error = client.tcp_connect(&address).await.expect_err("refused");
    assert_eq!(error.code, ErrorCode::BusFailure);
    assert!(error.message.contains("Connection refused"), "{error}");
    let records = records(&bus);
    let closures: Vec<_> = records
        .iter()
        .filter(|record| record["operation"] == "tcp.closed")
        .map(|record| record["result"].as_str())
        .collect();
    assert_eq!(closures, [Some("ok"), Some("error")]);
}

#[tokio::test]
async fn a_listener_receives_from_several_devices() {
    let (bus, _service, _polkit) = setup().await;
    let client = client(&bus).await;
    let (port, mut stream) = client.tcp_listen("lo", 0).await.expect("it opens");
    let mut boards = Vec::new();
    for text in [&b"a"[..], b"b"] {
        let mut board = TcpStream::connect(&port.local).expect("it connects");
        let source = board.local_addr().expect("it has one").to_string();
        let opened = next(&mut stream).await;
        assert_eq!(
            (opened.event, &opened.source),
            (NetworkEvent::Opened, &source)
        );
        board.write_all(text).expect("sent");
        let data = next(&mut stream).await;
        assert_eq!((&data.source, &data.data[..]), (&source, text));
        boards.push((board, source));
    }
    let error = client.net_send(&port.bus, "", b"x").await.expect_err("no");
    assert_eq!(error.code, ErrorCode::Unsupported);
    let (first, source) = boards.remove(0);
    drop(first);
    let closed = next(&mut stream).await;
    assert_eq!(
        (closed.event, closed.source),
        (NetworkEvent::Closed, source)
    );
    boards[0].0.write_all(b"c").expect("sent");
    assert_eq!(next(&mut stream).await.data, b"c");
    client.net_close(&port.bus).await.expect("it closes");
    assert_eq!(boards[0].0.read(&mut [0; 1]).expect("it ends"), 0);
}

#[tokio::test]
async fn nothing_stays_open_when_a_client_dies() {
    let (bus, _service, _polkit) = setup().await;
    let (first, second) = (client(&bus).await, client(&bus).await);
    let (port, stream) = first.tcp_listen(HOME, 0).await.expect("it opens");
    let error = second.net_close(&port.bus).await.expect_err("not its own");
    assert_eq!(error.code, ErrorCode::NotAcquired);
    let number = port.local.parse::<SocketAddr>().expect("valid").port();
    let error = second.tcp_listen(HOME, number).await.expect_err("in use");
    assert_eq!(error.code, ErrorCode::Busy);
    drop((first, stream));
    for _ in 0..500 {
        if let Ok((port, _)) = second.tcp_listen(HOME, number).await {
            second.net_close(&port.bus).await.expect("it closes");
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the port stayed open");
}

#[tokio::test]
async fn a_port_with_privileges_is_refused_by_the_system() {
    let first = std::fs::read_to_string("/proc/sys/net/ipv4/ip_unprivileged_port_start");
    let first: u16 = first.expect("Linux says it").trim().parse().expect("valid");
    if first <= 502 {
        eprintln!("this system permits every port, as containers do");
        return;
    }
    let (bus, _service, _polkit) = setup().await;
    let client = client(&bus).await;
    let error = client.tcp_listen(HOME, 502).await.expect_err("refused");
    assert_eq!(error.errno, Some(13));
    assert!(error.action.contains("5020"), "{error}");
    let everywhere = client.udp_listen("", 0).await.expect("it opens").0;
    assert!(everywhere.exposed.contains(&"127.0.0.1 (lo)".into()));
    let error = client.udp_listen("203.0.113.9", 0).await.expect_err("no");
    assert_eq!(error.code, ErrorCode::Unsupported);
}
