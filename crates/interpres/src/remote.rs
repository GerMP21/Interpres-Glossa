// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Shows this computer to others through the network. It only knows [`View`], which
//! has nothing to operate the equipment, so there is nothing that it could permit by
//! mistake.

use std::{
    collections::{BTreeMap, HashMap},
    io,
    net::{IpAddr, SocketAddr, TcpListener as StdListener},
    os::{fd::OwnedFd, unix::net::UnixDatagram as StdDatagram},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    thread,
    time::Duration,
};

use futures_util::{SinkExt, StreamExt, future::BoxFuture};
use interpres_client::{
    ApiError, ErrorCode, Invitation, MAX_PACKET, REMOTE_ENDED, RecordsRequest, RemoteState,
    SharingGuest, SharingState, SubscribeRequest, Subscribed, rpc,
};
use nix::{
    ifaddrs::getifaddrs,
    net::if_::InterfaceFlags,
    sys::socket::{SockaddrStorage, setsockopt, sockopt},
};
use rustix::{
    net::{AddressFamily, SocketFlags, SocketType, bind, listen, socket_with},
    time::{ClockId, clock_gettime},
};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::{
    net::{TcpListener, TcpStream, UnixDatagram},
    sync::{Notify, mpsc, oneshot, watch},
    task::JoinSet,
    time::timeout,
};
use tokio_rustls::{
    TlsAcceptor,
    rustls::{
        ServerConfig,
        crypto::{CryptoProvider, ring},
        pki_types::PrivateKeyDer,
        version::TLS13,
    },
    server::TlsStream,
};
use tokio_tungstenite::{
    WebSocketStream, accept_hdr_async_with_config,
    tungstenite::{
        Message,
        handshake::server::{ErrorResponse, Request, Response},
        http::{StatusCode, header::AUTHORIZATION},
        protocol::{CloseFrame, WebSocketConfig},
    },
};

use crate::live::Followed;

/// Everything that another computer can ask for. PRU-21 and PRU-24 check that the
/// rest does not exist.
pub const METHODS: [&str; 4] = ["get_state", "get_records", "subscribe", "unsubscribe"];

/// Longest time that a code is valid.
pub const MAX_MINUTES: u32 = 24 * 60;
/// Valid codes at the same time.
const MAX_CODES: usize = 8;
/// Connections, including the ones that have not shown a code.
const MAX_CONNECTIONS: usize = 16;
/// Buses that one computer follows.
const MAX_SUBSCRIPTIONS: usize = 16;
/// Largest request.
const MAX_REQUEST: usize = 16 * 1024;
/// Wrong codes of an address in a minute, before it is not listened to.
const MAX_WRONG: u32 = 5;
const MINUTE: Duration = Duration::from_secs(60);
/// Time to connect and show a code.
const GREETING: Duration = Duration::from_secs(10);
/// Time to tell a connection that it ended on purpose.
const FAREWELL: Duration = Duration::from_millis(500);
/// Silence after which a connection is closed. The other end speaks every 10 s.
const SILENCE: Duration = Duration::from_secs(30);
/// How often the state is compared with the last one that was sent.
const LOOK: Duration = Duration::from_millis(500);

type Socket = WebSocketStream<TlsStream<TcpStream>>;

/// What can be looked at.
pub trait View: Send + Sync {
    fn state(&self) -> BoxFuture<'_, Result<RemoteState, ApiError>>;
    fn records(&self, request: RecordsRequest) -> BoxFuture<'_, Result<Vec<Value>, ApiError>>;
    /// Nothing if nobody is listening to that bus.
    fn follow(&self, bus: &str) -> io::Result<Option<Followed>>;
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Time since the computer started, which also passes while it sleeps and which
/// nobody can set.
fn uptime() -> Duration {
    let time = clock_gettime(ClockId::Boottime);
    let (seconds, nanos) = (time.tv_sec.try_into(), time.tv_nsec.try_into());
    Duration::new(seconds.unwrap_or(0), nanos.unwrap_or(0))
}

/// The mathematics of TLS.
#[expect(
    deprecated,
    reason = "its replacement needs a much larger library in C, only to resist quantum computers"
)]
fn cryptography() -> CryptoProvider {
    ring::default_provider()
}

/// The network where the daemon listens.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Place {
    pub interface: String,
    pub address: IpAddr,
    /// Bits that the addresses of the network share.
    pub prefix: u8,
    /// A tunnel to one address has no network. Whatever arrives through it came from
    /// where the user wanted.
    pub tunnel: bool,
}

