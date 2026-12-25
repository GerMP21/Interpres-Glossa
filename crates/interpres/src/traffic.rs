// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Captures of the traffic of one Bluetooth device. A separate program reads it, since
//! the kernel asks for a privilege that the daemon must not have, and that program
//! removes what belongs to others before the daemon sees it.

use std::{
    fs::File,
    io::{self, BufWriter, Read as _, Seek as _},
    os::fd::OwnedFd,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use interpres_ble_capture::{
    filter::Address,
    wire::{Counts, LARGEST, Order, Reply},
};
use interpres_client::{ApiError, BleTrafficProgress, BleTrafficState, ErrorCode};
use interpres_common::btsnoop::Writer;
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    net::{
        AddressFamily, RecvFlags, SendFlags, SocketAddrUnix, SocketFlags, SocketType, connect,
        recv, send, socket_with,
    },
};
use sha2::{Digest, Sha256};

use crate::{
    jobs::{Jobs, Running, lock},
    sessions::format::hex,
};

/// Connects with the program that reads the traffic.
pub type Connect = Arc<dyn Fn() -> io::Result<OwnedFd> + Send + Sync>;

/// systemd starts the program when somebody connects here, and only the daemon can.
pub const SOCKET: &str = "/run/interpres-ble-capture.sock";
/// Longest capture, in seconds. The program does not accept more either.
pub const LONGEST: u16 = 3600;
/// More than what a radio can receive in some minutes.
const MAX_BYTES: u64 = 256 << 20;
/// Most that a connection of BLE carries, with its headers, in each second.
const BYTES_PER_SECOND: u64 = 300_000;
/// Time to start, and to end once it was asked to.
const ANSWER: Duration = Duration::from_secs(10);
/// How often it looks at whether it must stop.
const TICK: Duration = Duration::from_millis(100);

/// # Errors
///
/// Fails if the service is not installed or does not accept the connection.
pub fn helper() -> io::Result<OwnedFd> {
    let socket = socket_with(
        AddressFamily::UNIX,
        SocketType::SEQPACKET,
        SocketFlags::CLOEXEC,
        None,
    )?;
    connect(&socket, &SocketAddrUnix::new(SOCKET)?)?;
    Ok(socket)
}

/// An address as people write it, such as `C4:11:22:33:44:55`.
#[must_use]
pub fn address(text: &str) -> Option<Address> {
    let mut bytes = [0; 6];
    let mut parts = text.split(':');
    for byte in &mut bytes {
        let part = parts.next()?;
        let valid = part.len() == 2 && part.bytes().all(|b| b.is_ascii_hexdigit());
        *byte = valid.then(|| u8::from_str_radix(part, 16).ok()).flatten()?;
    }
    parts.next().is_none().then_some(bytes)
}

/// Space that a capture needs at most.
#[must_use]
pub fn largest(seconds: u16) -> u64 {
    MAX_BYTES.min(u64::from(seconds) * BYTES_PER_SECOND)
}

/// The only capture that can be in progress. The kernel does not separate its radios.
const ONLY: &str = "traffic";

/// Who captures, and what.
#[derive(Clone)]
pub struct Traffic {
    jobs: Jobs<BleTrafficProgress>,
    /// The client and the device.
    owner: Arc<Mutex<Option<(String, String)>>>,
}

impl Default for Traffic {
    fn default() -> Self {
        Self {
            jobs: Jobs::new("The traffic of a device is already being captured"),
            owner: Arc::default(),
        }
    }
}

/// Reserves the capture until it is dropped.
pub struct Reserved {
    pub running: Running<BleTrafficProgress>,
    owner: Arc<Mutex<Option<(String, String)>>>,
}

impl Drop for Reserved {
    fn drop(&mut self) {
        lock(&self.owner).take();
    }
}

impl Traffic {
    /// # Errors
    ///
    /// Fails if there is another one.
    pub fn start(&self, client: &str, device: &str) -> Result<Reserved, ApiError> {
        let running = self.jobs.start(ONLY).map_err(|mut error| {
            error.bus = None;
            error
        })?;
        *lock(&self.owner) = Some((client.into(), device.into()));
        Ok(Reserved {
            running,
            owner: Arc::clone(&self.owner),
        })
    }

