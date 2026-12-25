// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Lets polkit ask for confirmations in this terminal.

use std::{
    io::{self, IsTerminal, Read},
    process::{Child, Command, Stdio},
};

/// A running text agent. It stops when dropped.
pub struct Agent(Child);

impl Agent {
    /// Starts an agent for this process. There is none without a terminal, and polkit
    /// prefers a graphical one if it exists.
    pub fn start() -> Option<Self> {
        if !io::stdin().is_terminal() {
            return None;
        }
        // polkit takes no agent for a D-Bus name, only for a process or a session.
        let process = std::process::id().to_string();
        let mut child = Command::new("pkttyagent")
            .args(["--fallback", "--notify-fd=1", "--process", &process])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let ready = child.stdout.take();
        let agent = Self(child);
        // It closes this pipe once polkit knows it, or when it fails.
        ready?.read_to_end(&mut Vec::new()).ok()?;
        Some(agent)
    }
}

impl Drop for Agent {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