impl Place {
    /// Finds an interface by its name.
    ///
    /// # Errors
    ///
    /// Fails with the ones that there are if it has no address that can be used.
    pub fn find(interface: &str) -> Result<Self, ApiError> {
        let all = Self::all();
        let of_interface = |place: &&Self| place.interface == interface;
        let mut found = all.iter().filter(of_interface);
        let v4 = found.clone().find(|place| place.address.is_ipv4());
        v4.or_else(|| found.next()).cloned().ok_or_else(|| {
            let names: Vec<_> = all
                .iter()
                .filter(|place| place.address.is_ipv4())
                .map(|place| format!("`{}` ({})", place.interface, place.address))
                .collect();
            let message = match interface {
                "" => "The interface was not chosen".into(),
                other => format!("`{other}` is not a connected interface of this computer"),
            };
            let action = format!("Choose one of these: {}.", names.join(", "));
            ApiError::new(ErrorCode::Unsupported, message, action)
        })
    }

    /// One address of each interface that can be shared, without the one that only
    /// reaches this computer. Simulated ones have only that, so that a test never opens
    /// the real network.
    #[must_use]
    pub fn choices() -> Vec<Self> {
        let mut places: Vec<Self> = Vec::new();
        for place in Self::all() {
            let new = places.iter().all(|own| own.interface != place.interface);
            if new && place.address.is_loopback() == cfg!(feature = "sim") {
                places.extend(Self::find(&place.interface));
            }
        }
        places
    }

    fn all() -> Vec<Self> {
        let Ok(interfaces) = getifaddrs() else {
            return Vec::new();
        };
        interfaces
            .filter(|one| one.flags.contains(InterfaceFlags::IFF_UP))
            .filter_map(|one| {
                let address = ip(&one.address?)?;
                let prefix = match ip(&one.netmask?)? {
                    IpAddr::V4(mask) => mask.to_bits().count_ones(),
                    IpAddr::V6(mask) => mask.to_bits().count_ones(),
                };
                // Its addresses need the interface, which a code cannot say.
                if matches!(address, IpAddr::V6(v6) if v6.is_unicast_link_local()) {
                    return None;
                }
                Some(Self {
                    interface: one.interface_name,
                    address,
                    prefix: u8::try_from(prefix).ok()?,
                    tunnel: one.flags.contains(InterfaceFlags::IFF_POINTOPOINT),
                })
            })
            .collect()
    }

    /// Whether an address is of this network.
    #[must_use]
    pub fn admits(&self, other: IpAddr) -> bool {
        let same = |ours: u128, theirs: u128, bits: u8| {
            let shift = u32::from(bits - self.prefix.min(bits));
            // Without a prefix there is nothing to compare, and both are `None`.
            ours.checked_shr(shift) == theirs.checked_shr(shift)
        };
        match (self.address, other.to_canonical()) {
            (IpAddr::V4(_), IpAddr::V4(_)) if self.tunnel && self.prefix == 32 => true,
            (IpAddr::V6(_), IpAddr::V6(_)) if self.tunnel && self.prefix == 128 => true,
            (IpAddr::V4(a), IpAddr::V4(b)) => same(a.to_bits().into(), b.to_bits().into(), 32),
            (IpAddr::V6(a), IpAddr::V6(b)) => same(a.to_bits(), b.to_bits(), 128),
            _ => false,
        }
    }

    /// Only hears what arrives through the interface, whatever the routes say.
    fn listen(&self, port: u16) -> io::Result<StdListener> {
        let family = match self.address {
            IpAddr::V4(_) => AddressFamily::INET,
            IpAddr::V6(_) => AddressFamily::INET6,
        };
        let flags = SocketFlags::CLOEXEC | SocketFlags::NONBLOCK;
        let socket = socket_with(family, SocketType::STREAM, flags, None)?;
        rustix::net::sockopt::set_socket_reuseaddr(&socket, true)?;
        setsockopt(
            &socket,
            sockopt::BindToDevice,
            &self.interface.clone().into(),
        )?;
        bind(&socket, &SocketAddr::new(self.address, port))?;
        listen(&socket, 16)?;
        Ok(StdListener::from(socket))
    }
}

fn ip(storage: &SockaddrStorage) -> Option<IpAddr> {
    let v4 = storage.as_sockaddr_in().map(|v4| IpAddr::V4(v4.ip()));
    v4.or_else(|| Some(IpAddr::V6(storage.as_sockaddr_in6()?.ip())))
}

