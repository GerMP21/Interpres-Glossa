// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Following another computer. If the connection drops it is tried again, and what
//! was missed meanwhile is counted.

use std::{
    collections::HashMap,
    io,
    os::{fd::OwnedFd, unix::net::UnixDatagram as StdDatagram},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, SystemTime},
};

use futures_util::{SinkExt, StreamExt};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::{
    net::{TcpStream, UnixDatagram},
    sync::{mpsc, oneshot, watch},
    time::{Instant, interval, sleep, timeout},
};
use tokio_rustls::{
    TlsConnector,
    client::TlsStream,
    rustls::{
        self, ClientConfig, DigitallySignedStruct, SignatureScheme,
        client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
        crypto::{CryptoProvider, ring, verify_tls13_signature},
        pki_types::{CertificateDer, ServerName, UnixTime},
        version::TLS13,
    },
};
use tokio_tungstenite::{
    WebSocketStream, client_async_with_config,
    tungstenite::{
        self, Bytes, Message,
        client::IntoClientRequest,
        http::{HeaderValue, StatusCode, header::AUTHORIZATION},
        protocol::WebSocketConfig,
    },
};

use crate::{
    ApiError, ErrorCode, Invitation, LiveStream, Losses, MAX_PACKET, REMOTE_ENDED, REMOTE_VERSION,
    RecordFilter, RecordsRequest, RemoteState, StreamRecord, Subscribed, decode_packet, rpc,
};

type Socket = WebSocketStream<TlsStream<TcpStream>>;

/// Time to connect.
const CONNECT: Duration = Duration::from_secs(10);
/// Time for an answer.
const ANSWER: Duration = Duration::from_secs(30);
/// How often the other computer must say something.
const PING: Duration = Duration::from_secs(10);
/// Silence after which the connection is considered lost.
const SILENCE: Duration = Duration::from_secs(25);
/// Waits before each attempt to return. The last one repeats.
const RETRIES: [Duration; 4] = [
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(5),
    Duration::from_secs(10),
];
/// Largest message, since a page of records has several megabytes.
const MAX_MESSAGE: usize = 16 * 1024 * 1024;
/// Memory for a stream that this program does not read in time.
const MAX_WAITING: usize = 8 * 1024 * 1024;

/// How the connection is.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RemoteLink {
    /// It works.
    Connected,
    /// It is being tried again.
    Interrupted {
        /// When it was lost.
        since: SystemTime,
        /// Why it was lost.
        reason: String,
    },
    /// It will not return. A new code is needed.
    Ended(ApiError),
}

/// Time without a connection.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Gap {
    /// When the connection was lost.
    pub from: SystemTime,
    /// When it returned.
    pub to: SystemTime,
}

/// What is known about the other computer.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RemoteStatus {
    /// The last that it said, which is old if the connection is interrupted.
    pub state: RemoteState,
    /// How the connection is.
    pub link: RemoteLink,
    /// When there was none, from the oldest.
    pub gaps: Vec<Gap>,
}

enum Command {
    Call {
        method: &'static str,
        params: Value,
        answer: oneshot::Sender<Result<Value, ApiError>>,
    },
    Subscribe {
        bus: String,
        answer: oneshot::Sender<Result<OwnedFd, ApiError>>,
    },
}

/// Another computer, only to look at it. The connection ends when every copy is gone.
#[derive(Clone)]
pub struct Remote {
    commands: mpsc::Sender<Command>,
    status: watch::Receiver<RemoteStatus>,
}

impl Remote {
    /// Connects with the code that the other computer showed.
    ///
    /// # Errors
    ///
    /// Fails if it does not answer, is not the computer of the code or refuses it.
    pub async fn connect(invitation: &Invitation) -> Result<Self, ApiError> {
        let mut socket = open(invitation).await?;
        let state = first_state(&mut socket).await?;
        let (status, watching) = watch::channel(RemoteStatus {
            state,
            link: RemoteLink::Connected,
            gaps: Vec::new(),
        });
        let (commands, queue) = mpsc::channel(16);
        let follower = Follower {
            invitation: invitation.clone(),
            queue,
            status,
            next_id: 1,
            waiting: HashMap::new(),
            subscriptions: Vec::new(),
        };
        tokio::spawn(follower.run(socket));
        Ok(Self {
            commands,
            status: watching,
        })
    }

