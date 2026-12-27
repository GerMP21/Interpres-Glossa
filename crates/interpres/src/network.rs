// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! UDP and TCP messages with the devices that the user chooses. It opens only the port
//! or the connection that was asked for, and sends only with a permit.

use std::{
    collections::BTreeMap,
    io::{self, IoSliceMut, Read as _, Write as _},
    net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream, UdpSocket},
    os::fd::AsRawFd as _,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use interpres_client::{ApiError, ErrorCode, NetworkEvent, NetworkPort, NetworkRecord};
use interpres_common::session::{Outcome, Request, Status, hex};
use nix::sys::socket::{
    ControlMessageOwned, MsgFlags, SockaddrStorage, recvmsg, setsockopt,
    sockopt::{RcvBuf, ReceiveTimestampns, RxqOvfl},
};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use serde_json::{Value as Json, json};

use crate::{
    authorization::WritePermit,
    live::{Batch, Feed, Item, Store},
    losses::Losses,
    operations::{Operator, Recorded},
    uart::now_ns,
};

const TICK: Duration = Duration::from_millis(100);
const CONNECT: Duration = Duration::from_secs(10);
const SEND: Duration = Duration::from_secs(5);
/// Room for bursts, up to what the system permits.
const RECEIVE_BUFFER: usize = 1024 * 1024;
/// Datagrams or connections that are attended before looking at anything else.
const BURST: usize = 64;
/// Devices connected at the same time to a port.
const MAX_CONNECTIONS: usize = 16;
/// The largest thing that a datagram can carry.
pub const MAX_DATAGRAM: usize = 65_507;

/// What the user asked for.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    UdpListener,
    TcpListener,
    TcpClient,
}

impl Kind {
    fn operation(self) -> &'static str {
        match self {
            Self::UdpListener => "udp.listen",
            Self::TcpListener => "tcp.listen",
            Self::TcpClient => "tcp.connect",
        }
    }

    fn bus(self, address: SocketAddr) -> String {
        match self {
            Self::UdpListener => format!("network/udp/{address}"),
            Self::TcpListener => format!("network/tcp-listener/{address}"),
            Self::TcpClient => format!("network/tcp/{address}"),
        }
    }
}

/// How to send through something that is open.
#[derive(Clone)]
enum Sender {
    Udp(Arc<UdpSocket>),
    Tcp(Arc<TcpStream>),
    /// A listener only receives.
    None,
}