/// A code, without its token.
struct Code {
    /// SHA-256 of the token.
    hash: [u8; 32],
    /// Uptime when it stops being valid.
    expires: Duration,
    shown: SharingGuest,
    /// The connection that uses it.
    connection: Option<(IpAddr, Arc<Notify>)>,
}

#[derive(Default)]
struct Codes {
    last: u32,
    valid: Vec<Code>,
    refused: u32,
    /// Wrong codes of each address, since when.
    wrong: BTreeMap<IpAddr, (u32, Duration)>,
}

struct Shared {
    view: Arc<dyn View>,
    place: Place,
    address: SocketAddr,
    session: String,
    fingerprint: [u8; 32],
    codes: Mutex<Codes>,
    /// Something of [`SharingState`] is different.
    changed: Arc<Notify>,
    /// Nobody else is accepted.
    closing: Notify,
    /// The last state of the view, as it is sent.
    state: watch::Sender<Option<Value>>,
}

/// A connection that showed a valid code.
struct Guest {
    shared: Arc<Shared>,
    number: u32,
    /// The code is not valid any more, or another connection uses it.
    leave: Arc<Notify>,
}

impl Drop for Guest {
    fn drop(&mut self) {
        let mut codes = lock(&self.shared.codes);
        let code = codes
            .valid
            .iter_mut()
            .find(|c| c.shown.number == self.number);
        if let Some(code) = code
            && let Some((_, leave)) = &code.connection
            && Arc::ptr_eq(leave, &self.leave)
        {
            code.connection = None;
            code.shown.address.clear();
            code.shown.since.clear();
            self.shared.changed.notify_one();
        }
    }
}

fn now() -> String {
    crate::sessions::format::timestamp(&jiff::ZonedDateTime::now())
}

impl Shared {
    fn invite(&self, minutes: u32) -> Result<String, ApiError> {
        if !(1..=MAX_MINUTES).contains(&minutes) {
            return Err(ApiError::new(
                ErrorCode::Unsupported,
                format!("A code is valid from 1 to {MAX_MINUTES} minutes"),
                "Create another one when it ends.",
            ));
        }
        let mut token = [0; 32];
        let random = cryptography().secure_random;
        random.fill(&mut token).map_err(|_| {
            let action = "Restart the service.";
            ApiError::new(ErrorCode::Internal, "There are no random numbers", action)
        })?;
        let mut codes = lock(&self.codes);
        if codes.valid.len() >= MAX_CODES {
            return Err(ApiError::new(
                ErrorCode::Busy,
                format!("There are already {MAX_CODES} valid codes"),
                "Revoke one that is not needed.",
            ));
        }
        let time = Duration::from_secs(u64::from(minutes) * 60);
        let end = jiff::ZonedDateTime::now().saturating_add(time);
        codes.last += 1;
        let shown = SharingGuest {
            number: codes.last,
            expires: crate::sessions::format::timestamp(&end),
            ..SharingGuest::default()
        };
        codes.valid.push(Code {
            hash: Sha256::digest(token).into(),
            expires: uptime() + time,
            shown,
            connection: None,
        });
        drop(codes);
        self.changed.notify_one();
        let invitation = Invitation {
            address: self.address,
            token,
            fingerprint: self.fingerprint,
        };
        Ok(invitation.to_string())
    }

    fn revoke(&self, number: u32) -> bool {
        let mut codes = lock(&self.codes);
        let before = codes.valid.len();
        codes.valid.retain(|code| {
            let stays = code.shown.number != number;
            if !stays && let Some((_, leave)) = &code.connection {
                leave.notify_one();
            }
            stays
        });
        let found = codes.valid.len() != before;
        drop(codes);
        self.changed.notify_one();
        found
    }

    fn revoke_all(&self) {
        let mut codes = lock(&self.codes);
        for (_, leave) in codes.valid.drain(..).filter_map(|code| code.connection) {
            leave.notify_one();
        }
    }

    fn end_expired(&self) {
        let now = uptime();
        let expired: Vec<_> = lock(&self.codes)
            .valid
            .iter()
            .filter(|code| code.expires <= now)
            .map(|code| code.shown.number)
            .collect();
        for number in expired {
            self.revoke(number);
        }
    }