    /// What is known now.
    #[must_use]
    pub fn status(&self) -> RemoteStatus {
        self.status.borrow().clone()
    }

    /// Waits until [`Remote::status`] has something new for this copy.
    pub async fn changed(&mut self) {
        if self.status.changed().await.is_err() {
            // It ended, and there will be no other change.
            std::future::pending().await
        }
    }

    /// Some records of the session that is shown, as in [`crate::Client::session_records`].
    ///
    /// # Errors
    ///
    /// Fails without a connection, or if that session is not shown.
    pub async fn session_records<T: DeserializeOwned>(
        &self,
        session: &str,
        after: u64,
        count: u32,
        filter: RecordFilter,
    ) -> Result<Vec<T>, ApiError> {
        let request = RecordsRequest {
            session: session.into(),
            after,
            count,
            filter,
        };
        self.call("get_records", &request).await
    }

    /// Follows a bus that the other computer is listening to. After an interruption it
    /// continues, and its [`Losses`] include what was missed.
    ///
    /// # Errors
    ///
    /// Fails without a connection, or if nobody is listening to that bus.
    pub async fn subscribe(&self, bus: &str) -> Result<LiveStream, ApiError> {
        let (answer, answered) = oneshot::channel();
        let bus = bus.into();
        let sent = self.commands.send(Command::Subscribe { bus, answer });
        sent.await.map_err(|_| self.gone())?;
        let socket = answered.await.map_err(|_| self.gone())??;
        LiveStream::open(socket).await
    }

    async fn call<T: DeserializeOwned>(
        &self,
        method: &'static str,
        params: &impl Serialize,
    ) -> Result<T, ApiError> {
        let (answer, answered) = oneshot::channel();
        let params = serde_json::to_value(params).map_err(|error| strange(&error))?;
        let command = Command::Call {
            method,
            params,
            answer,
        };
        self.commands.send(command).await.map_err(|_| self.gone())?;
        let value = match timeout(ANSWER, answered).await {
            Ok(answer) => answer.map_err(|_| self.gone())??,
            Err(_) => return Err(silent()),
        };
        serde_json::from_value(value).map_err(|error| strange(&error))
    }

    fn gone(&self) -> ApiError {
        match &self.status.borrow().link {
            RemoteLink::Ended(error) => error.clone(),
            _ => interrupted(),
        }
    }
}

/// Accepts only the certificate that the code names.
#[derive(Debug)]
struct Pinned {
    fingerprint: [u8; 32],
    provider: Arc<CryptoProvider>,
}

impl ServerCertVerifier for Pinned {
    fn verify_server_cert(
        &self,
        certificate: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _name: &ServerName<'_>,
        _ocsp: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        if Sha256::digest(certificate)[..] == self.fingerprint {
            return Ok(ServerCertVerified::assertion());
        }
        Err(rustls::CertificateError::ApplicationVerificationFailure.into())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _certificate: &CertificateDer<'_>,
        _signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Err(rustls::Error::General("only TLS 1.3 is used".into()))
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        let algorithms = &self.provider.signature_verification_algorithms;
        verify_tls13_signature(message, certificate, signature, algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        let algorithms = &self.provider.signature_verification_algorithms;
        algorithms.supported_schemes()
    }
}

/// The mathematics of TLS.
#[expect(
    deprecated,
    reason = "its replacement needs a much larger library in C, only to resist quantum computers"
)]
fn cryptography() -> CryptoProvider {
    ring::default_provider()
}

