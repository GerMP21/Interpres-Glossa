// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Serial ports. Bytes pass through without any change.

use std::{
    ffi::c_int,
    fs::File,
    io,
    sync::Arc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use interpres_client::{ReceptionErrors, UartParity, UartPort, UartSettings};
use interpres_decoders::{modbus::ReadRequest, speed::Sample};
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    io::Errno,
    ioctl,
    termios::{
        ControlModes, InputModes, OptionalActions, QueueSelector, SpecialCodeIndex, Termios,
        ioctl_tiocexcl, ioctl_tiocnxcl, tcdrain, tcflush, tcgetattr, tcsetattr,
    },
};
use serde_json::{Value, json};

use crate::{
    authorization::WritePermit,
    bridges::Bridge,
    devices::Node,
    live::{Batch, Feed, Item, Store},
    operations::{Operator, Recorded},
    sessions::format::{Outcome, Request, Status},
};

/// For opening, and for what a driver adds to a transmission.
pub const LIMIT: Duration = Duration::from_secs(5);
/// Most bytes in one transmission.
pub const MAX_SEND: usize = 4096;
/// Longest transmission.
const MAX_SEND_TIME: Duration = Duration::from_secs(30);
/// Bytes that are enough to assess a speed.
const MAX_HEARD: usize = 1024;
/// Longest wait for a byte, so that a capture can stop.
const RECEIVE_WAIT: Duration = Duration::from_millis(100);
/// A receiver tolerates about this error, as one part in so many.
const SPEED_TOLERANCE: u32 = 50;

/// How to open the port of a bridge.
pub trait Adapter: Send {
    /// Applies exactly what was requested, or fails.
    ///
    /// # Errors
    ///
    /// Fails if the port cannot be opened or the driver changes the settings.
    fn open(&mut self, settings: &UartSettings) -> io::Result<Opened>;

    /// The same, without permission to write.
    ///
    /// # Errors
    ///
    /// The same as [`Self::open`].
    fn open_to_listen(&mut self, settings: &UartSettings) -> io::Result<Started>;

    /// The same as [`Self::open`], for another program.
    ///
    /// # Errors
    ///
    /// The same as [`Self::open`].
    #[cfg(feature = "lora-sensors")]
    fn open_to_lend(&mut self, settings: &UartSettings) -> io::Result<Lent>;
}

/// An open port that a program of ours uses instead of the daemon, which keeps it
/// closed for everybody else.
#[cfg(feature = "lora-sensors")]
pub struct Lent(Arc<Exclusive>);

#[cfg(feature = "lora-sensors")]
impl Lent {
    /// The port as the input of a program, which can also write to it.
    ///
    /// # Errors
    ///
    /// Fails if the system has no descriptors left.
    pub fn input(&self) -> io::Result<std::process::Stdio> {
        Ok(self.0.0.try_clone()?.into())
    }
}

/// The two halves of a port, which work at the same time.
pub struct Opened {
    pub port: UartPort,
    pub receiver: Box<dyn Receiver>,
    pub transmitter: Box<dyn Transmitter>,
}

pub trait Receiver: Send {
    /// Waits briefly. 0 means that nothing arrived.
    ///
    /// # Errors
    ///
    /// Fails if the port is no longer usable.
    fn receive(&mut self, buffer: &mut [u8]) -> io::Result<usize>;

    /// Errors since the port was opened, or nothing if the driver hides them.
    ///
    /// # Errors
    ///
    /// Fails if the port is no longer usable.
    fn errors(&mut self) -> io::Result<Option<ReceptionErrors>>;

    /// Changes the speed and starts to count errors again. The port stays open,
    /// since opening it can restart the device.
    ///
    /// # Errors
    ///
    /// Fails if the driver does not accept the speed.
    fn change_speed(&mut self, baud: u32) -> io::Result<()>;
}

pub trait Transmitter: Send {
    /// Sends everything and waits until it left the computer.
    ///
    /// # Errors
    ///
    /// A part may have been sent. What remained is discarded.
    fn send(&mut self, data: &[u8], limit: Duration, permit: &WritePermit) -> io::Result<()>;
}