    fn refuse(&self, address: IpAddr, why: &str, wrong: bool) {
        eprintln!("interpres: a remote connection from {address} was refused: {why}");
        let mut codes = lock(&self.codes);
        codes.refused = codes.refused.saturating_add(1);
        if wrong {
            let now = uptime();
            codes.wrong.retain(|_, (_, since)| *since + MINUTE > now);
            codes.wrong.entry(address).or_insert((0, now)).0 += 1;
        }
        drop(codes);
        self.changed.notify_one();
    }

    /// Whether to listen to an address at all.
    fn hears(&self, address: IpAddr) -> bool {
        if !self.place.admits(address) {
            self.refuse(address, "it is not of the shared network", false);
            return false;
        }
        let codes = lock(&self.codes);
        let wrong = codes.wrong.get(&address);
        !wrong.is_some_and(|(times, since)| *times >= MAX_WRONG && *since + MINUTE > uptime())
    }

    /// Finds the code of a request. The rest of the connection depends on it.
    fn admit(self: &Arc<Self>, request: &Request, from: SocketAddr) -> Result<Guest, StatusCode> {
        let header = request.headers().get(AUTHORIZATION);
        let token = header.and_then(|value| value.to_str().ok()?.strip_prefix("Bearer "));
        let Some(token) = token.and_then(unhex) else {
            self.refuse(from.ip(), "it had no token", true);
            return Err(StatusCode::UNAUTHORIZED);
        };
        let hash: [u8; 32] = Sha256::digest(token).into();
        let now = uptime();
        let mut codes = lock(&self.codes);
        // Every code is compared completely, so the time says nothing.
        let mut found = None;
        for (index, code) in codes.valid.iter().enumerate() {
            let pairs = code.hash.iter().zip(&hash);
            let different = pairs.fold(0, |all, (a, b)| all | (a ^ b));
            if std::hint::black_box(different) == 0 && code.expires > now {
                found = Some(index);
            }
        }
        let Some(index) = found else {
            drop(codes);
            self.refuse(from.ip(), "its token is not valid", true);
            return Err(StatusCode::UNAUTHORIZED);
        };
        let code = &mut codes.valid[index];
        if let Some((address, leave)) = &code.connection {
            // The same computer returned before its last connection was known to be lost.
            if *address != from.ip() {
                drop(codes);
                self.refuse(from.ip(), "another computer uses its code", false);
                return Err(StatusCode::CONFLICT);
            }
            leave.notify_one();
        }
        let leave = Arc::new(Notify::new());
        code.connection = Some((from.ip(), Arc::clone(&leave)));
        code.shown.address = from.to_string();
        code.shown.since = self::now();
        let number = code.shown.number;
        codes.wrong.remove(&from.ip());
        drop(codes);
        self.changed.notify_one();
        eprintln!("interpres: {from} looks at this computer with the code {number}");
        Ok(Guest {
            shared: Arc::clone(self),
            number,
            leave,
        })
    }
}

fn unhex(text: &str) -> Option<[u8; 32]> {
    let mut bytes = [0; 32];
    if text.len() != 64 || !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[index * 2..][..2], 16).ok()?;
    }
    Some(bytes)
}

/// Listens until it is dropped, which also closes every connection.
pub struct Server {
    shared: Arc<Shared>,
    /// Its thread ends when this is dropped.
    _alive: oneshot::Sender<()>,
    ended: oneshot::Receiver<()>,
}