async fn open(invitation: &Invitation) -> Result<Socket, ApiError> {
    let address = invitation.address;
    let unreachable = |error: &dyn std::fmt::Display| {
        ApiError::new(
            ErrorCode::Disconnected,
            format!("The other computer did not answer at {address}: {error}"),
            "Check that it is still sharing, that both are on the same network, and its firewall.",
        )
    };
    let provider = Arc::new(cryptography());
    let config = ClientConfig::builder_with_provider(Arc::clone(&provider))
        .with_protocol_versions(&[&TLS13])
        .map_err(|error| strange(&error))?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(Pinned {
            fingerprint: invitation.fingerprint,
            provider,
        }))
        .with_no_client_auth();
    let connect = async {
        let stream = TcpStream::connect(address).await;
        let stream = stream.map_err(|error| unreachable(&error))?;
        let _ = stream.set_nodelay(true);
        let name = ServerName::IpAddress(address.ip().into());
        let tls = TlsConnector::from(Arc::new(config)).connect(name, stream);
        let tls = tls.await.map_err(|error| match wrong_certificate(&error) {
            true => ApiError::new(
                ErrorCode::PermissionDenied,
                format!("{address} is not the computer of the code: its certificate is another"),
                "Nothing was sent to it. Ask for a new code, and check who is on that network.",
            ),
            false => unreachable(&error),
        })?;
        let mut request = format!("wss://{address}/")
            .into_client_request()
            .map_err(|error| strange(&error))?;
        let token = format!("Bearer {}", crate::remote::hex(&invitation.token));
        let mut token = HeaderValue::from_str(&token).map_err(|error| strange(&error))?;
        token.set_sensitive(true);
        request.headers_mut().insert(AUTHORIZATION, token);
        let config = WebSocketConfig::default()
            .max_message_size(Some(MAX_MESSAGE))
            .max_frame_size(Some(MAX_MESSAGE));
        match client_async_with_config(request, tls, Some(config)).await {
            Ok((socket, _)) => Ok(socket),
            Err(tungstenite::Error::Http(answer)) => Err(match answer.status() {
                StatusCode::UNAUTHORIZED => ApiError::new(
                    ErrorCode::PermissionDenied,
                    "The code expired, was revoked or never was of that computer",
                    "Ask for a new code.",
                ),
                StatusCode::CONFLICT => ApiError::new(
                    ErrorCode::Busy,
                    "Another computer is using this code",
                    "Ask for a new code, and whether someone else should be looking.",
                ),
                other => unreachable(&other),
            }),
            Err(error) => Err(unreachable(&error)),
        }
    };
    match timeout(CONNECT, connect).await {
        Ok(result) => result,
        Err(_) => Err(unreachable(&"no response was observed")),
    }
}

fn wrong_certificate(error: &io::Error) -> bool {
    let error = error.get_ref().and_then(|error| error.downcast_ref());
    matches!(
        error,
        Some(rustls::Error::InvalidCertificate(
            rustls::CertificateError::ApplicationVerificationFailure
        ))
    )
}

async fn first_state(socket: &mut Socket) -> Result<RemoteState, ApiError> {
    let ask = json!({ "jsonrpc": "2.0", "id": 0, "method": "get_state" });
    let get = async {
        let sent = socket.send(Message::text(ask.to_string())).await;
        sent.map_err(|error| lost(&error))?;
        loop {
            let message = socket.next().await.ok_or_else(interrupted)?;
            let Message::Text(text) = message.map_err(|error| lost(&error))? else {
                continue;
            };
            let mut answer: Value = serde_json::from_str(&text).map_err(|e| strange(&e))?;
            if answer["id"] != 0 {
                continue;
            }
            if !answer["error"].is_null() {
                return Err(rpc::read_failure(&answer["error"]));
            }
            return read_state(answer["result"].take());
        }
    };
    timeout(ANSWER, get).await.unwrap_or_else(|_| Err(silent()))
}

fn read_state(value: Value) -> Result<RemoteState, ApiError> {
    // Before the rest, which another version may write in another way.
    let major = value["version"]["major"].as_u64();
    if major != Some(REMOTE_VERSION.major.into()) {
        return Err(ApiError::new(
            ErrorCode::IncompatibleVersion,
            "The other computer uses another version of remote access",
            "Install the same version of Interpres on both.",
        ));
    }
    serde_json::from_value(value).map_err(|error| strange(&error))
}

/// A stream for this program, in the same format as the ones of the local daemon.
struct Subscription {
    bus: String,
    /// Nothing while there is no connection.
    number: Option<u32>,
    capture: u64,
    /// Number of the first record of the capture that belongs to this stream.
    first: u64,
    received: u64,
    /// Losses of this client before the last connection.
    before: u64,
    losses: Losses,
    told: Losses,
    packets: mpsc::UnboundedSender<Vec<u8>>,
    waiting: Arc<AtomicUsize>,
}

