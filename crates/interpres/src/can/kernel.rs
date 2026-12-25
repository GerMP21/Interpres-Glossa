// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! CAN through `SocketCAN`. The socket is private and only receives.

use std::{
    io::{self, IoSliceMut},
    os::fd::{AsFd, AsRawFd, OwnedFd},
    time::Duration,
};

use interpres_client::TimeSource;
use interpres_decoders::can::Frame;
use nix::sys::socket::{ControlMessageOwned, MsgFlags, Timestamps, recvmsg};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use socketcan::{
    CanCtrlMode, CanInterface, CanSocket, InterfaceCanParams, Socket, SocketOptions,
    nl::{CanBitTiming, CanCtrlModes},
    timestamp::{
        SOF_TIMESTAMPING_OPT_CMSG, SOF_TIMESTAMPING_RAW_HARDWARE, SOF_TIMESTAMPING_RX_HARDWARE,
        SOF_TIMESTAMPING_RX_SOFTWARE, SOF_TIMESTAMPING_SOFTWARE,
    },
};

use super::{Interface, Received, Receiver, State, now_ns};
use crate::{devices::Node, losses::Losses};

/// From `asm-generic/socket.h`, the same in x86-64 and arm64.
const SOL_SOCKET: i32 = 1;
const SO_RXQ_OVFL: i32 = 40;
/// Unlike `SO_RCVBUF`, it can exceed the limit of the system. It needs
/// `CAP_NET_ADMIN`.
const SO_RCVBUFFORCE: i32 = 33;
/// About two seconds of a full bus at 1 Mbit/s, since each frame uses almost 1 KB.
const RECEIVE_BUFFER: i32 = 16 * 1024 * 1024;

/// An interface of a bridge that passed the check of [`Node`].
pub struct KernelInterface {
    node: Node,
}

impl KernelInterface {
    #[must_use]
    pub fn new(node: &Node) -> Self {
        Self { node: node.clone() }
    }

    /// Its number, from the node that was checked, because a name can be reused.
    fn index(&self) -> io::Result<u32> {
        let index = std::fs::read_to_string(self.node.sysfs().join("ifindex"))?;
        index.trim().parse().map_err(io::Error::other)
    }

    fn find(&self) -> io::Result<CanInterface> {
        Ok(CanInterface::open_iface(self.index()?))
    }
}

fn explain(error: socketcan::Error) -> io::Error {
    match error {
        socketcan::Error::Io(error) => error,
        other => io::Error::other(other.to_string()),
    }
}

impl Interface for KernelInterface {
    fn state(&self) -> io::Result<State> {
        let details = self.find()?.details().map_err(explain)?;
        let mode = CanCtrlMode::ListenOnly;
        Ok(State {
            up: details.is_up,
            announces_listen_only: details
                .can
                .ctrl_mode_supported
                .map(|modes| modes & mode.mask() != 0),
            listen_only: details.can.ctrl_mode.is_some_and(|m| m.has_mode(mode)),
            bitrate: details.can.bit_timing.map(|timing| timing.bitrate),
        })
    }

    fn configure(&self, bitrate: u32) -> io::Result<()> {
        let mut modes = CanCtrlModes::default();
        modes.add(CanCtrlMode::ListenOnly, true);
        for other in [
            CanCtrlMode::Loopback,
            CanCtrlMode::OneShot,
            CanCtrlMode::PresumeAck,
            CanCtrlMode::Fd,
        ] {
            modes.add(other, false);
        }
        let params = InterfaceCanParams {
            // The kernel chooses the rest from the speed.
            bit_timing: Some(CanBitTiming {
                bitrate,
                ..CanBitTiming::default()
            }),
            ctrl_mode: Some(modes),
            ..InterfaceCanParams::default()
        };
        self.find()?.set_can_params(&params).map_err(explain)
    }

    fn bring_up(&self) -> io::Result<()> {
        self.find()?.bring_up().map_err(explain)
    }

    fn bring_down(&self) -> io::Result<()> {
        self.find()?.bring_down().map_err(explain)
    }

    fn receiver(&self) -> io::Result<Box<dyn Receiver>> {
        let socket = CanSocket::open_iface(self.index()?)?;
        socket.set_nonblocking(true)?;
        socket.set_error_filter_accept_all()?;
        socket.set_socket_option_int(SOL_SOCKET, SO_RXQ_OVFL, 1)?;
        socket.set_socket_option_int(SOL_SOCKET, SO_RCVBUFFORCE, RECEIVE_BUFFER)?;
        socket.set_timestamping(
            SOF_TIMESTAMPING_OPT_CMSG
                | SOF_TIMESTAMPING_RX_SOFTWARE
                | SOF_TIMESTAMPING_SOFTWARE
                | SOF_TIMESTAMPING_RX_HARDWARE
                | SOF_TIMESTAMPING_RAW_HARDWARE,
        )?;
        let time_source = if socket.has_hw_timestamps() {
            TimeSource::Adapter
        } else {
            TimeSource::System
        };
        Ok(Box::new(KernelReceiver {
            socket: socket.as_fd().try_clone_to_owned()?,
            time_source,
            losses: Losses::default(),
        }))
    }
}

struct KernelReceiver {
    /// Only a descriptor, without the operations of the library.
    socket: OwnedFd,
    time_source: TimeSource,
    losses: Losses,
}

/// Nothing if the kernel left it as zero.
fn nanoseconds(time: nix::sys::time::TimeSpec) -> Option<u64> {
    let seconds = u64::try_from(time.tv_sec()).ok()?;
    let rest = u64::try_from(time.tv_nsec()).ok()?;
    let total = seconds.checked_mul(1_000_000_000)?.checked_add(rest)?;
    (total != 0).then_some(total)
}

impl Receiver for KernelReceiver {
    fn receive(&mut self, wait: Duration) -> io::Result<Option<Received>> {
        if !wait.is_zero() {
            let time = Timespec::try_from(wait).map_err(io::Error::other)?;
            let mut ready = [PollFd::new(&self.socket, PollFlags::IN)];
            if poll(&mut ready, Some(&time))? == 0 {
                self.losses.ask(&self.socket)?;
                return Ok(None);
            }
        }
        let mut bytes = [0; 16];
        let mut control = nix::cmsg_space!(Timestamps, u32);
        let mut buffers = [IoSliceMut::new(&mut bytes)];
        let message = recvmsg::<()>(
            self.socket.as_raw_fd(),
            &mut buffers,
            Some(&mut control),
            MsgFlags::MSG_DONTWAIT,
        );
        let message = match message {
            Ok(message) => message,
            Err(nix::errno::Errno::EAGAIN) => {
                self.losses.ask(&self.socket)?;
                return Ok(None);
            }
            Err(nix::errno::Errno::EINTR) => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        let length = message.bytes;
        let (mut system, mut adapter) = (None, None);
        for part in message.cmsgs()? {
            match part {
                ControlMessageOwned::ScmTimestampsns(times) => {
                    system = nanoseconds(times.system);
                    adapter = nanoseconds(times.hw_raw);
                }
                ControlMessageOwned::RxqOvfl(total) => self.losses.see(total),
                _ => {}
            }
        }
        let frame = bytes.get(..length).and_then(Frame::from_kernel);
        let frame = frame.ok_or_else(|| io::Error::other("the kernel gave an unknown frame"))?;
        Ok(Some(Received {
            frame,
            system_ns: system.unwrap_or_else(now_ns),
            adapter_ns: adapter,
        }))
    }

    fn lost(&mut self) -> u64 {
        self.losses.take()
    }

    fn time_source(&self) -> TimeSource {
        self.time_source
    }
}
