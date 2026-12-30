// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: GPL-3.0-only

//! Its input is the serial port, already open and ready, which it also uses to ask the
//! board for its state. Its output is one JSON object in each line. It opens nothing.

use std::{
    io::{self, Write},
    os::fd::AsFd,
    process::ExitCode,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use interpres_lora_reader::{
    board::{Board, Next, damaged, ended},
    frames::Frames,
    messages::understand,
    orders::Order,
};
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    io::Errno,
};

/// The board forgets who does not say anything for 15 minutes.
const KEEP: Duration = Duration::from_secs(5 * 60);
/// For the few bytes of an order.
const SEND_LIMIT: Duration = Duration::from_secs(2);

fn wait(port: impl AsFd, events: PollFlags, limit: Duration) -> io::Result<bool> {
    let limit = Timespec {
        tv_sec: limit.as_secs().try_into().unwrap_or(i64::MAX),
        tv_nsec: limit.subsec_nanos().into(),
    };
    match poll(&mut [PollFd::new(&port, events)], Some(&limit)) {
        Ok(ready) => Ok(ready > 0),
        Err(Errno::INTR) => Ok(false),
        Err(error) => Err(error.into()),
    }
}

/// The only place that writes to the port.
fn send(port: impl AsFd + Copy, order: Order) -> io::Result<()> {
    let limit = Instant::now() + SEND_LIMIT;
    let bytes = order.bytes();
    let mut rest = &bytes[..];
    while !rest.is_empty() {
        let left = limit.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(io::Error::other("blocked"));
        }
        if !wait(port, PollFlags::OUT, left)? {
            continue;
        }
        match rustix::io::write(port, rest) {
            Ok(sent) => rest = &rest[sent..],
            Err(Errno::AGAIN | Errno::INTR) => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}

fn run() -> io::Result<()> {
    let input = io::stdin();
    let port = input.as_fd();
    let mut output = io::stdout().lock();
    let mut say = |line: serde_json::Value| {
        writeln!(output, "{line}")?;
        output.flush()
    };
    // Another one could still have an older answer on its way.
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let number = now.subsec_micros() + 1;
    let mut board = Board::new(number);
    let mut frames = Frames::default();
    let mut buffer = [0; 4096];
    send(port, Order::State(number))?;
    let mut sent = Instant::now();
    loop {
        if sent.elapsed() >= KEEP {
            send(port, Order::KeepConnection)?;
            sent = Instant::now();
        }
        if !wait(port, PollFlags::IN, KEEP.saturating_sub(sent.elapsed()))? {
            continue;
        }
        match rustix::io::read(port, &mut buffer) {
            Ok(0) | Err(Errno::IO | Errno::NODEV | Errno::NXIO) => {
                return Err(io::Error::other("disconnected"));
            }
            Ok(length) => frames.add(&buffer[..length]),
            Err(Errno::AGAIN | Errno::INTR) => continue,
            Err(error) => return Err(error.into()),
        }
        while let Some(found) = frames.next(|bytes| understand(bytes).ok()) {
            let Some(said) = found else {
                say(damaged())?;
                continue;
            };
            match board.hear(said) {
                Next::Nothing => {}
                Next::Say(line) => say(line)?,
                Next::AskAgain => send(port, Order::State(number))?,
                Next::End => return Err(io::Error::other("restarted")),
            }
        }
    }
}

fn main() -> ExitCode {
    // It only has one way to work, so any argument is a mistake.
    if std::env::args().len() > 1 {
        eprintln!("Interpres starts this program, with a serial port as its input");
        return ExitCode::from(2);
    }
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            // The other program can already be gone.
            let _ = writeln!(io::stdout(), "{}", ended(&error.to_string()));
            ExitCode::FAILURE
        }
    }
}
