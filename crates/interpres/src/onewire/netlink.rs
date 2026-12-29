// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The messages of `Documentation/w1/w1-netlink.rst` of Linux. What that document does not
//! say was observed with the kernel, and `crates/SOURCES.md` has it.

use std::{
    io,
    sync::atomic::{AtomicU32, Ordering},
    time::{Duration, Instant},
};

use interpres_decoders::onewire::Step;
use rustix::{
    io::Errno,
    net::{
        AddressFamily, RecvFlags, SendFlags, SocketFlags, SocketType, bind,
        netlink::{self, SocketAddrNetlink},
        recvfrom, send, socket_with,
        sockopt::{Timeout, set_socket_timeout},
    },
};

/// Longest wait for a list, which sends nothing to the bus.
const LIST_WAIT: Duration = Duration::from_secs(1);
/// Longest wait for a command that reads or writes some bytes.
const EXCHANGE_WAIT: Duration = Duration::from_secs(2);

/// Sizes of the header of netlink, the one of the connector, the one of 1-Wire and the one
/// of each command.
const NETLINK: usize = 16;
const CONNECTOR: usize = 20;
const MESSAGE: usize = 12;
const COMMAND: usize = 4;

/// Number of 1-Wire in the connector, from `linux/connector.h`.
const ONE_WIRE: [u32; 2] = [3, 1];
/// `NLMSG_DONE`
const DONE: u16 = 3;

// Types of message.
const MASTER_COMMAND: u8 = 4;
const LIST_MASTERS: u8 = 6;

// Commands.
const READ: u8 = 0;
const WRITE: u8 = 1;
const TOUCH: u8 = 4;
const RESET: u8 = 5;

/// What the kernel says about a reset that nobody answered.
const NOBODY: u8 = 255;

/// Tells apart the answers of this request from late ones of an earlier one.
static SEQUENCE: AtomicU32 = AtomicU32::new(1);

/// A message with commands for a bus, which the kernel does in order without letting
/// anybody else use it.
fn request(sequence: u32, kind: u8, master: u32, commands: &[(u8, &[u8])]) -> Vec<u8> {
    let length = |length: usize| u16::try_from(length).unwrap_or(u16::MAX).to_ne_bytes();
    let mut body = Vec::new();
    for (command, data) in commands {
        body.extend([*command, 0]);
        body.extend(length(data.len()));
        body.extend(*data);
    }
    let total = NETLINK + CONNECTOR + MESSAGE + body.len();
    let mut bytes = Vec::with_capacity(total);
    bytes.extend(u32::try_from(total).unwrap_or(u32::MAX).to_ne_bytes());
    bytes.extend(DONE.to_ne_bytes());
    bytes.extend([0; 2]);
    bytes.extend(sequence.to_ne_bytes());
    bytes.extend([0; 4]);
    for number in [ONE_WIRE[0], ONE_WIRE[1], sequence, 0] {
        bytes.extend(number.to_ne_bytes());
    }
    bytes.extend(length(MESSAGE + body.len()));
    bytes.extend([0; 2]);
    bytes.extend([kind, 0]);
    bytes.extend(length(body.len()));
    bytes.extend(master.to_ne_bytes());
    bytes.extend([0; 4]);
    bytes.extend(body);
    bytes
}

/// What arrived for a request.
#[derive(Debug, Default)]
struct Answers {
    sequence: u32,
    /// How many commands it has. None for a list of buses, which is only data.
    commands: usize,
    /// The data that each command gave.
    data: Vec<(u8, Vec<u8>)>,
    /// How each command ended.
    ends: Vec<(u8, u8)>,
    /// The kernel refused all of it.
    refused: Option<u8>,
}

fn number<const N: usize>(bytes: &[u8], at: usize) -> Option<[u8; N]> {
    bytes.get(at..at + N)?.try_into().ok()
}

impl Answers {
    /// Takes what arrived in one read. What is not for this request, or is cut, is ignored.
    fn add(&mut self, mut bytes: &[u8]) {
        while let Some(length) = number(bytes, 0).map(u32::from_ne_bytes) {
            let length = length as usize;
            if length < NETLINK || length > bytes.len() {
                return;
            }
            // `None` only says that the message was of another kind.
            let _ = self.add_one(&bytes[NETLINK..length]);
            bytes = bytes.get(length.next_multiple_of(4)..).unwrap_or_default();
        }
    }