impl Subscription {
    fn new(bus: String, given: Subscribed, socket: UnixDatagram) -> Self {
        let (packets, mut queue) = mpsc::unbounded_channel::<Vec<u8>>();
        let waiting = Arc::new(AtomicUsize::new(0));
        let left = Arc::clone(&waiting);
        tokio::spawn(async move {
            while let Some(packet) = queue.recv().await {
                left.fetch_sub(packet.len(), Ordering::Relaxed);
                // The program does not want it any more.
                if socket.send(&packet).await.is_err() {
                    return;
                }
            }
        });
        Self {
            bus,
            number: Some(given.subscription),
            capture: given.capture,
            first: given.sequence,
            received: 0,
            before: 0,
            losses: Losses::default(),
            told: Losses::default(),
            packets,
            waiting,
        }
    }

    /// Continues after an interruption. Returns whether it is still the same capture.
    fn resume(&mut self, given: Subscribed) -> bool {
        if given.capture != self.capture {
            self.end("it ended while the connection was interrupted");
            return false;
        }
        self.number = Some(given.subscription);
        // Everything that this program was not given, for any reason.
        self.before = given.sequence.saturating_sub(self.first + self.received);
        self.losses.client = self.before;
        self.tell(Vec::new());
        true
    }

    /// Passes on a packet. Fails if it is not valid.
    fn give(&mut self, packet: &[u8]) -> Result<(), String> {
        let mut passed = Vec::with_capacity(packet.len());
        for record in decode_packet(packet)? {
            match record {
                StreamRecord::Loss(losses) => {
                    self.losses = Losses {
                        client: self.before + losses.client,
                        ..losses
                    };
                }
                StreamRecord::Data { .. } => {
                    if self.waiting.load(Ordering::Relaxed) > MAX_WAITING {
                        self.before += 1;
                        self.losses.client += 1;
                        continue;
                    }
                    self.received += 1;
                    self.add(&record, &mut passed);
                }
                // This program already had one.
                StreamRecord::Hello { .. } if self.received > 0 || self.before > 0 => {}
                other => self.add(&other, &mut passed),
            }
        }
        self.tell(passed);
        Ok(())
    }

    /// Losses go before what follows them.
    fn add(&mut self, record: &StreamRecord, packet: &mut Vec<u8>) {
        if self.told != self.losses {
            self.told = self.losses;
            StreamRecord::Loss(self.losses).encode(packet);
        }
        let start = packet.len();
        record.encode(packet);
        // Losses that were added may not leave room for it.
        if packet.len() > MAX_PACKET {
            let rest = packet.split_off(start);
            self.pass(std::mem::replace(packet, rest));
        }
    }

    fn tell(&mut self, mut packet: Vec<u8>) {
        if self.told != self.losses {
            self.told = self.losses;
            StreamRecord::Loss(self.losses).encode(&mut packet);
        }
        self.pass(packet);
    }

    fn pass(&self, packet: Vec<u8>) {
        if !packet.is_empty() {
            self.waiting.fetch_add(packet.len(), Ordering::Relaxed);
            let _ = self.packets.send(packet);
        }
    }

    fn end(&mut self, reason: &str) {
        let mut packet = Vec::new();
        let reason = reason.into();
        self.add(&StreamRecord::End { reason }, &mut packet);
        self.pass(packet);
    }
}

/// What to do with an answer.
enum Waiting {
    Call(oneshot::Sender<Result<Value, ApiError>>),
    Subscribe(String, oneshot::Sender<Result<OwnedFd, ApiError>>),
    /// The bus of a subscription that returns.
    Resume(String, u64),
}

impl Waiting {
    fn fail(self, error: ApiError) {
        match self {
            Self::Call(answer) => drop(answer.send(Err(error))),
            Self::Subscribe(_, answer) => drop(answer.send(Err(error))),
            Self::Resume(..) => {}
        }
    }
}

enum Outcome {
    /// Nobody uses the connection any more.
    Unused,
    Lost(ApiError),
}

struct Follower {
    invitation: Invitation,
    queue: mpsc::Receiver<Command>,
    status: watch::Sender<RemoteStatus>,
    next_id: u64,
    waiting: HashMap<u64, Waiting>,
    subscriptions: Vec<Subscription>,
}