struct Open {
    client: String,
    label: String,
    sender: Sender,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What is open, for every client.
#[derive(Clone)]
pub struct Network {
    operator: Operator,
    open: Arc<Mutex<BTreeMap<String, Open>>>,
}

struct Opened {
    port: NetworkPort,
    source: Source,
    sender: Sender,
}

impl Recorded for Opened {
    fn details(&self) -> Json {
        json!({ "local": self.port.local, "exposed": self.port.exposed })
    }
}

struct Sent(usize);

impl Recorded for Sent {
    fn details(&self) -> Json {
        json!({ "sent": self.0 })
    }
}

fn request(bus: &str, label: &str, operation: &str) -> Request {
    Request {
        client: label.into(),
        bus: bus.into(),
        bridge: "network".into(),
        operation: operation.into(),
        ..Request::default()
    }
}

/// The addresses of this computer, with the interface of each one.
fn addresses() -> Vec<(String, IpAddr)> {
    let Ok(all) = nix::ifaddrs::getifaddrs() else {
        return Vec::new();
    };
    all.filter_map(|one| Some((one.interface_name, address_of(&one.address?)?.ip())))
        .collect()
}

fn address_of(storage: &SockaddrStorage) -> Option<SocketAddr> {
    let v4 = storage
        .as_sockaddr_in()
        .map(|v4| SocketAddr::V4((*v4).into()));
    v4.or_else(|| {
        let v6 = storage.as_sockaddr_in6()?;
        Some(SocketAddr::V6((*v6).into()))
    })
}

/// What the user wrote: nothing for every address, an address, or an interface.
fn listening_address(text: &str) -> Result<IpAddr, ApiError> {
    if text.is_empty() {
        return Ok(Ipv4Addr::UNSPECIFIED.into());
    }
    if let Ok(address) = text.parse() {
        return Ok(address);
    }
    let all = addresses();
    let mut of_interface = all.iter().filter(|(name, _)| name == text);
    let v4 = of_interface.clone().find(|(_, address)| address.is_ipv4());
    let found = v4.or_else(|| of_interface.next());
    found.map(|(_, address)| *address).ok_or_else(|| {
        ApiError::new(
            ErrorCode::Unsupported,
            format!("`{text}` is not an address or an interface of this computer"),
            "See them with `ip address`.",
        )
    })
}

/// Where a listener can be reached.
fn exposed(address: IpAddr) -> Vec<String> {
    if !address.is_unspecified() {
        return vec![address.to_string()];
    }
    addresses()
        .into_iter()
        .filter(|(_, found)| address.is_ipv6() || found.is_ipv4())
        .map(|(name, found)| format!("{found} ({name})"))
        .collect()
}

fn destination(text: &str) -> Result<SocketAddr, ApiError> {
    let address = text.parse::<SocketAddr>().ok();
    let valid = address.filter(|address| address.port() != 0 && !address.ip().is_unspecified());
    valid.ok_or_else(|| {
        ApiError::new(
            ErrorCode::Unsupported,
            format!("`{text}` is not an address with its port"),
            "Write it as `192.168.1.50:5005`, or `[fe80::1%2]:5005`.",
        )
    })
}

/// Explains an error of the system, which is always in the message.
pub(crate) fn explain(bus: &str, what: &str, port: u16, error: &io::Error) -> ApiError {
    let (code, action) = match error.kind() {
        io::ErrorKind::PermissionDenied if (1..1024).contains(&port) => {
            let other = if port >= 103 { port * 10 } else { port + 8000 };
            (
                ErrorCode::BusFailure,
                format!(
                    "Ports below 1024 need privileges that Interpres does not have. Use another \
                     one, such as {other}, and configure it in the device."
                ),
            )
        }
        io::ErrorKind::AddrInUse => (
            ErrorCode::Busy,
            "Another program uses that port. Close it, or use another port.".into(),
        ),
        io::ErrorKind::AddrNotAvailable => (
            ErrorCode::Unsupported,
            "This computer does not have that address. See them with `ip address`.".into(),
        ),
        io::ErrorKind::ConnectionRefused => (
            ErrorCode::BusFailure,
            "The device answered that nothing listens on that port. Check its number.".into(),
        ),
        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => (
            ErrorCode::Timeout,
            "No response was observed. Check the address, the network and any firewall.".into(),
        ),
        io::ErrorKind::BrokenPipe
        | io::ErrorKind::ConnectionReset
        | io::ErrorKind::ConnectionAborted
        | io::ErrorKind::NotConnected => (
            ErrorCode::Disconnected,
            "The other end closed the connection. Connect again.".into(),
        ),
        _ => (
            ErrorCode::BusFailure,
            "Check that this computer is in the same network as the device.".into(),
        ),
    };
    let mut result = ApiError::new(code, format!("{what}: {error}"), action).on_bus(bus);
    result.errno = error.raw_os_error();
    result
}

impl Network {
    #[must_use]
    pub fn new(operator: Operator) -> Self {
        Self {
            operator,
            open: Arc::default(),
        }
    }