    fn add_one(&mut self, bytes: &[u8]) -> Option<()> {
        let field = |at| number(bytes, at).map(u32::from_ne_bytes);
        let size = |at| number(bytes, at).map(|own| usize::from(u16::from_ne_bytes(own)));
        if [field(0)?, field(4)?] != ONE_WIRE || field(8)? != self.sequence {
            return None;
        }
        let is_end = field(12)? == 0;
        let message = bytes.get(CONNECTOR..)?.get(..size(16)?)?;
        let status = *message.get(1)?;
        let length = usize::from(u16::from_ne_bytes(number(message, 2)?));
        let body = message.get(MESSAGE..)?.get(..length)?;
        if message[0] == LIST_MASTERS {
            self.data.push((0, body.into()));
            return Some(());
        }
        if message[0] != MASTER_COMMAND {
            return None;
        }
        if body.is_empty() {
            self.refused = Some(status);
            return Some(());
        }
        let command = body[0];
        if is_end {
            self.ends.push((command, status));
        } else {
            let length = usize::from(u16::from_ne_bytes(number(body, 2)?));
            let data = body.get(COMMAND..)?.get(..length)?;
            self.data.push((command, data.into()));
        }
        Some(())
    }

    fn is_complete(&self) -> bool {
        self.refused.is_some()
            || match self.commands {
                0 => !self.data.is_empty(),
                commands => self.ends.len() >= commands,
            }
    }

    /// Everything that one command gave.
    fn of(&self, command: u8) -> Vec<u8> {
        let own = self.data.iter().filter(|(own, _)| *own == command);
        own.flat_map(|(_, data)| data.clone()).collect()
    }

    fn check(&self) -> io::Result<()> {
        if let Some(status) = self.refused {
            return Err(io::Error::from_raw_os_error(status.into()));
        }
        // Without anybody, the rest means nothing.
        for (command, status) in &self.ends {
            match (*command, *status) {
                (_, 0) => {}
                (RESET, NOBODY) => return Err(super::no_answer()),
                (_, status) => return Err(io::Error::from_raw_os_error(status.into())),
            }
        }
        Ok(())
    }
}

/// Sends a request once and waits for all its answers.
fn ask(kind: u8, master: u32, commands: &[(u8, &[u8])], wait: Duration) -> io::Result<Answers> {
    let sequence = SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let socket = socket_with(
        AddressFamily::NETLINK,
        SocketType::DGRAM,
        SocketFlags::CLOEXEC,
        Some(netlink::CONNECTOR),
    )
    .map_err(|errno| match errno {
        Errno::PROTONOSUPPORT => no_connector(),
        errno => errno.into(),
    })?;
    // No group, so nobody else's messages arrive.
    bind(&socket, &SocketAddrNetlink::new(0, 0))?;
    send(
        &socket,
        &request(sequence, kind, master, commands),
        SendFlags::empty(),
    )?;
    let mut answers = Answers {
        sequence,
        commands: commands.len(),
        ..Answers::default()
    };
    let end = Instant::now() + wait;
    let mut buffer = vec![0; 16 * 1024];
    while !answers.is_complete() {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(Errno::TIMEDOUT.into());
        }
        // Zero would be to wait forever.
        let left = left.max(Duration::from_millis(1));
        set_socket_timeout(&socket, Timeout::Recv, Some(left))?;
        let (length, sender) = match recvfrom(&socket, &mut buffer[..], RecvFlags::empty()) {
            Ok((length, _, sender)) => (length, sender),
            Err(Errno::INTR | Errno::AGAIN) => continue,
            Err(error) => return Err(error.into()),
        };
        let sender = sender.and_then(|own| SocketAddrNetlink::try_from(own).ok());
        // Only the kernel has the number 0.
        if sender.is_some_and(|own| own.pid() == 0) {
            answers.add(&buffer[..length]);
        }
    }
    Ok(answers)
}

fn no_connector() -> io::Error {
    let message = "This kernel does not let programs use 1-Wire (`CONFIG_W1_CON`)";
    io::Error::new(io::ErrorKind::Unsupported, message)
}