impl Server {
    /// Starts to listen, in a thread of its own: what it encrypts for a viewer must not
    /// delay the programs of this computer. Nobody can connect until there is a code.
    ///
    /// # Errors
    ///
    /// Fails if the port cannot be opened.
    pub fn start(
        view: Arc<dyn View>,
        place: Place,
        port: u16,
        session: &str,
        changed: Arc<Notify>,
    ) -> Result<Self, ApiError> {
        let interface = place.interface.clone();
        let failed = |error: &dyn std::fmt::Display| {
            ApiError::new(
                ErrorCode::BusFailure,
                format!("The port {port} of {} was not opened: {error}", interface),
                "Use another port, from 1024 to 65535, or close the program that has it.",
            )
        };
        let listener = place.listen(port).map_err(|error| ApiError {
            errno: error.raw_os_error(),
            ..failed(&error)
        })?;
        let address = listener.local_addr().map_err(|error| failed(&error))?;
        // Only in memory, and another each time. The code has its fingerprint.
        let own = rcgen::generate_simple_self_signed(vec!["interpres".into()])
            .map_err(|error| failed(&error))?;
        let certificate = own.cert.der().clone();
        let fingerprint = Sha256::digest(&certificate).into();
        let key = PrivateKeyDer::from(own.signing_key);
        let config = ServerConfig::builder_with_provider(Arc::new(cryptography()))
            .with_protocol_versions(&[&TLS13])
            .and_then(|config| {
                config
                    .with_no_client_auth()
                    .with_single_cert(vec![certificate], key)
            })
            .map_err(|error| failed(&error))?;
        let shared = Arc::new(Shared {
            view,
            place,
            address,
            session: session.into(),
            fingerprint,
            codes: Mutex::default(),
            changed,
            closing: Notify::new(),
            state: watch::Sender::new(None),
        });
        let acceptor = TlsAcceptor::from(Arc::new(config));
        let (alive, left) = oneshot::channel();
        let (end, ended) = oneshot::channel();
        let (ready, started) = std::sync::mpsc::channel();
        let theirs = Arc::clone(&shared);
        thread::Builder::new()
            .name("remote access".into())
            .spawn(move || {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build();
                let prepared = runtime.and_then(|runtime| {
                    let context = runtime.enter();
                    let listener = TcpListener::from_std(listener)?;
                    drop(context);
                    Ok((runtime, listener))
                });
                let (runtime, listener) = match prepared {
                    Ok(prepared) => prepared,
                    Err(error) => {
                        let _ = ready.send(Err(error));
                        return;
                    }
                };
                let _ = ready.send(Ok(()));
                runtime.block_on(async {
                    tokio::select! {
                        () = accept(Arc::clone(&theirs), listener, acceptor) => {}
                        () = look(theirs) => {}
                        _ = left => {}
                    }
                });
                // The port and every connection are closed before saying it.
                drop(runtime);
                let _ = end.send(());
            })
            .map_err(|error| failed(&error))?;
        started
            .recv()
            .map_err(|error| failed(&error))?
            .map_err(|error| failed(&error))?;
        Ok(Self {
            shared,
            _alive: alive,
            ended,
        })
    }

    /// Creates a code. It is not kept, so it cannot be shown again.
    ///
    /// # Errors
    ///
    /// Fails if there are too many, or the time is not valid.
    pub fn invite(&self, minutes: u32) -> Result<String, ApiError> {
        self.shared.invite(minutes)
    }

    /// Makes a code useless and closes its connection. Returns whether there was one.
    #[must_use]
    pub fn revoke(&self, number: u32) -> bool {
        self.shared.revoke(number)
    }

    /// Closes the port and every connection, and tells them that it is on purpose.
    pub async fn end(self) {
        self.shared.revoke_all();
        self.shared.closing.notify_one();
        let _ = timeout(FAREWELL * 2, self.ended).await;
    }

    #[must_use]
    pub fn state(&self) -> SharingState {
        let codes = lock(&self.shared.codes);
        SharingState {
            active: true,
            address: self.shared.address.to_string(),
            interface: self.shared.place.interface.clone(),
            tunnel: self.shared.place.tunnel,
            session: self.shared.session.clone(),
            guests: codes.valid.iter().map(|code| code.shown.clone()).collect(),
            refused: codes.refused,
        }
    }
}

/// Ends old codes, and keeps the state that guests see.
async fn look(shared: Arc<Shared>) {
    let mut time = tokio::time::interval(LOOK);
    time.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        time.tick().await;
        shared.end_expired();
        if shared.state.receiver_count() == 0 {
            // The next one asks for it, and an old one would hide a change.
            shared.state.send_if_modified(|last| {
                *last = None;
                false
            });
            continue;
        }
        if let Ok(state) = shared.view.state().await {
            let state = json!(state);
            shared.state.send_if_modified(|last| {
                let changed = last.as_ref() != Some(&state);
                *last = Some(state);
                changed
            });
        }
    }
}