    /// Opens a port or a connection. Returns what to capture and where to record it.
    ///
    /// # Errors
    ///
    /// Fails if the address is not valid, the system refuses or it cannot be recorded.
    pub async fn open(
        &self,
        client: &str,
        label: &str,
        kind: Kind,
        address: &str,
        port: u16,
    ) -> Result<(NetworkPort, Source, Recording), ApiError> {
        let address = match kind {
            Kind::TcpClient => destination(address)?,
            _ => SocketAddr::new(listening_address(address)?, port),
        };
        let bus = kind.bus(address);
        let mut request = request(&bus, label, kind.operation());
        request.parameters = json!({ "address": address.to_string() });
        let open = async {
            let opened = tokio::task::spawn_blocking(move || open(kind, address)).await;
            let opened = opened.unwrap_or_else(|error| Err(io::Error::other(error)));
            let what = match kind {
                Kind::TcpClient => format!("The connection to {address} was not opened"),
                _ => format!("The port {port} was not opened"),
            };
            opened.map_err(|error| explain(&bus, &what, address.port(), &error))
        };
        let opened = self.operator.ask(request.clone(), open).await?;
        // With port 0 the system chose another one.
        let bus = opened.port.bus.clone();
        request.bus.clone_from(&bus);
        let session = self.operator.session(&bus).await?;
        lock(&self.open).insert(
            bus,
            Open {
                client: client.into(),
                label: label.into(),
                sender: opened.sender,
            },
        );
        let recording = Recording {
            operator: self.operator.clone(),
            request,
            session,
            received: 0,
        };
        Ok((opened.port, opened.source, recording))
    }

    fn of<T>(&self, client: &str, bus: &str, read: impl FnOnce(&Open) -> T) -> Result<T, ApiError> {
        let open = lock(&self.open);
        let found = open.get(bus).filter(|open| open.client == client);
        found.map(read).ok_or_else(|| {
            let message = "This client did not open it, or it is closed";
            let action = "Open the port or the connection first.";
            ApiError::new(ErrorCode::NotAcquired, message, action).on_bus(bus)
        })
    }

    /// Checks what will be sent, before the user is asked for permission. Returns the
    /// name of the client.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be sent.
    pub fn check_send(
        &self,
        client: &str,
        bus: &str,
        to: &str,
        length: usize,
    ) -> Result<String, ApiError> {
        let (label, sender) = self.of(client, bus, |o| (o.label.clone(), o.sender.clone()))?;
        let wrong = |message: &str, action: &str| {
            Err(ApiError::new(ErrorCode::Unsupported, message, action).on_bus(bus))
        };
        match sender {
            Sender::None => wrong(
                "A TCP listener only receives",
                "To send, connect to the device.",
            ),
            Sender::Tcp(_) if !to.is_empty() => wrong(
                "A connection already has its destination",
                "Leave the destination empty.",
            ),
            Sender::Tcp(_) if length == 0 => wrong("There is nothing to send", "Write some data."),
            Sender::Udp(_) if length > MAX_DATAGRAM => wrong(
                "It does not fit in a datagram",
                "Send up to 65507 bytes each time.",
            ),
            Sender::Udp(_) => destination(to).map(|_| label),
            Sender::Tcp(_) => Ok(label),
        }
    }

    /// Sends once, to the destination that the user wrote and no other. What it returns
    /// was given to the system: neither protocol says here whether it arrived.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be recorded, in which case nothing is sent, or if the system
    /// refuses.
    pub async fn send(
        &self,
        permit: WritePermit,
        client: &str,
        bus: &str,
        to: &str,
        data: Vec<u8>,
    ) -> Result<usize, ApiError> {
        let label = self.check_send(client, bus, to, data.len())?;
        let sender = self.of(client, bus, |open| open.sender.clone())?;
        let mut request = request(bus, &label, "net.send");
        request.written = hex(&data);
        request.parameters = json!({ "to": to });
        let (bus, to) = (bus.to_owned(), to.to_owned());
        let send = async move |permit: WritePermit| {
            let destination = match &sender {
                Sender::Udp(_) => Some(destination(&to)?),
                _ => None,
            };
            let send = move || transmit(&permit, &sender, destination, &data);
            let sent = tokio::task::spawn_blocking(send).await;
            let sent = sent.unwrap_or_else(|error| Err((0, io::Error::other(error))));
            sent.map(Sent).map_err(|(given, error)| {
                let what = if given == 0 {
                    "It was not sent".into()
                } else {
                    format!("Only {given} bytes were given to the system")
                };
                explain(&bus, &what, 0, &error)
            })
        };
        let sent = self.operator.change(permit, request, send).await?;
        Ok(sent.0)
    }

