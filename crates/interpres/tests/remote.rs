// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Remote access: PRU-24 and the network part of PRU-21, only inside this computer.

mod common;

use std::{collections::BTreeSet, io::Write as _, net::UdpSocket, sync::Arc, time::Duration};

use common::{client, serve_with_polkit};
use futures_util::{SinkExt, StreamExt};
use interpres::{remote::METHODS, sim::I2cBus};
use interpres_client::{
    Client, ErrorCode, Invitation, LiveStream, RecordFilter, Remote, RemoteLink, StreamRecord,
    decode_packet,
};
use interpres_testing::{Bus, Polkit, Sysfs};
use serde_json::{Value, json};
use tokio::{net::TcpStream, sync::mpsc::Sender, time::timeout};
use tokio_rustls::{
    TlsConnector,
    client::TlsStream,
    rustls::{
        self, ClientConfig, DigitallySignedStruct, SignatureScheme,
        client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
        pki_types::{CertificateDer, ServerName, UnixTime},
    },
};
use tokio_tungstenite::{
    WebSocketStream, client_async,
    tungstenite::{self, Message, client::IntoClientRequest},
};

const SOON: Duration = Duration::from_secs(10);
const HOME: &str = "127.0.0.1";

async fn setup(flags: &str) -> (Bus, Sender<()>, Polkit, I2cBus, Sysfs) {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_mcp2221("1-2", None, 8);
    let i2c = I2cBus::new();
    i2c.add(0x50, &[(0, &[7; 16])]);
    let (service, polkit) = serve_with_polkit(&bus, &sysfs, flags, i2c.adapters()).await;
    (bus, service, polkit, i2c, sysfs)
}

async fn share(client: &Client) -> Invitation {
    let shared = client.sharing_start("lo", 0, 5, "").await;
    let (state, code) = shared.expect("it shares");
    assert!(state.active && !code.is_empty());
    code.parse().expect("the code is valid")
}

/// Believes any computer, to see what is said to someone without the code.
#[derive(Debug)]
struct Gullible;

impl ServerCertVerifier for Gullible {
    fn verify_server_cert(
        &self,
        _: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn verify_tls13_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        provider()
            .signature_verification_algorithms
            .supported_schemes()
    }
}

#[expect(deprecated, reason = "it is the one that the daemon uses")]
fn provider() -> rustls::crypto::CryptoProvider {
    rustls::crypto::ring::default_provider()
}

type Raw = WebSocketStream<TlsStream<TcpStream>>;

/// Connects as any program could, with or without a token.
async fn raw(code: &Invitation, token: Option<&str>) -> Result<Raw, tungstenite::Error> {
    let config = ClientConfig::builder_with_provider(Arc::new(provider()))
        .with_protocol_versions(&[&rustls::version::TLS13])
        .expect("it is valid")
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(Gullible))
        .with_no_client_auth();
    let stream = tokio::net::TcpSocket::new_v4()?;
    // So that a program that does not read is noticed soon.
    stream.set_recv_buffer_size(16 * 1024)?;
    let stream = stream.connect(code.address).await?;
    let name = ServerName::IpAddress(code.address.ip().into());
    let connector = TlsConnector::from(Arc::new(config));
    let stream = connector.connect(name, stream).await?;
    let mut request = format!("wss://{}/", code.address).into_client_request()?;
    if let Some(token) = token {
        let token = format!("Bearer {token}").parse().expect("it is valid");
        request.headers_mut().insert("authorization", token);
    }
    client_async(request, stream)
        .await
        .map(|(socket, _)| socket)
}