async fn accept(shared: Arc<Shared>, listener: TcpListener, acceptor: TlsAcceptor) {
    let mut connections = JoinSet::new();
    loop {
        let accepted = tokio::select! {
            accepted = listener.accept() => accepted,
            Some(_) = connections.join_next() => continue,
            () = shared.closing.notified() => break,
        };
        let (stream, from) = match accepted {
            Ok(accepted) => accepted,
            Err(error) => {
                eprintln!("interpres: a remote connection was not accepted: {error}");
                // Such as no descriptors left, which does not end at once.
                tokio::time::sleep(Duration::from_millis(200)).await;
                continue;
            }
        };
        if connections.len() >= MAX_CONNECTIONS || !shared.hears(from.ip()) {
            continue;
        }
        let greeting = greet(Arc::clone(&shared), acceptor.clone(), stream, from);
        connections.spawn(async move {
            if let Ok(Some((guest, mut socket))) = timeout(GREETING, greeting).await {
                let leave = Arc::clone(&guest.leave);
                let dismissed = tokio::select! {
                    // Also while something is being sent.
                    () = leave.notified() => true,
                    () = serve(&guest, &mut socket) => false,
                };
                if dismissed {
                    let farewell = CloseFrame {
                        code: REMOTE_ENDED.into(),
                        reason: "the access ended".into(),
                    };
                    let _ = timeout(FAREWELL, socket.close(Some(farewell))).await;
                }
            }
        });
    }
    drop(listener);
    while connections.join_next().await.is_some() {}
}

/// Says nothing about this computer to whoever has no valid code.
async fn greet(
    shared: Arc<Shared>,
    acceptor: TlsAcceptor,
    stream: TcpStream,
    from: SocketAddr,
) -> Option<(Guest, Socket)> {
    let _ = stream.set_nodelay(true);
    let stream = acceptor.accept(stream).await.ok()?;
    let config = WebSocketConfig::default()
        .max_message_size(Some(MAX_REQUEST))
        .max_frame_size(Some(MAX_REQUEST));
    let mut guest = None;
    let check = |request: &Request, response: Response| match shared.admit(request, from) {
        Ok(admitted) => {
            guest = Some(admitted);
            Ok(response)
        }
        Err(status) => {
            let mut refusal = ErrorResponse::new(None);
            *refusal.status_mut() = status;
            Err(refusal)
        }
    };
    let socket = accept_hdr_async_with_config(stream, check, Some(config)).await;
    Some((guest?, socket.ok()?))
}

/// What a guest is following.
struct Following {
    tasks: JoinSet<u32>,
    each: HashMap<u32, tokio::task::AbortHandle>,
    last: u32,
    packets: mpsc::Sender<Vec<u8>>,
}

async fn serve(guest: &Guest, socket: &mut Socket) {
    let shared = &guest.shared;
    // One at a time, so a slow network makes the capture's own queue discard and count.
    let (packets, mut ready) = mpsc::channel(1);
    let mut following = Following {
        tasks: JoinSet::new(),
        each: HashMap::new(),
        last: 0,
        packets,
    };
    let mut state = shared.state.subscribe();
    let _ = state.borrow_and_update();
    loop {
        let message = tokio::select! {
            message = timeout(SILENCE, socket.next()) => {
                let Ok(Some(Ok(message))) = message else {
                    return;
                };
                let Message::Text(text) = message else {
                    if message.is_close() {
                        return;
                    }
                    continue;
                };
                match answer(&*shared.view, &mut following, &text).await {
                    Some(answer) => Message::text(answer.to_string()),
                    None => continue,
                }
            }
            Some(packet) = ready.recv() => Message::binary(packet),
            Some(ended) = following.tasks.join_next() => {
                if let Ok(number) = ended {
                    following.each.remove(&number);
                }
                continue;
            }
            Ok(()) = state.changed() => {
                let state = state.borrow_and_update().clone();
                let note = json!({ "jsonrpc": "2.0", "method": "state", "params": state });
                Message::text(note.to_string())
            }
        };
        if !matches!(timeout(SILENCE, socket.send(message)).await, Ok(Ok(()))) {
            return;
        }
    }
}

/// Answers a request of JSON-RPC, unless it does not want an answer.
async fn answer(view: &dyn View, following: &mut Following, text: &str) -> Option<Value> {
    let reply = |id: Value, result: Result<Value, Value>| {
        Some(match result {
            Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
            Err(error) => json!({ "jsonrpc": "2.0", "id": id, "error": error }),
        })
    };
    let Ok(mut request) = serde_json::from_str::<Value>(text) else {
        let error = rpc::error(rpc::PARSE_ERROR, "This is not JSON");
        return reply(Value::Null, Err(error));
    };
    let id = request.get_mut("id").map(Value::take);
    let valid_id = matches!(
        id,
        None | Some(Value::Null | Value::Number(_) | Value::String(_))
    );
    let method = request["method"].as_str().unwrap_or_default().to_owned();
    if request["jsonrpc"] != "2.0" || method.is_empty() || !valid_id {
        let error = rpc::error(
            rpc::INVALID_REQUEST,
            "This is not a request of JSON-RPC 2.0",
        );
        return reply(Value::Null, Err(error));
    }
    let result = run(view, following, &method, request["params"].take()).await;
    reply(id?, result)
}