/// The port of a bus, as its thread keeps it.
pub struct Port {
    adapter: Box<dyn Adapter>,
    transmitter: Option<Box<dyn Transmitter>>,
    /// Only sends Modbus requests that read. It is separate so that [`Self::send`]
    /// cannot use it for anything else.
    asker: Option<Box<dyn Transmitter>>,
    /// Only while looking for the speed.
    listener: Option<Box<dyn Receiver>>,
    /// Whether the bridge is known to count errors. If not, a zero means nothing.
    counts_errors: bool,
    /// The bridge changes a slower speed than this one without any error.
    slowest_baud: u32,
}

impl Port {
    #[must_use]
    pub fn new(adapter: Box<dyn Adapter>, bridge: &Bridge) -> Self {
        Self {
            adapter,
            counts_errors: bridge.serial_errors == Some(true),
            slowest_baud: bridge.slowest_baud.unwrap_or_default(),
            transmitter: None,
            asker: None,
            listener: None,
        }
    }

    fn check_speed(&self, baud: u32) -> io::Result<()> {
        if baud < self.slowest_baud {
            let slowest = self.slowest_baud;
            return Err(unsupported(format!(
                "The slowest speed of this bridge is {slowest} baud, and {baud} was asked"
            )));
        }
        Ok(())
    }

    /// Opens the port and gives the half that receives.
    ///
    /// # Errors
    ///
    /// The same as [`Adapter::open`].
    pub fn open(&mut self, settings: &UartSettings) -> io::Result<Started> {
        self.check_speed(settings.baud)?;
        // The port only opens once at a time.
        self.close();
        let opened = self.adapter.open(settings)?;
        self.transmitter = Some(opened.transmitter);
        Ok(self.started(opened.port, opened.receiver))
    }

    /// Opens the port in a way that only sends Modbus requests that read.
    ///
    /// # Errors
    ///
    /// The same as [`Adapter::open`].
    pub fn open_to_ask(&mut self, settings: &UartSettings) -> io::Result<Started> {
        self.check_speed(settings.baud)?;
        self.close();
        let opened = self.adapter.open(settings)?;
        self.asker = Some(opened.transmitter);
        Ok(self.started(opened.port, opened.receiver))
    }

    /// Errors that are counted are still shown when they are not known to be all of them.
    fn started(&self, mut port: UartPort, receiver: Box<dyn Receiver>) -> Started {
        port.errors_available &= self.counts_errors;
        Started { port, receiver }
    }

    /// Opens the port in a way that cannot send.
    ///
    /// # Errors
    ///
    /// The same as [`Adapter::open`].
    pub fn open_to_listen(&mut self, settings: &UartSettings) -> io::Result<Started> {
        self.check_speed(settings.baud)?;
        self.close();
        let opened = self.adapter.open_to_listen(settings)?;
        Ok(self.started(opened.port, opened.receiver))
    }

    /// Opens the port for another program.
    ///
    /// # Errors
    ///
    /// The same as [`Adapter::open`].
    #[cfg(feature = "lora-sensors")]
    pub fn open_to_lend(
        &mut self,
        settings: &UartSettings,
        _permit: &WritePermit,
    ) -> io::Result<Lent> {
        self.check_speed(settings.baud)?;
        self.close();
        self.adapter.open_to_lend(settings)
    }

    /// Closes the port.
    pub fn close(&mut self) {
        self.transmitter = None;
        self.asker = None;
        self.listener = None;
    }

    /// Listens at one speed for some time, without anything that could transmit.
    ///
    /// # Errors
    ///
    /// Fails if the driver does not accept the speed or the port is not usable.
    pub fn listen(&mut self, baud: u32, time: Duration) -> io::Result<Heard> {
        self.check_speed(baud)?;
        let listener = if let Some(listener) = &mut self.listener {
            listener.change_speed(baud)?;
            listener
        } else {
            self.close();
            let settings = UartSettings {
                baud,
                data_bits: 8,
                parity: UartParity::None,
                stop_bits: 1,
            };
            self.listener
                .insert(self.adapter.open_to_listen(&settings)?.receiver)
        };
        let end = Instant::now() + time;
        let mut bytes = Vec::new();
        let mut buffer = [0; 1024];
        while Instant::now() < end && bytes.len() < MAX_HEARD {
            let received = listener.receive(&mut buffer)?;
            bytes.extend(&buffer[..received]);
        }
        let errors = listener.errors()?.filter(|_| self.counts_errors);
        let framing_errors = errors.map(|errors| errors.framing);
        Ok(Heard(Sample {
            baud,
            bytes,
            framing_errors,
        }))
    }

