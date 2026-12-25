// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Reads the Bluetooth traffic of the computer, and delivers only that of one chosen
//! device. It is a separate program so that the daemon does not have this privilege.
//!
//! It has no network, no files and nothing that sends to a radio.

pub mod filter;
pub mod monitor;
pub mod wire;

use std::{
    fs,
    io::{self, IoSliceMut},
    os::{
        fd::{AsRawFd, OwnedFd},
        unix::fs::{FileTypeExt, PermissionsExt},
    },
    path::Path,
    time::{Duration, Instant, SystemTime},
};

use filter::{Filter, Verdict};
use nix::sys::socket::{
    ControlMessageOwned, MsgFlags, recvmsg, setsockopt, sockopt::ReceiveTimestampns,
};
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    net::{
        AddressFamily, RecvFlags, SendFlags, SocketAddrUnix, SocketFlags, SocketType, bind, recv,
        send, socket_with,
    },
};
use wire::{Counts, LARGEST, Order, Reply};

/// A capture never lasts longer, whatever the daemon asks for.
pub const LONGEST: Duration = Duration::from_secs(3600);
/// Time to receive the first order.
const ORDER: Duration = Duration::from_secs(5);
/// How often it says the totals.
const TOLD: Duration = Duration::from_millis(500);
/// Length of the header of the monitor: kind, radio and length.
const HEADER: usize = 6;

/// Creates the socket where the daemon asks for captures. Only the user and the group of
/// the file can connect, so whoever starts this program chooses the group with the
/// directory. It replaces the socket of a previous run, and no other kind of file.
///
/// # Errors
///
/// Fails if the socket cannot be created there.
pub fn listen(path: &Path) -> io::Result<OwnedFd> {
    if fs::symlink_metadata(path).is_ok_and(|file| file.file_type().is_socket()) {
        fs::remove_file(path)?;
    }
    let socket = socket_with(
        AddressFamily::UNIX,
        SocketType::SEQPACKET,
        SocketFlags::CLOEXEC,
        None,
    )?;
    bind(&socket, &SocketAddrUnix::new(path)?)?;
    // Nobody can connect before `listen`, so there is no moment with other permissions.
    fs::set_permissions(path, fs::Permissions::from_mode(0o660))?;
    // One capture at a time. The daemon already refuses a second one.
    rustix::net::listen(&socket, 1)?;
    Ok(socket)
}

/// Serves one capture, and ends. `open` gives the socket of the monitor.
///
/// # Errors
///
/// Fails if the daemon left or one of the sockets does not work.
pub fn serve(daemon: &OwnedFd, open: impl FnOnce() -> io::Result<OwnedFd>) -> io::Result<()> {
    let say = |reply: &Reply| -> io::Result<()> {
        // It waits for the daemon. Meanwhile the kernel keeps what fits, and counts the
        // rest.
        send(daemon, &reply.encode(), SendFlags::NOSIGNAL)?;
        Ok(())
    };
    wait(&[daemon], ORDER)?;
    let Some(Order::Start { address, seconds }) = order(daemon)? else {
        return Err(io::Error::other("the first order was not to start"));
    };
    let opened = open().and_then(|monitor| {
        setsockopt(&monitor, ReceiveTimestampns, &true)?;
        Ok(monitor)
    });
    let monitor = match opened {
        Ok(monitor) => monitor,
        Err(error) => {
            let errno = error.raw_os_error().unwrap_or_default();
            return say(&Reply::Failed { errno });
        }
    };
    say(&Reply::Started)?;
    let end = Instant::now() + LONGEST.min(Duration::from_secs(seconds.into()));
    let mut filter = Filter::new(address);
    let mut counts = Counts::default();
    let mut told = Instant::now();
    let late = loop {
        let now = Instant::now();
        if now >= end {
            break true;
        }
        if now.duration_since(told) >= TOLD {
            counts.lost = monitor::lost(&monitor)?;
            say(&Reply::Counts(counts))?;
            told = now;
        }
        let ready = wait(&[daemon, &monitor], TOLD.min(end - now))?;
        // Leaving or saying anything else ends it too.
        if ready[0] {
            order(daemon)?;
            break false;
        }
        if ready[1] {
            read(&monitor, &mut filter, &mut counts, &say)?;
        }
    };
    // What happened before the end is already in the socket.
    for _ in 0..10_000 {
        if !read(&monitor, &mut filter, &mut counts, &say)? {
            break;
        }
    }
    counts.lost = monitor::lost(&monitor)?;
    say(&Reply::Counts(counts))?;
    say(&Reply::Ended { late })
}

/// Which sockets have something.
fn wait(sockets: &[&OwnedFd], limit: Duration) -> io::Result<Vec<bool>> {
    let limit = Timespec {
        tv_sec: limit.as_secs().try_into().unwrap_or(i64::MAX),
        tv_nsec: limit.subsec_nanos().into(),
    };
    let entries = sockets
        .iter()
        .map(|socket| PollFd::new(*socket, PollFlags::IN));
    let mut entries: Vec<_> = entries.collect();
    match poll(&mut entries, Some(&limit)) {
        Ok(_) | Err(rustix::io::Errno::INTR) => {}
        Err(error) => return Err(error.into()),
    }
    Ok(entries
        .iter()
        .map(|one| !one.revents().is_empty())
        .collect())
}

fn order(daemon: &OwnedFd) -> io::Result<Option<Order>> {
    let mut message = [0; 64];
    let (length, _) = recv(daemon, &mut message[..], RecvFlags::DONTWAIT)?;
    Ok(Order::decode(&message[..length]))
}

/// Takes one packet of the monitor. Returns whether there was one.
fn read(
    monitor: &OwnedFd,
    filter: &mut Filter,
    counts: &mut Counts,
    say: &impl Fn(&Reply) -> io::Result<()>,
) -> io::Result<bool> {
    let mut packet = vec![0; LARGEST];
    let mut space = nix::cmsg_space!(nix::sys::time::TimeSpec);
    let (length, whole, time) = {
        let mut parts = [IoSliceMut::new(&mut packet)];
        let flags = MsgFlags::MSG_DONTWAIT;
        let received = match recvmsg::<()>(monitor.as_raw_fd(), &mut parts, Some(&mut space), flags)
        {
            Ok(received) => received,
            Err(nix::errno::Errno::EAGAIN | nix::errno::Errno::EINTR) => return Ok(false),
            Err(error) => return Err(error.into()),
        };
        let time = received.cmsgs()?.find_map(|message| match message {
            ControlMessageOwned::ScmTimestampns(time) => Some(Duration::from(time)),
            _ => None,
        });
        let whole = !received.flags.contains(MsgFlags::MSG_TRUNC);
        (received.bytes, whole, time)
    };
    if length == 0 {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    packet.truncate(length);
    let field = |at: usize| {
        packet
            .get(at..at + 2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
    };
    let (Some(kind), Some(radio), Some(size)) = (field(0), field(2), field(4)) else {
        counts.others += 1;
        return Ok(true);
    };
    if !whole || length != HEADER + usize::from(size) {
        counts.others += 1;
        return Ok(true);
    }
    let data = packet.split_off(HEADER);
    match filter.look(kind, radio, &data) {
        Verdict::Keep => {
            let time = time.or_else(|| SystemTime::UNIX_EPOCH.elapsed().ok());
            say(&Reply::Packet {
                time_ns: u64::try_from(time.unwrap_or_default().as_nanos()).unwrap_or(u64::MAX),
                kind,
                radio,
                data,
            })?;
        }
        Verdict::Other => counts.others += 1,
        Verdict::Key => counts.keys += 1,
    }
    Ok(true)
}