    /// Forgets what a client opened. Its capture must be stopped then, which closes it.
    ///
    /// # Errors
    ///
    /// Fails if it is not of the client.
    pub fn close(&self, client: &str, bus: &str) -> Result<(), ApiError> {
        self.of(client, bus, |_| ())?;
        lock(&self.open).remove(bus);
        Ok(())
    }

    /// Everything that a client opened.
    #[must_use]
    pub fn of_client(&self, client: &str) -> Vec<String> {
        let open = lock(&self.open);
        let open = open.iter().filter(|(_, open)| open.client == client);
        open.map(|(bus, _)| bus.clone()).collect()
    }

    /// Every client with something open.
    #[must_use]
    pub fn clients(&self) -> Vec<String> {
        lock(&self.open)
            .values()
            .map(|o| o.client.clone())
            .collect()
    }
}

/// Gives the data to the system. An error says how many bytes it took before.
fn transmit(
    _permit: &WritePermit,
    sender: &Sender,
    destination: Option<SocketAddr>,
    data: &[u8],
) -> Result<usize, (usize, io::Error)> {
    match (sender, destination) {
        (Sender::Udp(socket), Some(destination)) => {
            let sent = socket.send_to(data, destination);
            sent.map_err(|error| (0, error))
        }
        (Sender::Tcp(stream), _) => {
            let mut given = 0;
            while given < data.len() {
                match (&**stream).write(&data[given..]) {
                    Ok(0) => return Err((given, io::ErrorKind::BrokenPipe.into())),
                    Ok(count) => given += count,
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                    Err(error) => return Err((given, error)),
                }
            }
            Ok(given)
        }
        _ => Err((0, io::ErrorKind::Unsupported.into())),
    }
}

fn open(kind: Kind, address: SocketAddr) -> io::Result<Opened> {
    let (source, sender, local) = match kind {
        Kind::UdpListener => {
            let socket = UdpSocket::bind(address)?;
            // Many devices are looked for by broadcast. It needs an explicit address.
            socket.set_broadcast(true)?;
            socket.set_write_timeout(Some(SEND))?;
            // They improve what is known, and the system can refuse them.
            let _ = setsockopt(&socket, RcvBuf, &RECEIVE_BUFFER);
            let _ = setsockopt(&socket, RxqOvfl, &1);
            let _ = setsockopt(&socket, ReceiveTimestampns, &true);
            let (local, socket) = (socket.local_addr()?, Arc::new(socket));
            let source = Source::Udp {
                socket: Arc::clone(&socket),
                losses: Losses::default(),
            };
            (source, Sender::Udp(socket), local)
        }
        Kind::TcpListener => {
            let listener = TcpListener::bind(address)?;
            listener.set_nonblocking(true)?;
            let local = listener.local_addr()?;
            let source = Source::Listener {
                listener,
                connections: Vec::new(),
            };
            (source, Sender::None, local)
        }
        Kind::TcpClient => {
            let stream = TcpStream::connect_timeout(&address, CONNECT)?;
            stream.set_write_timeout(Some(SEND))?;
            stream.set_nodelay(true)?;
            let (local, stream) = (stream.local_addr()?, Arc::new(stream));
            let source = Source::Client {
                stream: Arc::clone(&stream),
                remote: address,
                state: ClientState::New,
            };
            (source, Sender::Tcp(stream), local)
        }
    };
    let (bus, exposed) = match kind {
        Kind::TcpClient => (kind.bus(address), Vec::new()),
        _ => (kind.bus(local), exposed(local.ip())),
    };
    let port = NetworkPort {
        bus,
        local: local.to_string(),
        exposed,
    };
    Ok(Opened {
        port,
        source,
        sender,
    })
}

/// How a connection of ours is.
pub enum ClientState {
    New,
    Open,
    Ended(io::Error),
}

/// Where the messages come from. Dropping it closes the port.
pub enum Source {
    Udp {
        socket: Arc<UdpSocket>,
        losses: Losses,
    },
    Listener {
        listener: TcpListener,
        connections: Vec<(TcpStream, SocketAddr)>,
    },
    Client {
        stream: Arc<TcpStream>,
        remote: SocketAddr,
        state: ClientState,
    },
}

impl Drop for Source {
    /// A send that is waiting has its own reference, and must not keep it open.
    fn drop(&mut self) {
        if let Self::Client { stream, .. } = self {
            let _ = stream.shutdown(Shutdown::Both);
        }
    }
}

fn item(event: NetworkEvent, source: SocketAddr, data: &[u8], time_ns: u64) -> Item {
    let record = NetworkRecord {
        event,
        source: source.to_string(),
        data: data.into(),
    };
    Item {
        time_ns,
        data: record.encode(),
    }
}

/// Waits until one of them has something.
fn wait(ready: &mut [PollFd<'_>]) -> io::Result<bool> {
    let time = Timespec {
        tv_sec: 0,
        tv_nsec: TICK.as_nanos() as _,
    };
    match poll(ready, Some(&time)) {
        Ok(count) => Ok(count > 0),
        Err(rustix::io::Errno::INTR) => Ok(false),
        Err(error) => Err(error.into()),
    }
}

/// Its size, its source, its time and how many the kernel has discarded.
type Datagram = (usize, SocketAddr, u64, Option<u32>);

fn datagram(socket: &UdpSocket, buffer: &mut [u8]) -> io::Result<Option<Datagram>> {
    let mut control = nix::cmsg_space!(nix::sys::time::TimeSpec, u32);
    let mut buffers = [IoSliceMut::new(buffer)];
    let message = recvmsg::<SockaddrStorage>(
        socket.as_raw_fd(),
        &mut buffers,
        Some(&mut control),
        MsgFlags::MSG_DONTWAIT,
    );
    let message = match message {
        Ok(message) => message,
        Err(nix::errno::Errno::EAGAIN | nix::errno::Errno::EINTR) => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let (mut time, mut discarded) = (None, None);
    for part in message.cmsgs()? {
        match part {
            ControlMessageOwned::ScmTimestampns(at) => {
                let whole = u64::try_from(at.tv_sec()).ok();
                let whole = whole.and_then(|seconds| seconds.checked_mul(1_000_000_000));
                let rest = u64::try_from(at.tv_nsec()).ok();
                time = whole.zip(rest).map(|(whole, rest)| whole + rest);
            }
            ControlMessageOwned::RxqOvfl(total) => discarded = Some(total),
            _ => {}
        }
    }
    let source = message.address.as_ref().and_then(address_of);
    let source = source.ok_or_else(|| io::Error::other("a datagram without a source"))?;
    let time = time.unwrap_or_else(now_ns);
    Ok(Some((message.bytes, source, time, discarded)))
}

fn read_udp(socket: &UdpSocket, losses: &mut Losses) -> io::Result<Batch> {
    let mut batch = Batch::default();
    if !wait(&mut [PollFd::new(socket, PollFlags::IN)])? {
        losses.ask(socket)?;
        batch.lost = losses.take();
        return Ok(batch);
    }
    let mut buffer = vec![0; MAX_DATAGRAM + 1];
    while batch.items.len() < BURST {
        let Some((length, source, time, discarded)) = datagram(socket, &mut buffer)? else {
            losses.ask(socket)?;
            break;
        };
        if let Some(discarded) = discarded {
            losses.see(discarded);
        }
        let data = &buffer[..length];
        batch
            .items
            .push(item(NetworkEvent::Data, source, data, time));
    }
    batch.lost = losses.take();
    Ok(batch)
}

/// Reads a block of a connection. Nothing if there is none yet.
fn block(mut stream: &TcpStream, source: SocketAddr) -> Option<Result<Item, (Item, io::Error)>> {
    // The socket can block, but this is only called when it has something.
    let mut buffer = vec![0; 16 * 1024];
    match stream.read(&mut buffer) {
        Ok(0) => {
            let error = io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "the other end closed the connection",
            );
            let closed = item(NetworkEvent::Closed, source, &[], now_ns());
            Some(Err((closed, error)))
        }
        Ok(count) => {
            let data = &buffer[..count];
            Some(Ok(item(NetworkEvent::Data, source, data, now_ns())))
        }
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
            ) =>
        {
            None
        }
        Err(error) => {
            let text = error.to_string();
            let failed = item(NetworkEvent::Failed, source, text.as_bytes(), now_ns());
            Some(Err((failed, error)))
        }
    }
}

fn read_listener(
    listener: &TcpListener,
    connections: &mut Vec<(TcpStream, SocketAddr)>,
) -> io::Result<Batch> {
    let mut batch = Batch::default();
    let ready: Vec<bool> = {
        let mut ready = vec![PollFd::new(listener, PollFlags::IN)];
        let streams = connections.iter();
        ready.extend(streams.map(|(stream, _)| PollFd::new(stream, PollFlags::IN)));
        if !wait(&mut ready)? {
            return Ok(batch);
        }
        ready.iter().map(|one| !one.revents().is_empty()).collect()
    };
    let mut index = 0;
    connections.retain(|(stream, source)| {
        index += 1;
        if !ready[index] {
            return true;
        }
        match block(stream, *source) {
            None => true,
            Some(Ok(item)) => {
                batch.items.push(item);
                true
            }
            Some(Err((item, _))) => {
                batch.items.push(item);
                false
            }
        }
    });
    if ready[0] {
        match listener.accept() {
            Ok((stream, source)) if connections.len() < MAX_CONNECTIONS => {
                stream.set_nonblocking(true)?;
                let opened = item(NetworkEvent::Opened, source, &[], now_ns());
                batch.items.push(opened);
                connections.push((stream, source));
            }
            // Dropping it closes it.
            Ok((_, source)) => {
                let why = b"refused by Interpres: there are 16 connections already";
                let refused = item(NetworkEvent::Failed, source, why, now_ns());
                batch.items.push(refused);
            }
            // It left before it was attended.
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock
                        | io::ErrorKind::ConnectionAborted
                        | io::ErrorKind::Interrupted
                ) => {}
            Err(error) => return Err(error),
        }
    }
    Ok(batch)
}