    /// Sends bytes through the open port.
    ///
    /// # Errors
    ///
    /// The same as [`Transmitter::send`].
    pub fn send(&mut self, data: &[u8], limit: Duration, permit: &WritePermit) -> io::Result<()> {
        let transmitter = self.transmitter.as_mut();
        transmitter
            .ok_or_else(|| unsupported("The port is not open"))?
            .send(data, limit, permit)
    }

    /// Sends a Modbus request that reads.
    ///
    /// # Errors
    ///
    /// The same as [`Transmitter::send`].
    pub fn ask(
        &mut self,
        request: &ReadRequest,
        limit: Duration,
        permit: &WritePermit,
    ) -> io::Result<()> {
        let asker = self.asker.as_mut();
        asker
            .ok_or_else(|| unsupported("The port is not ready to read"))?
            .send(&request.bytes(), limit, permit)
    }
}

pub struct Started {
    pub port: UartPort,
    pub receiver: Box<dyn Receiver>,
}

impl Recorded for Started {
    fn details(&self) -> Value {
        details(&self.port)
    }
}

/// What was received while looking for the speed.
pub struct Heard(pub Sample);

impl Recorded for Heard {
    fn read(&self) -> &[u8] {
        &self.0.bytes
    }

    fn details(&self) -> Value {
        json!({ "framing_errors": self.0.framing_errors })
    }
}

/// What the session says about an open port.
#[must_use]
pub fn details(port: &UartPort) -> Value {
    let or_unavailable = |known, text| if known { text } else { "unavailable" };
    json!({
        "baud": port.baud,
        "reception_errors": or_unavailable(port.errors_available, "available"),
        "dtr_rts": or_unavailable(port.lines_inactive, "inactive"),
    })
}

/// How long some bytes take at a speed, or nothing if it is too long.
#[must_use]
pub fn sending_time(bytes: usize, baud: u32) -> Option<Duration> {
    // Start, eight data bits, parity and two stop bits.
    let bits = f64::from(u32::try_from(bytes).ok()?) * 12.0;
    let time = Duration::try_from_secs_f64(bits / f64::from(baud)).ok()?;
    (time <= MAX_SEND_TIME).then_some(time)
}

/// The message reaches the user as it is, since nothing was sent.
fn unsupported(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::Unsupported, message.into())
}

/// Compares what the driver applied. Some drivers change what they cannot do
/// without any error.
///
/// # Errors
///
/// Fails if a receiver would not understand the other side.
pub fn check(requested: &UartSettings, applied: &UartSettings) -> io::Result<()> {
    let difference = requested.baud.abs_diff(applied.baud);
    if difference > requested.baud / SPEED_TOLERANCE {
        return Err(unsupported(format!(
            "The driver does not accept {} baud, and would use {}",
            requested.baud, applied.baud
        )));
    }
    if requested.format() != applied.format() {
        return Err(unsupported(format!(
            "The driver does not accept {}, and would use {}",
            requested.format(),
            applied.format()
        )));
    }
    Ok(())
}

pub struct KernelAdapter {
    node: Node,
}

impl KernelAdapter {
    #[must_use]
    pub fn new(node: &Node) -> Self {
        Self { node: node.clone() }
    }
}

impl Adapter for KernelAdapter {
    fn open(&mut self, settings: &UartSettings) -> io::Result<Opened> {
        open(self.node.open()?, settings)
    }

    fn open_to_listen(&mut self, settings: &UartSettings) -> io::Result<Started> {
        open_to_listen(self.node.open_to_read()?, settings)
    }

    #[cfg(feature = "lora-sensors")]
    fn open_to_lend(&mut self, settings: &UartSettings) -> io::Result<Lent> {
        open_to_lend(self.node.open()?, settings)
    }
}