fn read<T: DeserializeOwned>(params: Value) -> Result<T, Value> {
    let read = serde_json::from_value(params);
    read.map_err(|error| rpc::error(rpc::INVALID_PARAMS, &error.to_string()))
}

async fn run(
    view: &dyn View,
    following: &mut Following,
    method: &str,
    params: Value,
) -> Result<Value, Value> {
    let failed = |error: ApiError| rpc::failure(&error);
    match method {
        "get_state" => view.state().await.map(|state| json!(state)).map_err(failed),
        "get_records" => {
            let records = view.records(read(params)?).await;
            records.map(Value::Array).map_err(failed)
        }
        "subscribe" => {
            let request: SubscribeRequest = read(params)?;
            following.start(view, &request.bus).map_err(failed)
        }
        "unsubscribe" => {
            let number = params["subscription"].as_u64();
            let number = number.and_then(|number| u32::try_from(number).ok());
            let task = number.and_then(|number| following.each.remove(&number));
            if let Some(task) = &task {
                task.abort();
            }
            Ok(task.is_some().into())
        }
        _ => {
            let message = "There is no such method. Remote access is only to look";
            Err(rpc::error(rpc::METHOD_NOT_FOUND, message))
        }
    }
}

impl Following {
    fn start(&mut self, view: &dyn View, bus: &str) -> Result<Value, ApiError> {
        if self.each.len() >= MAX_SUBSCRIPTIONS {
            let message = format!("Only {MAX_SUBSCRIPTIONS} buses can be followed");
            let action = "Stop following another one.";
            return Err(ApiError::new(ErrorCode::Busy, message, action).on_bus(bus));
        }
        let failed = |error: &io::Error| {
            let message = format!("The bus cannot be followed: {error}");
            let action = "Stop following another one, or try again.";
            ApiError::new(ErrorCode::Internal, message, action).on_bus(bus)
        };
        let followed = view.follow(bus).map_err(|error| failed(&error))?;
        let followed = followed.ok_or_else(|| {
            let message = "Nobody is listening to this bus";
            let action = "Ask the technician to start listening.";
            ApiError::new(ErrorCode::Unsupported, message, action).on_bus(bus)
        })?;
        let socket = receiver(followed.socket).map_err(|error| failed(&error))?;
        self.last += 1;
        let number = self.last;
        let packets = self.packets.clone();
        let task = self.tasks.spawn(async move {
            let _ = pass(number, &socket, &packets).await;
            number
        });
        self.each.insert(number, task);
        Ok(json!(Subscribed {
            subscription: number,
            capture: followed.capture,
            sequence: followed.sequence,
        }))
    }
}

/// It is `SOCK_SEQPACKET`, which works like datagrams except that the end is known.
fn receiver(socket: OwnedFd) -> io::Result<UnixDatagram> {
    let socket = StdDatagram::from(socket);
    socket.set_nonblocking(true)?;
    UnixDatagram::from_std(socket)
}