impl Feed for Source {
    fn read(&mut self) -> io::Result<Batch> {
        match self {
            Self::Udp { socket, losses } => read_udp(socket, losses),
            Self::Listener {
                listener,
                connections,
            } => read_listener(listener, connections),
            Self::Client {
                stream,
                remote,
                state,
            } => {
                let one = |item| Batch {
                    items: vec![item],
                    ..Batch::default()
                };
                match std::mem::replace(state, ClientState::Open) {
                    ClientState::New => {
                        let opened = item(NetworkEvent::Opened, *remote, &[], now_ns());
                        return Ok(one(opened));
                    }
                    ClientState::Ended(error) => return Err(error),
                    ClientState::Open => {}
                }
                if !wait(&mut [PollFd::new(&**stream, PollFlags::IN)])? {
                    return Ok(Batch::default());
                }
                Ok(match block(stream, *remote) {
                    None => Batch::default(),
                    Some(Ok(item)) => one(item),
                    // First it is shown, and then the capture ends.
                    Some(Err((item, error))) => {
                        *state = ClientState::Ended(error);
                        one(item)
                    }
                })
            }
        }
    }
}

/// Records what arrives through a port or a connection.
pub struct Recording {
    operator: Operator,
    /// Repeated in every session that it reaches.
    request: Request,
    session: String,
    received: u64,
}