impl Follower {
    async fn run(mut self, mut socket: Socket) {
        loop {
            let reason = match self.follow(&mut socket).await {
                Outcome::Unused => {
                    let _ = timeout(Duration::from_secs(1), socket.close(None)).await;
                    return;
                }
                Outcome::Lost(error) if error.code == ErrorCode::PermissionDenied => {
                    for (_, waiting) in self.waiting.drain() {
                        waiting.fail(error.clone());
                    }
                    self.end(error);
                    return;
                }
                Outcome::Lost(error) => error,
            };
            drop(socket);
            let since = SystemTime::now();
            for (_, waiting) in self.waiting.drain() {
                waiting.fail(interrupted());
            }
            for subscription in &mut self.subscriptions {
                subscription.number = None;
            }
            self.status.send_modify(|status| {
                let reason = reason.message;
                status.link = RemoteLink::Interrupted { since, reason };
            });
            match self.reconnect().await {
                Some(Ok((state, new))) => {
                    socket = new;
                    self.status.send_modify(|status| {
                        status.state = state;
                        status.link = RemoteLink::Connected;
                        status.gaps.push(Gap {
                            from: since,
                            to: SystemTime::now(),
                        });
                    });
                }
                Some(Err(error)) => {
                    self.end(error);
                    return;
                }
                None => return,
            }
        }
    }

    fn end(&mut self, error: ApiError) {
        for subscription in &mut self.subscriptions {
            subscription.end(&error.message);
        }
        self.status.send_modify(|status| {
            status.link = RemoteLink::Ended(error);
        });
    }

    /// Tries until it returns or cannot. Nothing if nobody waits for it.
    async fn reconnect(&mut self) -> Option<Result<(RemoteState, Socket), ApiError>> {
        for attempt in 0.. {
            let pause = sleep(RETRIES[usize::min(attempt, RETRIES.len() - 1)]);
            let invitation = self.invitation.clone();
            let attempt = async {
                pause.await;
                let mut socket = open(&invitation).await?;
                let state = first_state(&mut socket).await?;
                Ok::<_, ApiError>((state, socket))
            };
            tokio::pin!(attempt);
            let result = loop {
                tokio::select! {
                    result = &mut attempt => break result,
                    command = self.queue.recv() => match command? {
                        Command::Call { answer, .. } => drop(answer.send(Err(interrupted()))),
                        Command::Subscribe { answer, .. } => {
                            drop(answer.send(Err(interrupted())));
                        }
                    },
                }
            };
            match result {
                Err(error)
                    if matches!(
                        error.code,
                        ErrorCode::PermissionDenied | ErrorCode::IncompatibleVersion
                    ) =>
                {
                    return Some(Err(error));
                }
                Err(_) => {}
                Ok(connected) => return Some(Ok(connected)),
            }
        }
        None
    }

    async fn follow(&mut self, socket: &mut Socket) -> Outcome {
        let returning: Vec<_> = self
            .subscriptions
            .iter()
            .map(|subscription| (subscription.bus.clone(), subscription.capture))
            .collect();
        for (bus, capture) in returning {
            let params = json!({ "bus": bus });
            let waiting = Waiting::Resume(bus, capture);
            if let Err(error) = self.ask(socket, "subscribe", params, waiting).await {
                return Outcome::Lost(error);
            }
        }
        let mut ping = interval(PING);
        let mut heard = Instant::now();
        loop {
            let result = tokio::select! {
                command = self.queue.recv() => match command {
                    None => return Outcome::Unused,
                    Some(Command::Call { method, params, answer }) => {
                        self.ask(socket, method, params, Waiting::Call(answer)).await
                    }
                    Some(Command::Subscribe { bus, answer }) => {
                        let params = json!({ "bus": bus });
                        let waiting = Waiting::Subscribe(bus, answer);
                        self.ask(socket, "subscribe", params, waiting).await
                    }
                },
                message = socket.next() => {
                    heard = Instant::now();
                    match message {
                        Some(Ok(message)) => self.hear(message),
                        Some(Err(error)) => Err(lost(&error)),
                        None => Err(interrupted()),
                    }
                }
                _ = ping.tick() => {
                    if heard.elapsed() > SILENCE {
                        return Outcome::Lost(silent());
                    }
                    say(socket, Message::Ping(Bytes::new())).await
                }
            };
            if let Err(error) = result {
                return Outcome::Lost(error);
            }
            // Programs that closed their stream.
            let left = |s: &Subscription| s.packets.is_closed().then_some(s.number).flatten();
            let left: Vec<_> = self.subscriptions.iter().filter_map(left).collect();
            self.subscriptions.retain(|s| !s.packets.is_closed());
            for number in left {
                let params = json!({ "subscription": number });
                let text = json!({ "jsonrpc": "2.0", "method": "unsubscribe", "params": params });
                if let Err(error) = say(socket, Message::text(text.to_string())).await {
                    return Outcome::Lost(error);
                }
            }
        }
    }