fn token(code: &Invitation) -> String {
    code.token
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

async fn ask(socket: &mut Raw, method: &str, params: Value) -> Value {
    let request = json!({ "jsonrpc": "2.0", "id": method, "method": method, "params": params });
    let request = Message::text(request.to_string());
    socket.send(request).await.expect("it is sent");
    loop {
        let message = timeout(SOON, socket.next()).await.expect("soon");
        if let Message::Text(text) = message.expect("open").expect("valid") {
            let answer: Value = serde_json::from_str(&text).expect("it is JSON");
            if answer["id"] == method {
                return answer;
            }
        }
    }
}

async fn ended(remote: &mut Remote) -> interpres_client::ApiError {
    let wait = async {
        loop {
            if let RemoteLink::Ended(error) = remote.status().link {
                return error;
            }
            remote.changed().await;
        }
    };
    timeout(SOON, wait).await.expect("it ends soon")
}

#[tokio::test]
async fn a_busy_port_has_the_error_of_the_kernel() {
    let (bus, _service, _polkit, _, _) = setup("net_api = true").await;
    let client = client(&bus).await;
    let taken = std::net::TcpListener::bind("127.0.0.1:0").expect("it opens");
    let port = taken.local_addr().expect("it has one").port();
    let error = client.sharing_start("lo", port, 5, "").await;
    let error = error.expect_err("somebody has it");
    assert_eq!(error.errno, Some(98), "{error}");
}

#[tokio::test]
async fn nothing_listens_until_the_user_shares() {
    let (bus, _service, _polkit, _, _) = setup("").await;
    let client = client(&bus).await;
    let error = client.sharing_start("lo", 0, 5, "").await.expect_err("off");
    assert_eq!(error.code, ErrorCode::Unsupported);
    assert!(error.action.contains("net_api = true"), "{error}");
    assert!(!client.sharing_state().await.expect("it answers").active);

    let (bus, _service, _polkit, _, _) = setup("net_api = true").await;
    let client = common::client(&bus).await;
    assert!(!client.sharing_state().await.expect("it answers").active);
    for (interface, minutes, wrong) in [
        ("", 5, "not chosen"),
        ("nothing0", 5, "not a connected interface"),
        ("lo", 0, "from 1 to"),
        ("lo", 100_000, "from 1 to"),
    ] {
        let error = client.sharing_start(interface, 0, minutes, "").await;
        let error = error.expect_err("it is not valid").to_string();
        assert!(error.contains(wrong), "{error}");
        assert!(!client.sharing_state().await.expect("it answers").active);
    }
}

#[tokio::test]
async fn without_a_valid_token_nothing_is_said() {
    let (bus, _service, _polkit, _, _) = setup("net_api = true").await;
    let client = client(&bus).await;
    let code = share(&client).await;
    for token in [None, Some(""), Some("00"), Some(&*"0".repeat(64))] {
        let Err(tungstenite::Error::Http(answer)) = raw(&code, token).await else {
            panic!("it was not refused");
        };
        assert_eq!(answer.status(), 401);
        assert!(answer.body().as_ref().is_none_or(Vec::is_empty));
        // Neither its name nor its version.
        assert!(answer.headers().is_empty(), "{:?}", answer.headers());
    }
    let wrong = Invitation {
        fingerprint: [0; 32],
        ..code
    };
    let error = Remote::connect(&wrong).await.err().expect("another one");
    assert_eq!(error.code, ErrorCode::PermissionDenied);
    assert!(error.message.contains("certificate"), "{error}");
    let state = client.sharing_state().await.expect("it answers");
    assert_eq!(state.refused, 4);
}

#[tokio::test]
async fn another_computer_sees_the_same() {
    let (bus, _service, _polkit, _, _) = setup("net_api = true").await;
    let client = client(&bus).await;
    let mut watch = client.watch_sharing().await.expect("it works");
    let code = share(&client).await;
    let mut remote = Remote::connect(&code).await.expect("it connects");
    // The user sees who looks.
    let seen = async {
        loop {
            let state = watch.next().await.expect("it works");
            if let Some(guest) = state.guests.first()
                && !guest.address.is_empty()
            {
                return guest.clone();
            }
        }
    };
    let guest = timeout(SOON, seen).await.expect("soon");
    assert!(guest.address.starts_with(HOME));

    let state = remote.status().state;
    let capabilities = client.capabilities().await.expect("it answers");
    assert_eq!(state.bridges, capabilities.bridges);
    assert_eq!(state.status, capabilities.status);
    assert!(!state.computer.is_empty());

    let nobody = remote.subscribe("network/udp/1").await.expect_err("nobody");
    assert!(nobody.message.contains("Nobody"), "{nobody}");
    let (port, mut local) = client.udp_listen(HOME, 0).await.expect("it opens");
    let told = async {
        loop {
            let captures = remote.status().state.captures;
            if let [capture] = &captures[..] {
                return capture.clone();
            }
            remote.changed().await;
        }
    };
    let capture = timeout(SOON, told).await.expect("it is announced");
    assert_eq!((&capture.bus, capture.kind), (&port.bus, local.kind()));
    let mut far = remote.subscribe(&port.bus).await.expect("it follows");
    assert_eq!((far.bus(), far.kind()), (local.bus(), local.kind()));
    let board = UdpSocket::bind((HOME, 0)).expect("a socket");
    for number in 0..200_u8 {
        board.send_to(&[number; 300], &port.local).expect("sent");
        let next = async |stream: &mut LiveStream| {
            timeout(SOON, stream.next())
                .await
                .expect("soon")
                .expect("valid")
        };
        assert_eq!(next(&mut far).await, next(&mut local).await);
    }

    // The session is the active one, and no other.
    let id = remote.status().state.session.expect("there is one").id;
    // Live data does not wait for the disk, so the last ones can be written later.
    let written = async {
        loop {
            let all = remote.session_records::<Value>(&id, 0, 500, RecordFilter::All);
            let records = all.await.expect("it is shown");
            if records.len() >= 200 {
                return records;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    let records = timeout(SOON, written).await.expect("all are written");
    let own = client.session_records::<Value>(&id, 0, 500, RecordFilter::All);
    let own = own.await.expect("they are read");
    assert!(own.starts_with(&records));
    let other = remote.session_records::<Value>("../x", 0, 1, RecordFilter::All);
    let error = other.await.expect_err("it is not shown");
    assert_eq!(error.code, ErrorCode::PermissionDenied);

    client.net_close(&port.bus).await.expect("it closes");
    let end = timeout(SOON, far.next())
        .await
        .expect("soon")
        .expect("valid");
    assert!(matches!(end, Some(StreamRecord::End { .. })), "{end:?}");
}

#[tokio::test]
async fn access_ends_at_once_when_the_user_says() {
    let (bus, _service, _polkit, _, _) = setup("net_api = true").await;
    let client = client(&bus).await;
    let code = share(&client).await;
    let mut socket = raw(&code, Some(&token(&code))).await.expect("it is valid");
    ask(&mut socket, "get_state", Value::Null).await;
    let guest = client.sharing_state().await.expect("it answers").guests[0].number;
    client.sharing_revoke(guest).await.expect("it is revoked");
    let closed = async { while let Some(Ok(_)) = socket.next().await {} };
    timeout(Duration::from_secs(1), closed)
        .await
        .expect("at once");
    let error = Remote::connect(&code).await.err().expect("it is useless");
    assert_eq!(error.code, ErrorCode::PermissionDenied);

    // Another code of the same port, until the program that shares leaves.
    let another = client.sharing_invite(5).await.expect("another code");
    let another: Invitation = another.parse().expect("valid");
    let mut remote = Remote::connect(&another).await.expect("it connects");
    let second = common::client(&bus).await;
    assert!(second.sharing_start("lo", 0, 5, "").await.is_err());
    drop(client);
    let left = async {
        while second.sharing_state().await.expect("it answers").active {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    timeout(SOON, left).await.expect("it is not shared");
    assert!(TcpStream::connect(another.address).await.is_err());
    // It was on purpose, so it is not tried again.
    assert_eq!(ended(&mut remote).await.code, ErrorCode::PermissionDenied);

    // Any program of the user can stop it.
    let code = share(&second).await;
    let mut remote = Remote::connect(&code).await.expect("it connects");
    let third = common::client(&bus).await;
    let guest = third.sharing_state().await.expect("it answers").guests[0].number;
    third.sharing_revoke(guest).await.expect("it is revoked");
    assert_eq!(ended(&mut remote).await.code, ErrorCode::PermissionDenied);
    third.sharing_stop().await.expect("it stops");
    assert!(!second.sharing_state().await.expect("it answers").active);
    assert!(TcpStream::connect(code.address).await.is_err());
}

/// Every method that the daemon has on D-Bus, whatever is added later.
async fn local_methods(bus: &Bus) -> BTreeSet<String> {
    let connection = bus.connect().await;
    let mut paths = vec!["/eco/interpres".to_owned()];
    let mut methods = BTreeSet::new();
    while let Some(path) = paths.pop() {
        let introspectable = Some("org.freedesktop.DBus.Introspectable");
        let service = Some("eco.interpres");
        let reply = connection
            .call_method(service, &*path, introspectable, "Introspect", &())
            .await
            .expect("it answers");
        let xml: String = reply.body().deserialize().expect("it is text");
        // Children have children, which are asked when their turn comes.
        let mut depth = 0;
        for part in xml.split('<') {
            let name = part
                .split("name=\"")
                .nth(1)
                .and_then(|n| n.split('"').next());
            match (part.split([' ', '>', '\n']).next(), name) {
                (Some("node"), name) => {
                    if let (1, Some(child)) = (depth, name) {
                        paths.push(format!("{path}/{child}"));
                    }
                    depth += usize::from(!part.trim_end().ends_with("/>"));
                }
                (Some("/node"), _) => depth -= 1,
                (Some("method"), Some(name)) => drop(methods.insert(name.to_owned())),
                _ => {}
            }
        }
    }
    methods
}

fn snake(name: &str) -> String {
    name.chars().fold(String::new(), |mut text, letter| {
        if letter.is_uppercase() && !text.is_empty() {
            text.push('_');
        }
        text.extend(letter.to_lowercase());
        text
    })
}

/// PRU-21 and PRU-24: there is nothing to operate the equipment with.
#[tokio::test]
async fn pru_21_and_24_the_network_has_no_way_to_operate_anything() {
    assert_eq!(
        METHODS,
        ["get_state", "get_records", "subscribe", "unsubscribe"]
    );
    let (bus, _service, polkit, i2c, _sysfs) =
        setup("net_api = true\nmodbus_read = true\ncan_listen = true").await;
    let client = client(&bus).await;
    let code = share(&client).await;
    let mut socket = raw(&code, Some(&token(&code))).await.expect("it is valid");
    let methods = local_methods(&bus).await;
    for known in ["Transfer", "Acquire", "ExportSession", "Send", "Invite"] {
        assert!(methods.contains(known), "{known} is not in {methods:?}");
    }
    let before = i2c.log();
    let asked = polkit.confirmations().len();
    let mut tried = 0;
    for method in &methods {
        for name in [
            method.clone(),
            snake(method),
            format!("eco.interpres.Bus.{method}"),
        ] {
            if METHODS.contains(&&*name) {
                continue;
            }
            let answer = ask(&mut socket, &name, json!(["mcp2221-1-2/i2c", 0x50, [0]])).await;
            assert_eq!(answer["error"]["code"], -32_601, "{name}: {answer}");
            tried += 1;
        }
    }
    assert!(tried > 100, "only {tried}");
    assert_eq!(i2c.log(), before);
    assert_eq!(polkit.confirmations().len(), asked);
    for (text, expected) in [
        ("{", -32_700),
        ("[]", -32_600),
        (r#"{"id":1,"method":"get_state"}"#, -32_600),
        (r#"{"jsonrpc":"2.0","id":1,"method":"subscribe"}"#, -32_602),
    ] {
        socket.send(Message::text(text)).await.expect("it is sent");
        let answer = loop {
            let message = timeout(SOON, socket.next()).await.expect("soon");
            let message = message.expect("open").expect("valid").into_text();
            let message = message.expect("it is text");
            let answer: Value = serde_json::from_str(&message).expect("it is JSON");
            if answer["method"].is_null() {
                break answer;
            }
        };
        assert_eq!(answer["error"]["code"], expected, "{text}");
    }
}

/// The remote one loses records and knows how many. The rest loses nothing.
#[tokio::test]
async fn a_slow_network_does_not_delay_the_capture() {
    const TOTAL: usize = 12 * 1024 * 1024;
    // Everything is on the disk before a capture ends, and tests are not optimized.
    const LATER: Duration = Duration::from_secs(60);
    let (bus, _service, _polkit, _, _) = setup("net_api = true").await;
    let client = client(&bus).await;
    let code = share(&client).await;
    let mut socket = raw(&code, Some(&token(&code))).await.expect("it is valid");
    let device = std::net::TcpListener::bind((HOME, 0)).expect("a port");
    let address = device.local_addr().expect("it has one").to_string();
    let (start, wait) = std::sync::mpsc::channel::<()>();
    let sender = std::thread::spawn(move || {
        let (mut stream, _) = device.accept().expect("it connects");
        wait.recv().expect("it starts");
        for _ in 0..TOTAL / 4096 {
            stream.write_all(&[0x55; 4096]).expect("it is sent");
        }
    });
    let (port, mut local) = client.tcp_connect(&address).await.expect("it connects");
    let followed = ask(&mut socket, "subscribe", json!({ "bus": port.bus })).await;
    let first = followed["result"]["sequence"].as_u64().expect("a number");
    start.send(()).expect("it waits");

    let (mut bytes, mut last) = (0, 0);
    while let Some(record) = timeout(LATER, local.next())
        .await
        .expect("in time")
        .expect("valid")
    {
        match record {
            StreamRecord::Data { sequence, data, .. } => {
                let data = interpres_client::NetworkRecord::decode(&data).expect("valid");
                bytes += data.data.len();
                last = sequence;
            }
            StreamRecord::Loss(losses) => panic!("the local program lost {losses:?}"),
            _ => {}
        }
    }
    sender.join().expect("it ends");
    assert_eq!(bytes, TOTAL);

    // Only now does the other computer read.
    let (mut received, mut lost) = (0, 0);
    'all: loop {
        let message = timeout(SOON, socket.next()).await.expect("soon");
        let Message::Binary(packet) = message.expect("open").expect("valid") else {
            continue;
        };
        for record in decode_packet(&packet[4..]).expect("it is valid") {
            match record {
                StreamRecord::Data { .. } => received += 1,
                StreamRecord::Loss(losses) => lost = losses.client,
                StreamRecord::End { .. } => break 'all,
                _ => {}
            }
        }
    }
    assert!(lost > 0, "it was not slow enough to test anything");
    assert_eq!(received + lost, last + 1 - first);
}

/// A cable between two computers, which can be cut.
struct Cable {
    address: std::net::SocketAddr,
    connected: tokio::sync::watch::Sender<bool>,
}

impl Cable {
    async fn to(target: std::net::SocketAddr) -> Self {
        let listener = tokio::net::TcpListener::bind((HOME, 0))
            .await
            .expect("a port");
        let address = listener.local_addr().expect("it has one");
        let (connected, state) = tokio::sync::watch::channel(true);
        tokio::spawn(async move {
            while let Ok((mut near, _)) = listener.accept().await {
                let mut state = state.clone();
                if !*state.borrow_and_update() {
                    continue;
                }
                tokio::spawn(async move {
                    let mut far = TcpStream::connect(target).await.expect("it connects");
                    tokio::select! {
                        _ = tokio::io::copy_bidirectional(&mut near, &mut far) => {}
                        _ = state.changed() => {}
                    }
                });
            }
        });
        Self { address, connected }
    }
}

#[tokio::test]
async fn an_interruption_is_counted_and_the_view_continues() {
    let (bus, _service, _polkit, _, _) = setup("net_api = true").await;
    let client = client(&bus).await;
    let code = share(&client).await;
    let cable = Cable::to(code.address).await;
    let through = Invitation {
        address: cable.address,
        ..code
    };
    let mut remote = Remote::connect(&through).await.expect("it connects");
    let (port, mut local) = client.udp_listen(HOME, 0).await.expect("it opens");
    let mut far = remote.subscribe(&port.bus).await.expect("it follows");
    let board = UdpSocket::bind((HOME, 0)).expect("a socket");
    let mut send = async |count: u32| {
        for number in 0..count {
            board
                .send_to(&number.to_le_bytes(), &port.local)
                .expect("sent");
            local.next().await.expect("it arrives");
        }
    };
    let until = async |remote: &mut Remote, wanted: fn(&RemoteLink) -> bool| {
        let wait = async {
            while !wanted(&remote.status().link) {
                remote.changed().await;
            }
        };
        timeout(SOON, wait).await.expect("soon");
    };
    send(5).await;
    for _ in 0..5 {
        let next = timeout(SOON, far.next())
            .await
            .expect("soon")
            .expect("valid");
        assert!(matches!(next, Some(StreamRecord::Data { .. })), "{next:?}");
    }
    cable.connected.send(false).expect("it works");
    until(&mut remote, |link| {
        matches!(link, RemoteLink::Interrupted { .. })
    })
    .await;
    let error = remote
        .subscribe(&port.bus)
        .await
        .expect_err("there is no connection");
    assert_eq!(error.code, ErrorCode::Disconnected);
    send(7).await;
    cable.connected.send(true).expect("it works");
    until(&mut remote, |link| *link == RemoteLink::Connected).await;
    assert_eq!(remote.status().gaps.len(), 1);
    let told = timeout(SOON, far.next())
        .await
        .expect("soon")
        .expect("valid");
    let Some(StreamRecord::Loss(losses)) = told else {
        panic!("{told:?}");
    };
    assert_eq!((losses.client, losses.source), (7, 0));
    send(1).await;
    let next = timeout(SOON, far.next())
        .await
        .expect("soon")
        .expect("valid");
    assert!(
        matches!(next, Some(StreamRecord::Data { sequence, .. }) if sequence == 12),
        "{next:?}"
    );
}
