// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Programs of others that use hardware for the daemon, each one in its own process.

use std::{
    io::{self, Read},
    os::fd::AsFd,
    path::Path,
    process::{Child, ChildStderr, ChildStdout, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use rustix::event::{PollFd, PollFlags, Timespec, poll};
#[cfg(any(feature = "lora-sensors", feature = "radio-spectrum"))]
use rustix::process::{Pid, Signal, kill_process};

/// How long [`read_soon`] waits.
pub const TICK: Duration = Duration::from_millis(100);
/// Most text that is kept of what a program prints.
pub const MAX_TEXT: u64 = 64 * 1024;

/// A program that receives nothing of the daemon.
#[must_use]
pub fn command(program: &Path) -> Command {
    let mut command = Command::new(program);
    command.env_clear().env("LC_ALL", "C");
    command.stdin(Stdio::null());
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    command
}

/// A process that never outlives its owner.
pub struct Process(Child);

impl Drop for Process {
    fn drop(&mut self) {
        // An error means that it ended by itself.
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Process {
    /// Starts it without the capability of the daemon.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be started.
    pub fn start(mut command: Command) -> io::Result<(Self, ChildStdout, ChildStderr)> {
        // The set belongs to each thread, and a process inherits the one of its thread.
        let start = thread::spawn(move || {
            rustix::thread::clear_ambient_capability_set()?;
            command.spawn()
        });
        let started = start.join();
        let mut child = started.map_err(|_| io::Error::other("a thread ended"))??;
        let pipes = child.stdout.take().zip(child.stderr.take());
        let process = Self(child);
        let (output, errors) = pipes.ok_or_else(|| io::Error::other("it has no output"))?;
        Ok((process, output, errors))
    }

    /// Whether it ended well, after some time to do it.
    ///
    /// # Errors
    ///
    /// Fails if the system does not say how it ended.
    pub fn finish(&mut self) -> io::Result<bool> {
        let limit = Instant::now() + Duration::from_secs(2);
        loop {
            if let Some(status) = self.0.try_wait()? {
                return Ok(status.success());
            }
            if Instant::now() > limit {
                return Ok(false);
            }
            thread::sleep(TICK / 10);
        }
    }

    /// Asks it to end, so that it leaves its hardware well. One that does not obey in
    /// 2 seconds is killed.
    #[cfg(any(feature = "lora-sensors", feature = "radio-spectrum"))]
    pub fn end(mut self) {
        // It fails if the process already ended.
        let _ = kill_process(Pid::from_child(&self.0), Signal::TERM);
        let _ = self.finish();
    }
}

/// What a pipe has, or nothing if it has nothing yet. No bytes mean its end.
///
/// # Errors
///
/// Fails if it cannot be read.
pub fn read_soon<'a>(
    pipe: &mut (impl Read + AsFd),
    buffer: &'a mut [u8],
) -> io::Result<Option<&'a [u8]>> {
    let wait = Timespec {
        tv_sec: 0,
        tv_nsec: TICK.as_nanos() as _,
    };
    let mut ready = [PollFd::new(pipe, PollFlags::IN)];
    if poll(&mut ready, Some(&wait))? == 0 {
        return Ok(None);
    }
    let length = pipe.read(buffer)?;
    Ok(Some(&buffer[..length]))
}

/// The first lines of a pipe. The rest is read too, or the program would wait.
#[cfg(feature = "logic-analyzer")]
#[must_use]
pub fn collect(mut pipe: impl Read) -> String {
    let mut text = Vec::new();
    let _ = pipe.by_ref().take(MAX_TEXT).read_to_end(&mut text);
    let _ = io::copy(&mut pipe, &mut io::sink());
    let text = String::from_utf8_lossy(&text);
    let clean = |c: char| if c.is_control() { ' ' } else { c };
    let lines = text.lines().map(|line| line.chars().map(clean).collect());
    lines.collect::<Vec<String>>().join("\n")
}