    async fn ask(
        &mut self,
        socket: &mut Socket,
        method: &str,
        params: Value,
        waiting: Waiting,
    ) -> Result<(), ApiError> {
        let id = self.next_id;
        self.next_id += 1;
        let text = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        self.waiting.insert(id, waiting);
        say(socket, Message::text(text.to_string())).await
    }

    fn hear(&mut self, message: Message) -> Result<(), ApiError> {
        match message {
            Message::Text(text) => {
                let mut value: Value = serde_json::from_str(&text).map_err(|e| strange(&e))?;
                if value["method"] == "state" {
                    let state = read_state(value["params"].take())?;
                    self.status.send_modify(|status| status.state = state);
                } else if let Some(waiting) =
                    value["id"].as_u64().and_then(|id| self.waiting.remove(&id))
                {
                    let error = &value["error"];
                    let result = match error.is_null() {
                        true => Ok(value["result"].take()),
                        false => Err(rpc::read_failure(error)),
                    };
                    self.answer(waiting, result)?;
                }
                Ok(())
            }
            Message::Binary(bytes) => {
                let Some((number, packet)) = bytes.split_first_chunk::<4>() else {
                    return Err(strange(&"a packet has no number"));
                };
                let number = u32::from_le_bytes(*number);
                let mut all = self.subscriptions.iter_mut();
                // One that just closed may still send something.
                let Some(subscription) = all.find(|s| s.number == Some(number)) else {
                    return Ok(());
                };
                subscription.give(packet).map_err(|error| strange(&error))
            }
            Message::Close(Some(frame)) if u16::from(frame.code) == REMOTE_ENDED => {
                Err(ApiError::new(
                    ErrorCode::PermissionDenied,
                    "The technician ended the access, or its time ended",
                    "Ask for another code.",
                ))
            }
            Message::Close(_) => Err(interrupted()),
            _ => Ok(()),
        }
    }

    fn answer(
        &mut self,
        waiting: Waiting,
        result: Result<Value, ApiError>,
    ) -> Result<(), ApiError> {
        let given = |value| serde_json::from_value(value).map_err(|error| strange(&error));
        match waiting {
            Waiting::Call(answer) => drop(answer.send(result)),
            Waiting::Subscribe(bus, answer) => {
                let new = result.and_then(given).and_then(|given: Subscribed| {
                    let (ours, theirs) = pair().map_err(|error| strange(&error))?;
                    let subscription = Subscription::new(bus, given, ours);
                    self.subscriptions.push(subscription);
                    Ok(theirs)
                });
                let _ = answer.send(new);
            }
            Waiting::Resume(bus, capture) => {
                let mut all = self.subscriptions.iter_mut();
                let found = all.position(|s| s.bus == bus && s.capture == capture);
                let Some(index) = found else {
                    return Ok(());
                };
                let subscription = &mut self.subscriptions[index];
                let resumed = match result {
                    Ok(value) => subscription.resume(given(value)?),
                    Err(error) => {
                        subscription.end(&error.message);
                        false
                    }
                };
                if !resumed {
                    self.subscriptions.remove(index);
                }
            }
        }
        Ok(())
    }
}

/// A socket like the ones that the daemon gives.
fn pair() -> io::Result<(UnixDatagram, OwnedFd)> {
    let (ours, theirs) = StdDatagram::pair()?;
    ours.set_nonblocking(true)?;
    Ok((UnixDatagram::from_std(ours)?, theirs.into()))
}

async fn say(socket: &mut Socket, message: Message) -> Result<(), ApiError> {
    match timeout(SILENCE, socket.send(message)).await {
        Ok(sent) => sent.map_err(|error| lost(&error)),
        Err(_) => Err(silent()),
    }
}

fn interrupted() -> ApiError {
    ApiError::new(
        ErrorCode::Disconnected,
        "The connection with the other computer was interrupted",
        "It is tried again. Check the network of both.",
    )
}

