// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What the kernel discarded because a socket was full.
//!
//! The kernel says it next to each message, which tells where the hole is. But that
//! number is from the moment when the message was queued, so a loss before a silence is
//! only known by asking for the total once nothing is left to read.

use std::{io, mem::size_of_val, os::fd::AsRawFd};

use nix::libc;

/// Counts each lost message once, whichever way it is known.
#[derive(Debug, Default)]
pub struct Losses {
    /// Total of the kernel, which starts again after 32 bits.
    told: u32,
    new: u64,
}

impl Losses {
    /// Takes the total that came next to a message.
    pub fn see(&mut self, total: u32) {
        let new = total.wrapping_sub(self.told);
        // A message can have been queued before the last time that the total was asked.
        if new <= u32::MAX / 2 {
            self.told = total;
            self.new += u64::from(new);
        }
    }

    /// Asks for the total. Only useful when there is nothing else to read, because it
    /// includes what was lost after the messages that wait.
    ///
    /// # Errors
    ///
    /// Fails if the kernel does not say it.
    pub fn ask(&mut self, socket: &impl AsRawFd) -> io::Result<()> {
        self.see(total(socket)?);
        Ok(())
    }

    /// Those that were not told yet.
    pub fn take(&mut self) -> u64 {
        std::mem::take(&mut self.new)
    }
}

fn total(socket: &impl AsRawFd) -> io::Result<u32> {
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
    Ok(values[DROPS])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_loss_is_told_once() {
        let mut losses = Losses::default();
        losses.see(3);
        losses.see(3);
        assert_eq!(losses.take(), 3);
        assert_eq!(losses.take(), 0);
        // The total was asked for, and then a message from before arrives.
        losses.see(10);
        losses.see(8);
        losses.see(12);
        assert_eq!(losses.take(), 9);
    }

    #[test]
    fn the_total_can_start_again() {
        let mut losses = Losses {
            told: u32::MAX - 1,
            new: 0,
        };
        losses.see(2);
        assert_eq!(losses.take(), 4);
    }
}