/// Prepares a terminal that was opened without blocking.
///
/// # Errors
///
/// Fails if another program has it or the driver changes the settings.
pub fn open(file: File, settings: &UartSettings) -> io::Result<Opened> {
    let (port, receiver) = prepare(file, settings)?;
    Ok(Opened {
        port,
        transmitter: Box::new(KernelTransmitter(Arc::clone(&receiver.file))),
        receiver: Box::new(receiver),
    })
}

/// The same, for a file without permission to write.
///
/// # Errors
///
/// The same as [`open`].
pub fn open_to_listen(file: File, settings: &UartSettings) -> io::Result<Started> {
    let (port, receiver) = prepare(file, settings)?;
    Ok(Started {
        port,
        receiver: Box::new(receiver),
    })
}

/// The same as [`open`], for another program.
///
/// # Errors
///
/// The same as [`open`].
#[cfg(feature = "lora-sensors")]
pub fn open_to_lend(file: File, settings: &UartSettings) -> io::Result<Lent> {
    Ok(Lent(prepare(file, settings)?.1.file))
}

fn prepare(file: File, settings: &UartSettings) -> io::Result<(UartPort, KernelReceiver)> {
    ioctl_tiocexcl(&file)?;
    let file = Arc::new(Exclusive(file));
    // The kernel activates them when it opens a port. This is as early as possible.
    let lines_inactive = lower_lines(&file.0)?;
    let applied = configure(&file.0, settings)?;
    let start = counters(&file.0)?;
    let port = UartPort {
        baud: applied.baud,
        errors_available: start.is_some(),
        lines_inactive,
    };
    let receiver = KernelReceiver {
        file,
        settings: *settings,
        start,
    };
    Ok((port, receiver))
}

/// Applies the settings and returns what the driver made of them.
fn configure(file: &File, settings: &UartSettings) -> io::Result<UartSettings> {
    let mut modes = tcgetattr(file)?;
    apply(&mut modes, settings)?;
    tcsetattr(file, OptionalActions::Now, &modes)?;
    let applied = read_back(&tcgetattr(file)?);
    check(settings, &applied)?;
    // What arrived before was understood with other settings.
    tcflush(file, QueueSelector::IFlush)?;
    Ok(applied)
}

/// Lets other programs open the port when both halves are gone.
struct Exclusive(File);

impl Drop for Exclusive {
    fn drop(&mut self) {
        // Otherwise closing waits up to 30 seconds for what could not be sent.
        let _ = tcflush(&self.0, QueueSelector::OFlush);
        let _ = ioctl_tiocnxcl(&self.0);
    }
}

fn apply(modes: &mut Termios, settings: &UartSettings) -> io::Result<()> {
    modes.make_raw();
    modes.input_modes -= InputModes::INPCK | InputModes::IXOFF | InputModes::IXANY;
    modes.control_modes -= ControlModes::CSIZE
        | ControlModes::PARENB
        | ControlModes::PARODD
        | ControlModes::CMSPAR
        | ControlModes::CSTOPB
        | ControlModes::CRTSCTS;
    modes.control_modes |= ControlModes::CREAD | ControlModes::CLOCAL;
    modes.control_modes |= match settings.data_bits {
        5 => ControlModes::CS5,
        6 => ControlModes::CS6,
        7 => ControlModes::CS7,
        8 => ControlModes::CS8,
        bits => return Err(unsupported(format!("{bits} data bits do not exist"))),
    };
    modes.control_modes |= match settings.parity {
        UartParity::None => ControlModes::empty(),
        UartParity::Even => ControlModes::PARENB,
        UartParity::Odd => ControlModes::PARENB | ControlModes::PARODD,
    };
    match settings.stop_bits {
        1 => {}
        2 => modes.control_modes |= ControlModes::CSTOPB,
        bits => return Err(unsupported(format!("{bits} stop bits do not exist"))),
    }
    modes.special_codes[SpecialCodeIndex::VMIN] = 1;
    modes.special_codes[SpecialCodeIndex::VTIME] = 0;
    if settings.baud == 0 {
        return Err(unsupported("The speed cannot be 0"));
    }
    modes.set_speed(settings.baud)?;
    Ok(())
}