    #[must_use]
    pub fn state(&self) -> BleTrafficState {
        let device = lock(&self.owner).as_ref().map(|(_, device)| device.clone());
        BleTrafficState {
            device: device.unwrap_or_default(),
            progress: self.jobs.progress(ONLY),
        }
    }

    /// Ends the capture of a client and waits until it is recorded. Returns whether
    /// there is none of another one.
    pub async fn stop(&self, client: &str) -> bool {
        let owner = lock(&self.owner).as_ref().map(|(owner, _)| owner.clone());
        let is_own = owner.is_none_or(|owner| owner == client);
        if is_own {
            self.jobs.stop(ONLY).await;
        }
        is_own
    }

    /// Every client that captures.
    #[must_use]
    pub fn client(&self) -> Option<String> {
        lock(&self.owner).as_ref().map(|(client, _)| client.clone())
    }
}

/// Why a capture ended.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum End {
    Stopped,
    Time,
    Size,
    /// The program ended by itself, or something failed.
    Failed,
}

impl End {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Stopped => "stopped",
            Self::Time => "time",
            Self::Size => "size",
            Self::Failed => "failed",
        }
    }
}

/// What a capture obtained.
#[derive(Debug)]
pub struct Captured {
    pub seconds: u32,
    pub packets: u64,
    pub counts: Counts,
    pub sha256: String,
    pub end: End,
    pub problem: Option<ApiError>,
}

fn failed(message: impl Into<String>) -> ApiError {
    let action = "See `journalctl -u 'interpres-ble-capture@*'`, and try again.";
    ApiError::new(ErrorCode::Internal, message, action)
}

fn not_connected(error: &io::Error) -> ApiError {
    let mut result = ApiError::new(
        ErrorCode::Unsupported,
        format!("The program that captures the traffic is not available: {error}"),
        "Install it, and run `sudo systemctl enable --now interpres-ble-capture.socket`.",
    );
    result.errno = error.raw_os_error();
    result
}

/// Next message, or nothing if there is none yet. An empty one means that it left.
fn next<'a>(helper: &OwnedFd, buffer: &'a mut [u8]) -> io::Result<Option<&'a [u8]>> {
    let wait = Timespec {
        tv_sec: 0,
        tv_nsec: TICK.as_nanos() as _,
    };
    let mut ready = [PollFd::new(helper, PollFlags::IN)];
    match poll(&mut ready, Some(&wait)) {
        Ok(0) | Err(rustix::io::Errno::INTR) => return Ok(None),
        Ok(_) => {}
        Err(error) => return Err(error.into()),
    }
    let (length, _) = recv(helper, &mut *buffer, RecvFlags::DONTWAIT)?;
    Ok(Some(&buffer[..length]))
}

/// Captures to an empty file. Blocks until it ends. What was received before a failure
/// stays in the file.
///
/// # Errors
///
/// Fails if the file cannot be written.
pub fn capture(
    connect: &Connect,
    address: Address,
    seconds: u16,
    file: File,
    running: &Running<BleTrafficProgress>,
) -> io::Result<Captured> {
    let limit = largest(seconds);
    let mut writer = Writer::new(BufWriter::new(file.try_clone()?))?;
    let mut captured = Captured {
        seconds: 0,
        packets: 0,
        counts: Counts::default(),
        sha256: String::new(),
        end: End::Failed,
        problem: None,
    };
    match receive(
        connect,
        address,
        seconds,
        limit,
        &mut writer,
        &mut captured,
        running,
    )? {
        Ok(end) => captured.end = end,
        Err(problem) => captured.problem = Some(problem),
    }
    captured.seconds = running.progress().seconds;
    writer.finish()?;
    file.sync_all()?;
    let mut file = file;
    file.rewind()?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 64 * 1024];
    loop {
        match file.read(&mut buffer)? {
            0 => break,
            length => hash.update(&buffer[..length]),
        }
    }
    captured.sha256 = hex(&hash.finalize());
    Ok(captured)
}