/// The 1-Wire buses that the kernel has. Nothing is sent to them.
///
/// # Errors
///
/// Fails with `Unsupported` if the kernel does not offer them to programs.
pub fn masters() -> io::Result<Vec<u32>> {
    let answers = ask(LIST_MASTERS, 0, &[], LIST_WAIT).map_err(|error| {
        // Nobody listens there.
        let silent = [Errno::TIMEDOUT, Errno::CONNREFUSED]
            .map(|errno| Some(errno.raw_os_error()))
            .contains(&error.raw_os_error());
        if silent { no_connector() } else { error }
    })?;
    let numbers = answers.of(0);
    let (numbers, _) = numbers.as_chunks::<4>();
    Ok(numbers.iter().copied().map(u32::from_ne_bytes).collect())
}

/// Resets a bus and does one step of a search, without anybody else in the middle.
///
/// The kernel has its own command to search, which must not be used: when it finds a new
/// device, Linux 7.3.9 leaves the lock of the bus taken. Disconnecting the board then stops
/// all the USB of the computer until it restarts.
///
/// # Errors
///
/// Fails if nobody answered the reset, or passes on the kernel's error.
pub fn search_step(master: u32, step: &Step) -> io::Result<Vec<u8>> {
    let room = vec![0; step.read];
    let touched: Vec<u8> = step.touched.into_iter().collect();
    let mut commands: Vec<(u8, &[u8])> = vec![(RESET, &[]), (WRITE, &step.written)];
    if !touched.is_empty() {
        commands.push((TOUCH, &touched));
    }
    if step.read > 0 {
        commands.push((READ, &room));
    }
    let answers = ask(MASTER_COMMAND, master, &commands, EXCHANGE_WAIT)?;
    answers.check()?;
    let read = [answers.of(TOUCH), answers.of(READ)].concat();
    if read.len() != touched.len() + step.read {
        return Err(Errno::PROTO.into());
    }
    Ok(read)
}

/// Resets a bus, writes and maybe reads, without anybody else in the middle.
///
/// # Errors
///
/// Fails if nobody answered the reset, or passes on the kernel's error.
pub fn exchange(master: u32, written: &[u8], length: usize) -> io::Result<Vec<u8>> {
    // The kernel takes the place of what it reads from the request.
    let room = vec![0; length];
    let mut commands: Vec<(u8, &[u8])> = vec![(RESET, &[]), (WRITE, written)];
    if length > 0 {
        commands.push((READ, &room));
    }
    let answers = ask(MASTER_COMMAND, master, &commands, EXCHANGE_WAIT)?;
    answers.check()?;
    let read = answers.of(READ);
    if read.len() != length {
        return Err(Errno::PROTO.into());
    }
    Ok(read)
}

#[cfg(test)]
mod tests {
    use interpres_client::{ApiError, ErrorCode};

    use super::*;

    fn unhex(text: &str) -> Vec<u8> {
        let digits: Vec<_> = text.bytes().filter(|byte| *byte != b' ').collect();
        let pairs = digits.chunks(2);
        pairs
            .map(|pair| {
                let text = std::str::from_utf8(pair).expect("it is text");
                u8::from_str_radix(text, 16).expect("it is hexadecimal")
            })
            .collect()
    }

    /// Headers as the kernel gave them, on a computer whose lowest byte goes first.
    fn answer(sequence: u8, ack: u8, kind: u8, status: u8, body: &str) -> Vec<u8> {
        let body = unhex(body);
        let mut bytes = unhex("00000000 0300 0000 00000000 00000000 03000000 01000000");
        let length = |own: usize| u16::try_from(own).expect("it is short").to_le_bytes();
        bytes[..2].copy_from_slice(&length(48 + body.len()));
        bytes[8] = sequence;
        bytes.extend([sequence, 0, 0, 0, ack, 0, 0, 0]);
        bytes.extend(length(12 + body.len()));
        bytes.extend([0, 0, kind, status]);
        bytes.extend(length(body.len()));
        bytes.extend(unhex("01000000 00000000"));
        bytes.extend(body);
        bytes
    }

    fn answers(sequence: u32, commands: usize) -> Answers {
        Answers {
            sequence,
            commands,
            ..Answers::default()
        }
    }