fn lost(error: &dyn std::fmt::Display) -> ApiError {
    let mut result = interrupted();
    result.message = format!("{}: {error}", result.message);
    result
}

fn silent() -> ApiError {
    ApiError::new(
        ErrorCode::Timeout,
        "The other computer stopped answering",
        "It is tried again. Check the network of both.",
    )
}

fn strange(error: &dyn std::fmt::Display) -> ApiError {
    ApiError::new(
        ErrorCode::IncompatibleVersion,
        format!("The other computer said something that cannot be understood: {error}"),
        "Install the same version of Interpres on both.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const GIVEN: Subscribed = Subscribed {
        subscription: 1,
        capture: 77,
        sequence: 10,
    };

    fn data(sequence: u64) -> StreamRecord {
        StreamRecord::Data {
            sequence,
            time_ns: 1,
            data: vec![1],
        }
    }

    fn packet(records: &[StreamRecord]) -> Vec<u8> {
        let mut packet = Vec::new();
        records.iter().for_each(|record| record.encode(&mut packet));
        packet
    }

    /// What a program would read.
    fn taken(queue: &mut mpsc::UnboundedReceiver<Vec<u8>>) -> Vec<StreamRecord> {
        let packets = std::iter::from_fn(|| queue.try_recv().ok());
        packets
            .flat_map(|packet| decode_packet(&packet).expect("it is valid"))
            .collect()
    }

    fn subscription() -> (Subscription, mpsc::UnboundedReceiver<Vec<u8>>) {
        let (packets, queue) = mpsc::unbounded_channel();
        let subscription = Subscription {
            bus: "a/can".into(),
            number: Some(1),
            capture: GIVEN.capture,
            first: GIVEN.sequence,
            received: 0,
            before: 0,
            losses: Losses::default(),
            told: Losses::default(),
            packets,
            waiting: Arc::default(),
        };
        (subscription, queue)
    }

    fn client(losses: u64) -> StreamRecord {
        StreamRecord::Loss(Losses {
            client: losses,
            ..Losses::default()
        })
    }

    #[test]
    fn what_was_missed_during_an_interruption_is_counted() {
        let (mut stream, mut queue) = subscription();
        stream.give(&packet(&[data(10), data(11)])).expect("valid");
        assert_eq!(taken(&mut queue), [data(10), data(11)]);
        let returned = Subscribed {
            subscription: 1,
            sequence: 17,
            ..GIVEN
        };
        assert!(stream.resume(returned));
        // Later losses are added to the ones of the interruption.
        let later = [data(17), client(3), data(21)];
        stream.give(&packet(&later)).expect("valid");
        let expected = [client(5), data(17), client(8), data(21)];
        assert_eq!(taken(&mut queue), expected);
        // Twelve numbers from 10 to 21: four arrived and eight did not.
        assert_eq!(stream.received, 4);
    }

    #[test]
    fn losses_that_were_not_told_before_it_are_included_once() {
        let (mut stream, mut queue) = subscription();
        let first = packet(&[client(2), data(12)]);
        stream.give(&first).expect("valid");
        let returned = Subscribed {
            sequence: 14,
            ..GIVEN
        };
        assert!(stream.resume(returned));
        assert_eq!(taken(&mut queue), [client(2), data(12), client(3)]);
    }

    #[test]
    fn another_capture_of_the_same_bus_is_not_a_continuation() {
        let (mut stream, mut queue) = subscription();
        let other = Subscribed {
            capture: 78,
            sequence: 500,
            ..GIVEN
        };
        assert!(!stream.resume(other));
        let end = taken(&mut queue);
        assert!(matches!(&end[..], [StreamRecord::End { .. }]), "{end:?}");
    }

    #[test]
    fn a_program_that_does_not_read_loses_records_and_knows_it() {
        let (mut stream, mut queue) = subscription();
        stream.waiting.store(MAX_WAITING + 1, Ordering::Relaxed);
        stream.give(&packet(&[data(10), data(11)])).expect("valid");
        stream.waiting.store(0, Ordering::Relaxed);
        stream.give(&packet(&[data(12)])).expect("valid");
        assert_eq!(taken(&mut queue), [client(2), data(12)]);
    }
}