/// The outer error is of the file, and the inner one of the program that reads.
fn receive(
    connect: &Connect,
    address: Address,
    seconds: u16,
    limit: u64,
    writer: &mut Writer<BufWriter<File>>,
    captured: &mut Captured,
    running: &Running<BleTrafficProgress>,
) -> io::Result<Result<End, ApiError>> {
    let helper = match connect() {
        Ok(helper) => helper,
        Err(error) => return Ok(Err(not_connected(&error))),
    };
    let say = |order: Order| send(&helper, &order.encode(), SendFlags::NOSIGNAL);
    if let Err(error) = say(Order::Start { address, seconds }) {
        return Ok(Err(failed(format!("It did not start: {error}"))));
    }
    let mut deadline = Instant::now() + ANSWER;
    let mut started = None;
    let mut asked = None;
    let mut unsaved = 0;
    let mut buffer = vec![0; LARGEST];
    loop {
        let full = writer.bytes() + LARGEST as u64 > limit;
        if asked.is_none() && (full || running.is_stopped()) {
            asked = Some(if full { End::Size } else { End::Stopped });
            deadline = Instant::now() + ANSWER;
            // If it already left, the next message says it.
            let _ = say(Order::Stop);
        }
        if Instant::now() > deadline {
            return Ok(Err(ApiError::new(
                ErrorCode::Timeout,
                "The program that captures the traffic stopped answering",
                "Try again. What arrived is in the session.",
            )));
        }
        let message = match next(&helper, &mut buffer) {
            Ok(None) => continue,
            Ok(Some(message)) => message,
            Err(error) => return Ok(Err(failed(format!("It stopped working: {error}")))),
        };
        if message.is_empty() {
            return Ok(Err(failed(if started.is_some() {
                "The program that captures the traffic ended suddenly"
            } else {
                "The program that captures the traffic did not start. Another capture may be \
                 using it"
            })));
        }
        match Reply::decode(message) {
            Some(Reply::Started) if started.is_none() => {
                let now = Instant::now();
                started = Some(now);
                if asked.is_none() {
                    deadline = now + Duration::from_secs(seconds.into()) + ANSWER;
                }
                running.progress().active = true;
            }
            Some(Reply::Packet {
                time_ns,
                kind,
                radio,
                data,
            }) if started.is_some() => {
                // It ends soon, and what still arrives does not fit.
                if asked != Some(End::Size) {
                    writer.add(time_ns, kind, radio, captured.counts.lost, &data)?;
                    captured.packets += 1;
                } else {
                    unsaved += 1;
                }
            }
            Some(Reply::Counts(counts)) => captured.counts = counts,
            // What did not fit was lost too.
            Some(Reply::Ended { late }) => {
                captured.counts.lost += unsaved;
                return Ok(Ok(match asked {
                    Some(end) if !late => end,
                    _ => End::Time,
                }));
            }
            Some(Reply::Failed { errno }) => {
                let error = io::Error::from_raw_os_error(errno);
                let mut result = failed(format!("The kernel did not give the traffic: {error}"));
                result.errno = Some(errno);
                return Ok(Err(result));
            }
            _ => return Ok(Err(failed("It said something that is not understood"))),
        }
        let mut progress = running.progress();
        progress.packets = captured.packets;
        progress.others = captured.counts.others;
        progress.keys = captured.counts.keys;
        progress.lost = captured.counts.lost;
        progress.seconds = started.map_or(0, |s| s.elapsed().as_secs() as u32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_whole_addresses_are_valid() {
        let good = [0xc4, 0x11, 0x22, 0x33, 0x44, 0x55];
        assert_eq!(address("C4:11:22:33:44:55"), Some(good));
        assert_eq!(address("c4:11:22:33:44:55"), Some(good));
        for wrong in [
            "",
            "C4:11:22:33:44",
            "C4:11:22:33:44:55:66",
            "C4:11:22:33:44:5",
            "+4:11:22:33:44:55",
            "C4-11-22-33-44-55",
        ] {
            assert_eq!(address(wrong), None, "{wrong}");
        }
    }
}