fn done(details: Json) -> Outcome {
    Outcome {
        result: Status::Ok,
        read: String::new(),
        details,
        error: None,
        duration_us: None,
    }
}

fn event(opened: &Request, record: &NetworkRecord) -> (Request, Outcome) {
    let operation = match record.event {
        NetworkEvent::Opened => "tcp.opened",
        _ => "tcp.closed",
    };
    let mut request = opened.clone();
    request.operation = operation.into();
    request.parameters = json!({ "from": record.source });
    let outcome = if record.event == NetworkEvent::Failed {
        let message = String::from_utf8_lossy(&record.data).into_owned();
        let error = ApiError::new(ErrorCode::Disconnected, message, "");
        Outcome {
            result: Status::Error,
            error: Some((&error).into()),
            ..done(Json::Null)
        }
    } else {
        done(Json::Null)
    };
    (request, outcome)
}

impl Store for Recording {
    fn store(&mut self, batch: &Batch, dropped: u64) -> io::Result<()> {
        let bus = self.request.bus.clone();
        self.operator.recorder_now(|recorder| {
            // The user can close a session while the port is open.
            let session = recorder.prepare()?.to_owned();
            if session != self.session {
                recorder.operation(self.request.clone(), done(Json::Null))?;
                self.session = session;
            }
            if dropped > 0 {
                recorder.loss(Some(&bus), "disk_too_slow", Some(dropped))?;
            }
            for item in &batch.items {
                let record = NetworkRecord::decode(&item.data)
                    .ok_or_else(|| io::Error::other("a message of the daemon is not valid"))?;
                if record.event == NetworkEvent::Data {
                    let source = Some(record.source.as_str());
                    recorder.message(&bus, source, item.time_ns, &record.data)?;
                    self.received += record.data.len() as u64;
                } else {
                    let (request, outcome) = event(&self.request, &record);
                    recorder.operation(request, outcome)?;
                }
            }
            if batch.lost > 0 {
                recorder.loss(Some(&bus), "kernel_queue_full", Some(batch.lost))?;
            }
            Ok(())
        })
    }

