// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Reads from one Modbus device over the network. A connection belongs to one client,
//! address and unit that the user confirmed, and carries nothing but requests to read.
//! After any failure it is closed, and nothing is asked again.

use std::{
    collections::{BTreeMap, HashMap},
    io,
    net::SocketAddr,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use interpres_client::{ApiError, ErrorCode, ModbusDevice};
use interpres_common::session::{Request, hex};
use interpres_decoders::modbus::{Data, Event, TcpMessage, TcpRequest, exception_name, take_tcp};
use serde_json::{Value as Json, json};
use tokio::{
    io::{AsyncReadExt as _, AsyncWriteExt as _},
    net::{TcpStream, lookup_host},
    sync::Notify,
    time::{Instant, sleep_until, timeout, timeout_at},
};

use crate::{
    authorization::{RequestPermission, WritePermit},
    network,
    operations::{Operator, Recorded},
};

/// The usual port of Modbus.
const PORT: u16 = 502;
const CONNECT: Duration = Duration::from_secs(5);
const SEND: Duration = Duration::from_secs(1);
/// Rest between two requests.
const REST: Duration = Duration::from_millis(100);
/// Shortest time between two equal requests.
const REPEAT: Duration = Duration::from_secs(1);
/// A client that counts the time by itself can come this early, and then it waits.
const EARLY: Duration = Duration::from_millis(100);

/// What a device answered.
#[derive(Debug)]
pub struct Answer {
    bytes: Vec<u8>,
    pub data: Data,
    /// Messages for another question.
    discarded: u32,
}

impl Recorded for Answer {
    fn read(&self) -> &[u8] {
        &self.bytes
    }

    fn details(&self) -> Json {
        json!({ "discarded": self.discarded })
    }
}

struct Link {
    stream: TcpStream,
    arrived: Vec<u8>,
    transaction: u16,
    /// When the last one was answered.
    rested: Option<Instant>,
    /// When each request was sent the last time.
    sent: HashMap<(u8, u16, u16), Instant>,
}

/// Why a request has no values.
enum Failure {
    /// The device refused, and the connection is still good.
    Refused(ApiError),
    /// What comes later could belong to anything.
    Broken(ApiError),
}

struct Open {
    client: String,
    label: String,
    unit: u8,
    /// Missing while the user is asked.
    permission: Option<Arc<RequestPermission>>,
    link: Arc<tokio::sync::Mutex<Option<Link>>>,
    /// Ends a request that waits.
    closed: Arc<Notify>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn error(code: ErrorCode, message: impl Into<String>, action: &str) -> ApiError {
    ApiError::new(code, message, action)
}

/// The devices of every client.
#[derive(Clone)]
pub struct Devices {
    operator: Operator,
    open: Arc<Mutex<BTreeMap<String, Open>>>,
}

/// A device that nobody else can take meanwhile. It is free again unless it opens.
pub struct Reservation {
    devices: Devices,
    pub device: ModbusDevice,
    address: SocketAddr,
    opened: bool,
}

impl Drop for Reservation {
    fn drop(&mut self) {
        if !self.opened {
            self.devices.remove(&self.device.bus);
        }
    }
}

/// Finds the address that the user wrote. A name can have several, and only the first
/// one is used.
///
/// # Errors
///
/// Fails if it is not an address, or if nobody knows the name.
pub async fn resolve(text: &str) -> Result<SocketAddr, ApiError> {
    let wrong = |reason: &str| {
        error(
            ErrorCode::Unsupported,
            format!("`{text}` cannot be used: {reason}"),
            "Write the address of one device, such as `192.168.1.50` or `192.168.1.50:502`.",
        )
    };
    let literal = text.parse::<SocketAddr>().ok();
    let literal = literal.or_else(|| Some(SocketAddr::new(text.parse().ok()?, PORT)));
    let address = if let Some(address) = literal {
        address
    } else {
        let name = if text.contains(':') {
            text.to_owned()
        } else {
            format!("{text}:{PORT}")
        };
        let found = timeout(CONNECT, lookup_host(name)).await;
        let found = found.map_err(|_| wrong("nobody answered who has that name"))?;
        let mut found = found.map_err(|error| wrong(&error.to_string()))?;
        found
            .next()
            .ok_or_else(|| wrong("the name has no address"))?
    };
    let ip = address.ip();
    let everybody = matches!(ip, std::net::IpAddr::V4(v4) if v4.is_broadcast());
    if address.port() == 0 || ip.is_unspecified() || ip.is_multicast() || everybody {
        return Err(wrong("it is not the address of one device"));
    }
    Ok(address)
}

impl Devices {
    #[must_use]
    pub fn new(operator: Operator) -> Self {
        Self {
            operator,
            open: Arc::default(),
        }
    }

    /// Keeps a device for a client, before the user is asked. Nothing is connected.
    ///
    /// # Errors
    ///
    /// Fails if somebody already reads from it.
    pub fn reserve(
        &self,
        client: &str,
        label: &str,
        address: SocketAddr,
        unit: u8,
    ) -> Result<Reservation, ApiError> {
        let bus = format!("network/modbus/{address}");
        let mut open = lock(&self.open);
        if let Some(other) = open.get(&bus) {
            let message = format!("{} already reads from this device", other.label);
            let action = "Close that one first. Many devices accept only a few connections.";
            return Err(error(ErrorCode::Busy, message, action).on_bus(bus));
        }
        open.insert(
            bus.clone(),
            Open {
                client: client.into(),
                label: label.into(),
                unit,
                permission: None,
                link: Arc::default(),
                closed: Arc::default(),
            },
        );
        Ok(Reservation {
            devices: self.clone(),
            device: ModbusDevice {
                bus,
                address: address.to_string(),
                unit,
            },
            address,
            opened: false,
        })
    }

    fn request(&self, bus: &str, label: &str, unit: u8, operation: &str) -> Request {
        Request {
            client: label.into(),
            bus: bus.into(),
            bridge: "network".into(),
            operation: operation.into(),
            address: Some(unit.into()),
            ..Request::default()
        }
    }

    fn remove(&self, bus: &str) {
        if let Some(open) = lock(&self.open).remove(bus) {
            open.closed.notify_one();
        }
    }

    /// Asks once, and closes the connection if anything fails. Nothing is repeated.
    ///
    /// # Errors
    ///
    /// Fails without sending if the client did not open the device, if the user did not
    /// confirm that unit, if it comes too early or if it cannot be recorded. It also
    /// fails without a valid answer.
    pub async fn read(
        &self,
        client: &str,
        bus: &str,
        request: TcpRequest,
        wait: Duration,
    ) -> Result<Answer, ApiError> {
        let (label, permission, link, closed) = {
            let open = lock(&self.open);
            let own = open.get(bus).filter(|open| open.client == client);
            let own = own.and_then(|own| Some((own, own.permission.clone()?)));
            let (own, permission) = own.ok_or_else(|| {
                let message = "This client did not open the device, or it is closed";
                let action = "Connect again, which asks for confirmation.";
                error(ErrorCode::NotAcquired, message, action).on_bus(bus)
            })?;
            if own.unit != request.unit() {
                let message = format!("Only the unit {} was confirmed", own.unit);
                let action = "Close it and connect again with the other unit.";
                return Err(error(ErrorCode::PermissionDenied, message, action).on_bus(bus));
            }
            (
                own.label.clone(),
                permission,
                Arc::clone(&own.link),
                Arc::clone(&own.closed),
            )
        };
        // One at a time.
        let mut link = link.lock().await;
        let Some(own) = link.as_mut() else {
            return Err(closed_by_us(bus));
        };
        let asked = request.request();
        let key = (asked.function().code(), asked.start(), asked.count());
        let now = Instant::now();
        own.sent.retain(|_, sent| now - *sent < REPEAT);
        let again = own.sent.get(&key).map(|sent| *sent + REPEAT);
        if again.is_some_and(|time| time > now + EARLY) {
            let message = "The same registers were read less than 1 second ago";
            let action = "The shortest interval between two readings is 1 second.";
            return Err(error(ErrorCode::Unsupported, message, action).on_bus(bus));
        }
        let rested = own.rested.map(|time| time + REST);
        if let Some(time) = rested.max(again) {
            sleep_until(time).await;
        }
        own.transaction = own.transaction.wrapping_add(1);
        let transaction = own.transaction;
        let mut record = self.request(bus, &label, request.unit(), "modbus.read");
        record.written = hex(&request.bytes(transaction));
        record.parameters = json!({
            "transport": "tcp",
            "function": key.0,
            "start": key.1,
            "count": key.2,
        });
        let mut broken = true;
        let result = self
            .operator
            .change(permission.permit(), record, async |permit| {
                own.sent.insert(key, Instant::now());
                let result = tokio::select! {
                    result = ask(own, &request, wait, &permit) => result,
                    () = closed.notified() => Err(Failure::Broken(closed_by_us(bus))),
                };
                own.rested = Some(Instant::now());
                result.map_err(|failure| match failure {
                    Failure::Refused(error) => {
                        broken = false;
                        error.on_bus(bus)
                    }
                    Failure::Broken(mut error) => {
                        // The other one means that the device refused, and that the
                        // connection is still there.
                        if error.code == ErrorCode::BusFailure {
                            error.code = ErrorCode::Disconnected;
                        }
                        error.on_bus(bus)
                    }
                })
            })
            .await;
        if result.is_err() && broken {
            *link = None;
            self.remove(bus);
        }
        result
    }

    /// Closes the connection of a client.
    ///
    /// # Errors
    ///
    /// Fails if this client does not have it.
    pub fn close(&self, client: &str, bus: &str) -> Result<(), ApiError> {
        let own = lock(&self.open)
            .get(bus)
            .is_some_and(|open| open.client == client);
        if !own {
            return Err(closed_by_us(bus));
        }
        self.remove(bus);
        Ok(())
    }

    /// Every client with a device.
    #[must_use]
    pub fn clients(&self) -> Vec<String> {
        let open = lock(&self.open);
        open.values().map(|own| own.client.clone()).collect()
    }

    /// Closes everything of a client that left.
    pub fn leave(&self, client: &str) {
        let mut open = lock(&self.open);
        open.retain(|_, own| {
            let stays = own.client != client;
            if !stays {
                own.closed.notify_one();
            }
            stays
        });
    }
}

impl Reservation {
    /// Connects, once the user confirmed.
    ///
    /// # Errors
    ///
    /// Fails if the device does not accept it, or if it cannot be recorded.
    pub async fn open(mut self, permission: RequestPermission) -> Result<ModbusDevice, ApiError> {
        let bus = self.device.bus.as_str();
        let label = lock(&self.devices.open)
            .get(bus)
            .map(|own| own.label.clone());
        // The client could leave while it was asked.
        let label = label.ok_or_else(|| closed_by_us(bus))?;
        let devices = &self.devices;
        let mut request = devices.request(bus, &label, self.device.unit, "modbus.connect");
        request.parameters = json!({ "transport": "tcp", "address": self.device.address });
        let mut connected = None;
        let connect = async {
            let stream = timeout(CONNECT, TcpStream::connect(self.address)).await;
            let stream = stream.unwrap_or_else(|_| Err(io::ErrorKind::TimedOut.into()));
            let what = format!("The connection to {} was not opened", self.address);
            let port = self.address.port();
            let stream = stream.map_err(|error| network::explain(bus, &what, port, &error))?;
            // Each request is one small message.
            let _ = stream.set_nodelay(true);
            connected = Some(stream);
            Ok(())
        };
        devices.operator.ask(request, connect).await?;
        let link = connected.map(|stream| Link {
            stream,
            arrived: Vec::new(),
            transaction: 0,
            rested: None,
            sent: HashMap::new(),
        });
        let mut open = lock(&devices.open);
        let own = open.get_mut(bus).ok_or_else(|| closed_by_us(bus))?;
        own.link = Arc::new(tokio::sync::Mutex::new(link));
        own.permission = Some(Arc::new(permission));
        drop(open);
        self.opened = true;
        Ok(self.device.clone())
    }
}

fn closed_by_us(bus: &str) -> ApiError {
    let message = "The connection is closed";
    let action = "Connect again, which asks for confirmation.";
    error(ErrorCode::NotAcquired, message, action).on_bus(bus)
}

/// Sends one request and waits for its answer.
async fn ask(
    link: &mut Link,
    request: &TcpRequest,
    wait: Duration,
    _permit: &WritePermit,
) -> Result<Answer, Failure> {
    let lost =
        |what: &str, error: &io::Error| Failure::Broken(network::explain("", what, 0, error));
    let sent = timeout(
        SEND,
        link.stream.write_all(&request.bytes(link.transaction)),
    )
    .await;
    let sent = sent.unwrap_or_else(|_| Err(io::ErrorKind::TimedOut.into()));
    sent.map_err(|error| {
        let what = "The request was not sent whole, and it is not known whether it arrived";
        lost(what, &error)
    })?;
    let end = Instant::now() + wait;
    let mut discarded = 0;
    loop {
        while let Some(message) = take_tcp(&mut link.arrived).map_err(|reason| {
            Failure::Broken(error(
                ErrorCode::BusFailure,
                format!("What answered does not speak Modbus TCP: {reason}"),
                "Check the address and the port. Some gateways use RTU inside TCP, which \
                 Interpres does not read.",
            ))
        })? {
            if message.transaction != link.transaction {
                discarded += 1;
                continue;
            }
            return understand(request, &message, discarded);
        }
        let read = timeout_at(end, link.stream.read_buf(&mut link.arrived)).await;
        match read {
            Ok(Ok(0)) => {
                let error = io::ErrorKind::ConnectionAborted.into();
                return Err(lost(
                    "The device closed the connection without answering",
                    &error,
                ));
            }
            Ok(Ok(_)) => {}
            Ok(Err(error)) => return Err(lost("The answer did not arrive", &error)),
            Err(_) => {
                return Err(Failure::Broken(silence(
                    !link.arrived.is_empty(),
                    discarded,
                )));
            }
        }
    }
}

fn silence(partial: bool, discarded: u32) -> ApiError {
    let mut result = if partial {
        error(
            ErrorCode::BusFailure,
            "The answer was incomplete, so it was discarded",
            "Interpres closed the connection and did not repeat the request.",
        )
    } else {
        error(
            ErrorCode::NoResponse,
            "No response observed",
            "Check the unit, and whether the device needs more time. Interpres closed the \
             connection and did not repeat the request.",
        )
    };
    if discarded > 0 {
        result.message += &format!(". Answers to something else that were discarded: {discarded}");
    }
    result
}

fn understand(
    request: &TcpRequest,
    message: &TcpMessage,
    discarded: u32,
) -> Result<Answer, Failure> {
    let unit = request.unit();
    match request.read(message) {
        Ok(Event::Response {
            data: Some(data @ (Data::Registers { .. } | Data::Bits { .. })),
            ..
        }) => Ok(Answer {
            bytes: message.bytes(),
            data,
            discarded,
        }),
        Ok(Event::Exception { code, .. }) => Err(Failure::Refused(error(
            ErrorCode::BusFailure,
            format!(
                "Unit {unit} refused to read: {} (exception {code})",
                exception_name(code)
            ),
            "Check the address, the function and the unit in the manual of the device.",
        ))),
        Ok(_) => Err(Failure::Broken(error(
            ErrorCode::BusFailure,
            "The device answered without data",
            "It was discarded, and the connection is closed.",
        ))),
        Err(reason) => Err(Failure::Broken(error(
            ErrorCode::BusFailure,
            format!("The answer is not valid: {reason}"),
            "It was discarded, and the connection is closed.",
        ))),
    }
}
