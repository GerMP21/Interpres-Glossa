// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The monitor channel of the kernel, described in `hci(7)`. It only delivers copies:
//! nothing can be sent to a radio through it.

use std::{
    io,
    mem::size_of,
    os::fd::{AsRawFd, FromRawFd, OwnedFd},
};

use nix::{
    libc,
    sys::socket::{setsockopt, sockopt},
};

const HCI_CHANNEL_MONITOR: u16 = 2;
const HCI_DEV_NONE: u16 = 0xffff;
const BTPROTO_HCI: i32 = 1;
/// The most that the system permits is less, and then it uses that.
const RECEIVE_BUFFER: usize = 4 * 1024 * 1024;

/// `struct sockaddr_hci`.
#[repr(C)]
struct Address {
    family: libc::sa_family_t,
    device: u16,
    channel: u16,
}

/// Opens the monitor. The kernel asks for `CAP_NET_RAW`.
///
/// # Errors
///
/// Fails without that capability or without Bluetooth in the kernel.
pub fn open() -> io::Result<OwnedFd> {
    // SAFETY: it only takes numbers, and what it returns belongs to nobody else.
    let socket = unsafe {
        let socket = libc::socket(
            libc::AF_BLUETOOTH,
            libc::SOCK_RAW | libc::SOCK_CLOEXEC | libc::SOCK_NONBLOCK,
            BTPROTO_HCI,
        );
        if socket < 0 {
            return Err(io::Error::last_os_error());
        }
        OwnedFd::from_raw_fd(socket)
    };
    setsockopt(&socket, sockopt::RcvBuf, &RECEIVE_BUFFER)?;
    let address = Address {
        family: libc::AF_BLUETOOTH as libc::sa_family_t,
        device: HCI_DEV_NONE,
        channel: HCI_CHANNEL_MONITOR,
    };
    // SAFETY: the address is a complete structure of the length that is given.
    let bound = unsafe {
        libc::bind(
            socket.as_raw_fd(),
            (&raw const address).cast(),
            size_of::<Address>() as libc::socklen_t,
        )
    };
    if bound != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(socket)
}

/// How many packets the kernel discarded because nobody read them in time.
///
/// # Errors
///
/// Fails if the kernel does not say it.
pub fn lost(socket: &OwnedFd) -> io::Result<u64> {
    /// Position of the discarded ones, from `linux/sock_diag.h`.
    const DROPS: usize = 8;
    let mut values = [0_u32; DROPS + 1];
    let mut length = size_of_val(&values) as libc::socklen_t;
    // SAFETY: the kernel writes at most `length` bytes, and both live until it ends.
    let result = unsafe {
        libc::getsockopt(
            socket.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_MEMINFO,
            values.as_mut_ptr().cast(),
            &raw mut length,
        )
    };
    if result != 0 {
        return Err(io::Error::last_os_error());
    }
    if length as usize != size_of_val(&values) {
        return Err(io::ErrorKind::Unsupported.into());
    }
    Ok(values[DROPS].into())
}