    fn end(&mut self, reason: &str) -> io::Result<()> {
        let request = Request {
            operation: "net.close".into(),
            ..self.request.clone()
        };
        let details = json!({ "reason": reason, "received_bytes": self.received });
        self.operator
            .recorder_now(|recorder| recorder.operation(request, done(details)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The kernel only tells it next to a later datagram, and here none comes.
    #[test]
    fn a_loss_before_a_silence_is_counted() {
        const SENT: usize = 500;
        let socket = UdpSocket::bind("127.0.0.1:0").expect("it opens");
        setsockopt(&socket, RcvBuf, &4096).expect("it is accepted");
        setsockopt(&socket, RxqOvfl, &1).expect("it is accepted");
        let sender = UdpSocket::bind("127.0.0.1:0").expect("it opens");
        let address = socket.local_addr().expect("it has one");
        for _ in 0..SENT {
            sender.send_to(&[0; 100], address).expect("it is sent");
        }
        let (mut arrived, mut lost) = (0, 0);
        let mut losses = Losses::default();
        for _ in 0..10 {
            let batch = read_udp(&socket, &mut losses).expect("it works");
            arrived += batch.items.len();
            lost += batch.lost;
        }
        assert!(arrived < SENT, "nothing was lost");
        assert_eq!(arrived as u64 + lost, SENT as u64);
    }

    #[test]
    fn a_port_without_privileges_is_suggested() {
        let error = io::Error::from_raw_os_error(13);
        for (port, other) in [(502, "5020"), (80, "8080"), (102, "8102"), (1023, "10230")] {
            let error = explain("network/udp", "It was not opened", port, &error);
            assert!(error.message.contains("Permission denied"), "{error}");
            assert!(error.action.contains(other), "{error}");
            assert_eq!(error.errno, Some(13));
        }
        // The same error in another port has another reason.
        let error = explain("network/udp", "It was not opened", 5020, &error);
        assert!(!error.action.contains("1024"));
    }

    #[test]
    fn a_destination_is_a_whole_address() {
        assert!(destination("192.168.1.50:5005").is_ok());
        assert!(destination("[fe80::1%2]:5005").is_ok());
        assert!(destination("255.255.255.255:5005").is_ok());
        for wrong in [
            "",
            "192.168.1.50",
            "0.0.0.0:5005",
            "10.0.0.1:0",
            "esp32.local:80",
        ] {
            assert!(destination(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_listener_says_where_it_can_be_reached() {
        assert_eq!(
            listening_address("lo").expect("it exists"),
            Ipv4Addr::LOCALHOST
        );
        assert!(listening_address("nothing9").is_err());
        assert_eq!(exposed(Ipv4Addr::LOCALHOST.into()), ["127.0.0.1"]);
        let all = exposed(Ipv4Addr::UNSPECIFIED.into());
        assert!(all.contains(&"127.0.0.1 (lo)".into()), "{all:?}");
    }
}