fn read_back(modes: &Termios) -> UartSettings {
    let control = modes.control_modes;
    let size = control & ControlModes::CSIZE;
    UartSettings {
        // Some drivers only correct one of them.
        baud: modes.output_speed(),
        data_bits: if size == ControlModes::CS5 {
            5
        } else if size == ControlModes::CS6 {
            6
        } else if size == ControlModes::CS7 {
            7
        } else {
            8
        },
        parity: if !control.contains(ControlModes::PARENB) {
            UartParity::None
        } else if control.contains(ControlModes::PARODD) {
            UartParity::Odd
        } else {
            UartParity::Even
        },
        stop_bits: if control.contains(ControlModes::CSTOPB) {
            2
        } else {
            1
        },
    }
}

/// Deactivates DTR and RTS, which reset some boards. Returns whether the port
/// has them.
fn lower_lines(file: &File) -> io::Result<bool> {
    const TIOCMBIC: ioctl::Opcode = 0x5417;
    const DTR_AND_RTS: c_int = 0x002 | 0x004;
    // SAFETY: `TIOCMBIC` reads one `int`.
    let result = unsafe {
        let request = ioctl::Setter::<TIOCMBIC, c_int>::new(DTR_AND_RTS);
        ioctl::ioctl(file, request)
    };
    available(result).map(|done| done.is_some())
}

/// The driver's counters since it was loaded.
fn counters(file: &File) -> io::Result<Option<ReceptionErrors>> {
    const TIOCGICOUNT: ioctl::Opcode = 0x545d;
    // SAFETY: `TIOCGICOUNT` writes a `serial_icounter_struct`, which is 20 `int`.
    let result = unsafe {
        let request = ioctl::Getter::<TIOCGICOUNT, [c_int; 20]>::new();
        ioctl::ioctl(file, request)
    };
    let count = |value: c_int| u64::from(value.cast_unsigned());
    Ok(available(result)?.map(|c| ReceptionErrors {
        framing: count(c[6]),
        overrun: count(c[7]) + count(c[10]),
        parity: count(c[8]),
        breaks: count(c[9]),
    }))
}

/// Separates what a driver does not offer from a real failure.
fn available<T>(result: Result<T, Errno>) -> io::Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(Errno::NOTTY | Errno::INVAL | Errno::OPNOTSUPP) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

/// Waits until the port is ready. Returns whether it is.
pub(crate) fn wait(file: &File, events: PollFlags, limit: Duration) -> io::Result<bool> {
    let limit = Timespec {
        tv_sec: i64::try_from(limit.as_secs()).unwrap_or(i64::MAX),
        tv_nsec: i64::from(limit.subsec_nanos()),
    };
    match poll(&mut [PollFd::new(file, events)], Some(&limit)) {
        Ok(ready) => Ok(ready > 0),
        Err(Errno::INTR) => Ok(false),
        Err(error) => Err(error.into()),
    }
}

struct KernelReceiver {
    file: Arc<Exclusive>,
    settings: UartSettings,
    start: Option<ReceptionErrors>,
}

impl Receiver for KernelReceiver {
    fn receive(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if !wait(&self.file.0, PollFlags::IN, RECEIVE_WAIT)? {
            return Ok(0);
        }
        match rustix::io::read(&self.file.0, buffer) {
            // The kernel says that the port ended, not that nothing arrived.
            Ok(0) => Err(Errno::NODEV.into()),
            Ok(received) => Ok(received),
            Err(Errno::AGAIN | Errno::INTR) => Ok(0),
            Err(error) => Err(error.into()),
        }
    }

    fn errors(&mut self) -> io::Result<Option<ReceptionErrors>> {
        let Some(start) = self.start else {
            return Ok(None);
        };
        // The driver counts with 32 bits and starts again from 0.
        let since = |now: u64, start: u64| now.wrapping_sub(start) & u64::from(u32::MAX);
        Ok(counters(&self.file.0)?.map(|now| ReceptionErrors {
            framing: since(now.framing, start.framing),
            parity: since(now.parity, start.parity),
            breaks: since(now.breaks, start.breaks),
            overrun: since(now.overrun, start.overrun),
        }))
    }

    fn change_speed(&mut self, baud: u32) -> io::Result<()> {
        self.settings.baud = baud;
        configure(&self.file.0, &self.settings)?;
        self.start = counters(&self.file.0)?;
        Ok(())
    }
}

struct KernelTransmitter(Arc<Exclusive>);