    #[test]
    #[cfg(target_endian = "little")]
    fn a_request_has_the_format_of_the_document() {
        let expected = "3e000000 0300 0000 05000000 00000000 03000000 01000000 05000000 00000000 \
                        1a00 0000 04 00 0e00 01000000 00000000 05 00 0000 01 00 0200 5544 \
                        00 00 0000";
        let mut expected = unhex(expected);
        let request = request(
            5,
            MASTER_COMMAND,
            1,
            &[(RESET, &[]), (WRITE, &[0x55, 0x44]), (READ, &[])],
        );
        expected[0] = u8::try_from(request.len()).expect("it is short");
        assert_eq!(request, expected);
    }

    /// Recorded from Linux 7.3.9 with the emulator of the board.
    #[test]
    #[cfg(target_endian = "little")]
    fn recorded_answers_are_understood() {
        let mut list = answers(1, 0);
        assert!(!list.is_complete());
        list.add(&answer(1, 2, 6, 0, "01000000"));
        assert!(list.is_complete());
        assert_eq!(list.of(0), [1, 0, 0, 0]);
        let mut none = answers(1, 0);
        none.add(&answer(1, 2, 6, 0, ""));
        assert!(none.is_complete(), "a computer without buses also answers");

        let mut read = answers(5, 3);
        // The kernel also sends one with nothing.
        read.add(&unhex(
            "24000000 0300 0000 00000000 00000000 0000000000000000000000000000000000000000",
        ));
        read.add(&answer(5, 0, 4, 0, "05000000"));
        read.add(&answer(5, 0, 4, 0, "01000000"));
        read.add(&answer(5, 6, 4, 0, "00000900 5eff4b467fff0c106a"));
        assert!(!read.is_complete());
        read.add(&answer(5, 0, 4, 0, "00000000"));
        assert!(read.is_complete());
        assert_eq!(read.of(READ), unhex("5eff4b467fff0c106a"));
    }

    #[test]
    #[cfg(target_endian = "little")]
    fn failures_are_told_apart() {
        let mut nobody = answers(3, 1);
        nobody.add(&answer(3, 0, 4, 255, "05000000"));
        let error = nobody.check().expect_err("nobody answered");
        let error = error
            .get_ref()
            .and_then(|own| own.downcast_ref::<ApiError>());
        assert_eq!(error.map(|own| own.code), Some(ErrorCode::NoResponse));

        let mut gone = answers(4, 3);
        gone.add(&answer(4, 0, 4, 19, ""));
        assert!(gone.is_complete());
        let error = gone.check().expect_err("the bus left");
        assert_eq!(Errno::from_io_error(&error), Some(Errno::NODEV));

        let mut failed = answers(4, 1);
        failed.add(&answer(4, 0, 4, 5, "01000000"));
        let error = failed.check().expect_err("the write failed");
        assert_eq!(Errno::from_io_error(&error), Some(Errno::IO));
    }

    #[test]
    #[cfg(target_endian = "little")]
    fn what_is_cut_or_of_another_request_is_ignored() {
        let whole = answer(5, 6, 4, 0, "00000900 5eff4b467fff0c106a");
        for length in 0..whole.len() {
            let mut cut = answers(5, 1);
            cut.add(&whole[..length]);
            assert!(cut.data.is_empty() && cut.ends.is_empty(), "{length}");
            // The same with a header that admits it.
            let mut short = whole[..length].to_vec();
            if length >= 4 {
                let length = u32::try_from(length).expect("it is short");
                short[..4].copy_from_slice(&length.to_le_bytes());
            }
            cut.add(&short);
            assert!(cut.data.is_empty() && cut.ends.is_empty(), "{length}");
        }
        let mut other = answers(4, 1);
        other.add(&whole);
        other.add(&answer(5, 0, 4, 0, "05000000"));
        assert!(!other.is_complete() && other.data.is_empty());
        // Two in one read.
        let mut both = answers(5, 1);
        both.add(
            &[
                answer(5, 6, 4, 0, "00000400 01020304"),
                answer(5, 0, 4, 0, "00000000"),
            ]
            .concat(),
        );
        assert_eq!(both.of(READ), [1, 2, 3, 4]);
        assert!(both.is_complete());
    }
}