/// Passes on the packets of a capture until it ends.
async fn pass(
    number: u32,
    socket: &UnixDatagram,
    packets: &mpsc::Sender<Vec<u8>>,
) -> io::Result<()> {
    let mut buffer = vec![0; MAX_PACKET];
    loop {
        let length = socket.recv(&mut buffer).await?;
        if length == 0 {
            return Ok(());
        }
        let mut packet = Vec::with_capacity(4 + length);
        packet.extend(number.to_le_bytes());
        packet.extend(&buffer[..length]);
        if packets.send(packet).await.is_err() {
            return Ok(());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(address: &str, prefix: u8, tunnel: bool) -> Place {
        Place {
            interface: "wlan0".into(),
            address: address.parse().expect("valid"),
            prefix,
            tunnel,
        }
    }

    #[test]
    fn only_the_network_of_the_interface_is_admitted() {
        let home = place("192.168.1.5", 24, false);
        let admits = |place: &Place, other: &str| place.admits(other.parse().expect("valid"));
        assert!(admits(&home, "192.168.1.200"));
        assert!(admits(&home, "::ffff:192.168.1.200"));
        for other in ["192.168.2.5", "8.8.8.8", "10.0.0.1", "fd00::1"] {
            assert!(!admits(&home, other), "{other}");
        }
        let v6 = place("fd00:1::5", 64, false);
        assert!(admits(&v6, "fd00:1::9"));
        assert!(!admits(&v6, "fd00:2::9"));
        assert!(!admits(&v6, "192.168.1.5"));
        // One address is a network only for a tunnel.
        assert!(!admits(&place("10.0.0.2", 32, false), "10.0.0.3"));
        assert!(admits(&place("100.64.0.2", 32, true), "100.80.1.1"));
        assert!(!admits(&place("10.8.0.2", 24, true), "10.9.0.1"));
    }

    /// Shows a computer without equipment.
    struct Nothing;

    impl View for Nothing {
        fn state(&self) -> BoxFuture<'_, Result<RemoteState, ApiError>> {
            Box::pin(async {
                Ok(RemoteState {
                    version: interpres_client::REMOTE_VERSION,
                    program_version: String::new(),
                    computer: "bench".into(),
                    bridges: Vec::new(),
                    status: Vec::new(),
                    session: None,
                    captures: Vec::new(),
                })
            })
        }

        fn records(&self, _: RecordsRequest) -> BoxFuture<'_, Result<Vec<Value>, ApiError>> {
            Box::pin(async { Ok(Vec::new()) })
        }

        fn follow(&self, _: &str) -> io::Result<Option<Followed>> {
            Ok(None)
        }
    }

    fn server(prefix: u8) -> (Server, Invitation) {
        let place = Place {
            interface: "lo".into(),
            ..place("127.0.0.1", prefix, false)
        };
        let server = Server::start(Arc::new(Nothing), place, 0, "", Arc::default());
        let server = server.expect("it starts");
        let code = server.invite(5).expect("there is one");
        (server, code.parse().expect("it is valid"))
    }

    #[tokio::test]
    async fn an_address_of_another_network_is_refused_with_a_valid_code() {
        // Only 127.0.0.0 and 127.0.0.1 are of this network.
        let (server, code) = server(31);
        let outside = tokio::net::TcpSocket::new_v4().expect("a socket");
        let address = "127.0.0.2:0".parse().expect("valid");
        outside.bind(address).expect("it is of this computer");
        let stream = outside.connect(code.address).await.expect("it connects");
        // It is closed before any TLS.
        timeout(GREETING, stream.readable())
            .await
            .expect("soon")
            .expect("closed");
        let read = stream.try_read(&mut [0; 16]);
        assert!(matches!(read, Ok(0) | Err(_)), "{read:?}");
        assert_eq!(server.state().refused, 1);
        assert!(server.state().guests[0].address.is_empty());
        let inside = interpres_client::Remote::connect(&code).await;
        assert_eq!(
            inside.expect("it is valid").status().state.computer,
            "bench"
        );
    }

    #[tokio::test]
    async fn an_expired_code_closes_its_connection_and_does_not_return() {
        let (server, code) = server(8);
        let mut remote = interpres_client::Remote::connect(&code)
            .await
            .expect("valid");
        lock(&server.shared.codes).valid[0].expires = uptime();
        let ended = async {
            loop {
                if let interpres_client::RemoteLink::Ended(error) = remote.status().link {
                    break error;
                }
                remote.changed().await;
            }
        };
        let error = timeout(GREETING, ended).await.expect("soon");
        assert_eq!(error.code, ErrorCode::PermissionDenied);
        assert!(server.state().guests.is_empty());
    }

    #[tokio::test]
    async fn an_address_that_guesses_is_not_listened_to() {
        let (server, code) = server(8);
        let guess = Invitation {
            token: [1; 32],
            ..code.clone()
        };
        for _ in 0..MAX_WRONG {
            let error = interpres_client::Remote::connect(&guess).await.err();
            assert_eq!(error.map(|e| e.code), Some(ErrorCode::PermissionDenied));
        }
        let error = interpres_client::Remote::connect(&code).await.err();
        assert_eq!(error.map(|e| e.code), Some(ErrorCode::Disconnected));
        // After a minute it can try again.
        for (_, since) in lock(&server.shared.codes).wrong.values_mut() {
            *since = since.checked_sub(MINUTE).expect("it started long ago");
        }
        assert!(interpres_client::Remote::connect(&code).await.is_ok());
    }
}