impl Transmitter for KernelTransmitter {
    fn send(&mut self, data: &[u8], limit: Duration, _permit: &WritePermit) -> io::Result<()> {
        let file = &self.0.0;
        let deadline = Instant::now() + limit;
        let mut rest = data;
        while !rest.is_empty() {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                // Nothing may leave after the failure was reported.
                tcflush(file, QueueSelector::OFlush)?;
                return Err(Errno::TIMEDOUT.into());
            }
            if !wait(file, PollFlags::OUT, remaining)? {
                continue;
            }
            match rustix::io::write(file, rest) {
                Ok(sent) => rest = &rest[sent..],
                Err(Errno::AGAIN | Errno::INTR) => {}
                Err(error) => return Err(error.into()),
            }
        }
        loop {
            match tcdrain(file) {
                Err(Errno::INTR) => {}
                result => return Ok(result?),
            }
        }
    }
}

/// Nanoseconds since 1970.
#[must_use]
pub fn now_ns() -> u64 {
    let elapsed = SystemTime::now().duration_since(UNIX_EPOCH);
    u64::try_from(elapsed.unwrap_or_default().as_nanos()).unwrap_or(u64::MAX)
}

/// What a port receives, for a capture.
pub struct Reception {
    receiver: Box<dyn Receiver>,
    errors: ReceptionErrors,
}

impl Reception {
    #[must_use]
    pub fn new(receiver: Box<dyn Receiver>) -> Self {
        Self {
            receiver,
            errors: ReceptionErrors::default(),
        }
    }
}

impl Feed for Reception {
    fn read(&mut self) -> io::Result<Batch> {
        let mut buffer = [0; 4096];
        let received = self.receiver.receive(&mut buffer)?;
        let time_ns = now_ns();
        let mut batch = Batch::default();
        if received > 0 {
            batch.items.push(Item {
                time_ns,
                data: buffer[..received].to_vec(),
            });
        }
        if let Some(errors) = self.receiver.errors()?
            && errors != self.errors
        {
            // The driver counts overruns, not the bytes that each one lost.
            batch.lost_unknown = errors.overrun != self.errors.overrun;
            batch.errors = Some(errors);
            self.errors = errors;
        }
        Ok(batch)
    }
}

/// Records a capture in the current session.
pub struct Recording {
    operator: Operator,
    /// Repeated in every session that the capture reaches.
    request: Request,
    details: Value,
    session: String,
    received: u64,
}

impl Recording {
    #[must_use]
    pub fn new(operator: Operator, request: Request, details: Value, session: String) -> Self {
        Self {
            operator,
            request,
            details,
            session,
            received: 0,
        }
    }
}

fn done(details: Value) -> Outcome {
    Outcome {
        result: Status::Ok,
        read: String::new(),
        details,
        error: None,
        duration_us: None,
    }
}

impl Store for Recording {
    fn store(&mut self, batch: &Batch, dropped: u64) -> io::Result<()> {
        let bus = self.request.bus.clone();
        self.operator.recorder_now(|recorder| {
            // The user can close a session while the capture goes on.
            let session = recorder.prepare()?.to_owned();
            if session != self.session {
                recorder.operation(self.request.clone(), done(self.details.clone()))?;
                self.session = session;
            }
            if dropped > 0 {
                recorder.loss(Some(&bus), "disk_too_slow", Some(dropped))?;
            }
            for item in &batch.items {
                recorder.data(&bus, item.time_ns, &item.data)?;
                self.received += item.data.len() as u64;
            }
            if let Some(errors) = batch.errors {
                recorder.reception_errors(&bus, errors)?;
            }
            if batch.lost > 0 {
                recorder.loss(Some(&bus), "overrun", Some(batch.lost))?;
            }
            if batch.lost_unknown {
                recorder.loss(Some(&bus), "overrun", None)?;
            }
            Ok(())
        })
    }

    fn end(&mut self, reason: &str) -> io::Result<()> {
        let operation = &self.request.operation;
        let protocol = operation.split('.').next().unwrap_or_default();
        let request = Request {
            operation: format!("{protocol}.stop"),
            parameters: Value::Null,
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
    use crate::sim::SerialLine;

    fn settings(baud: u32) -> UartSettings {
        UartSettings {
            baud,
            data_bits: 8,
            parity: UartParity::None,
            stop_bits: 1,
        }
    }

    fn receive(receiver: &mut dyn Receiver, count: usize) -> Vec<u8> {
        let mut all = Vec::new();
        let start = Instant::now();
        while all.len() < count {
            assert!(start.elapsed() < Duration::from_secs(10), "{all:02x?}");
            let mut buffer = [0; 64];
            let received = receiver.receive(&mut buffer).expect("it works");
            all.extend(&buffer[..received]);
        }
        all
    }

    #[test]
    fn every_byte_value_is_preserved_in_both_directions() {
        let line = SerialLine::new();
        let mut opened = line.adapter().open(&settings(115_200)).expect("it opens");
        assert_eq!(opened.port.baud, 115_200);
        // A terminal of the kernel without a cable has neither.
        assert!(!opened.port.errors_available && !opened.port.lines_inactive);
        let every: Vec<u8> = (0..=u8::MAX).collect();
        line.send(&every);
        assert_eq!(receive(&mut *opened.receiver, every.len()), every);
        let permit = WritePermit::for_tests("x/uart0", "s");
        opened
            .transmitter
            .send(&every, LIMIT, &permit)
            .expect("it is sent");
        assert_eq!(line.received(every.len()), every);
        // There is no echo.
        assert_eq!(opened.receiver.receive(&mut [0; 8]).expect("it works"), 0);
    }

    #[test]
    fn a_port_belongs_to_one_program_and_can_be_opened_again() {
        let line = SerialLine::new();
        let first = line.adapter().open(&settings(9600)).expect("it opens");
        let error = line.adapter().open(&settings(9600)).err().expect("in use");
        assert_eq!(Errno::from_io_error(&error), Some(Errno::BUSY));
        drop(first);
        line.adapter().open(&settings(300)).expect("it is free");
    }

    #[test]
    fn a_port_that_disappears_is_an_error_and_not_silence() {
        let line = SerialLine::new();
        let mut opened = line.adapter().open(&settings(9600)).expect("it opens");
        assert_eq!(opened.receiver.receive(&mut [0; 8]).expect("silence"), 0);
        drop(line);
        assert!(opened.receiver.receive(&mut [0; 8]).is_err());
    }

    #[test]
    fn a_transmission_that_nobody_takes_ends_and_is_discarded() {
        let line = SerialLine::new();
        let mut opened = line.adapter().open(&settings(9600)).expect("it opens");
        let permit = WritePermit::for_tests("x/uart0", "s");
        // More than a terminal of the kernel stores.
        let error = opened
            .transmitter
            .send(&vec![0x55; 1 << 20], Duration::from_millis(200), &permit)
            .expect_err("nobody reads");
        assert_eq!(Errno::from_io_error(&error), Some(Errno::TIMEDOUT));
    }

    #[test]
    fn settings_that_a_driver_changes_are_refused() {
        // Terminals without a cable always use 8 bits without parity.
        let line = SerialLine::new();
        let seven = UartSettings {
            data_bits: 7,
            parity: UartParity::Even,
            ..settings(9600)
        };
        let error = line.adapter().open(&seven).err().expect("it is refused");
        assert_eq!(
            error.to_string(),
            "The driver does not accept 7E1, and would use 8N1"
        );
        for (data_bits, stop_bits) in [(4, 1), (9, 1), (8, 0), (8, 3)] {
            let wrong = UartSettings {
                data_bits,
                stop_bits,
                ..settings(9600)
            };
            assert!(line.adapter().open(&wrong).is_err());
        }
        assert!(line.adapter().open(&settings(0)).is_err());

        // The divisor of a CP210x gives 115385 baud, which any device accepts.
        assert!(check(&settings(115_200), &settings(115_385)).is_ok());
        let error = check(&settings(2_000_000), &settings(921_600)).expect_err("too far");
        assert_eq!(
            error.to_string(),
            "The driver does not accept 2000000 baud, and would use 921600"
        );
    }

    #[test]
    fn long_transmissions_are_known_before_sending() {
        assert_eq!(sending_time(960, 11_520), Some(Duration::from_secs(1)));
        assert_eq!(sending_time(MAX_SEND, 300), None);
    }
}
