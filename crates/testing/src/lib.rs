// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! A private D-Bus bus with the packaged policy and fake devices, for tests.

// A permissive crate cannot depend on this one, so the file is there.
mod bluez;
#[path = "../../interpres-decoders/src/speed/misread.rs"]
mod misread;
mod network_manager;
mod polkit;
mod signals;
mod sysfs;

use std::{
    fs,
    io::{BufRead, BufReader},
    path::Path,
    process::{Child, Command, Stdio},
};

use tempfile::TempDir;
use zbus::{Connection, connection};

pub use bluez::Bluez;
pub use misread::misread;
pub use network_manager::{AccessPoint, NetworkManager};
pub use polkit::{Answer, Polkit};
pub use signals::Signals;
pub use sysfs::Sysfs;

/// The policy file that will be installed.
pub const POLICY: &str = include_str!("../../../packaging/dbus/eco.interpres.conf");

/// A program that answers like `sigrok-cli`.
pub const SIGROK: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/programs/sigrok-cli");
/// A program that answers like `rtl_test`, `rtl_power` or `rtl_433`, by its name.
pub const RTL_SDR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/programs/rtl-sdr");
/// A program that answers like `interpres-lora-reader`, with nodes that are made up.
pub const LORA_READER: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/programs/lora-reader");

/// Stops the process when the test ends, even if it fails.
pub struct Process(pub Child);

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// A running bus. It stops when dropped.
pub struct Bus {
    address: String,
    directory: TempDir,
    _daemon: Process,
}

#[allow(clippy::missing_panics_doc, reason = "tests fail by panicking")]
impl Bus {
    /// Starts a bus where `owner` replaces the `interpres` user in the policy.
    #[must_use]
    pub fn start(owner: &str) -> Self {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let policy = POLICY.replace("user=\"interpres\"", &format!("user=\"{owner}\""));
        assert!(policy.contains(&format!("user=\"{owner}\"")));
        fs::write(directory.path().join("policy.conf"), policy).expect("the policy is written");
        // The same default rules as a system bus: nobody owns names or sends
        // method calls unless a policy allows it.
        let config = format!(
            r#"<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <type>system</type>
  <listen>unix:path={}/bus</listen>
  <auth>EXTERNAL</auth>
  <policy context="default">
    <allow user="*"/>
    <deny own="*"/>
    <deny send_type="method_call"/>
    <allow send_type="signal"/>
    <allow send_requested_reply="true" send_type="method_return"/>
    <allow send_requested_reply="true" send_type="error"/>
    <allow receive_type="method_call"/>
    <allow receive_type="method_return"/>
    <allow receive_type="error"/>
    <allow receive_type="signal"/>
    <allow send_destination="org.freedesktop.DBus"/>
    <allow own="org.bluez"/>
    <allow own="org.freedesktop.NetworkManager"/>
    <allow send_destination="org.freedesktop.NetworkManager"/>
    <allow send_destination="org.bluez"/>
    <allow own="org.freedesktop.PolicyKit1"/>
    <allow send_destination="org.freedesktop.PolicyKit1"/>
  </policy>
  <include>policy.conf</include>
</busconfig>"#,
            directory.path().display()
        );
        let config_path = directory.path().join("bus.conf");
        fs::write(&config_path, config).expect("the bus configuration is written");

        let mut daemon = Command::new("dbus-daemon")
            .arg("--nofork")
            .arg("--print-address")
            .arg(format!("--config-file={}", config_path.display()))
            .stdout(Stdio::piped())
            .spawn()
            .expect("dbus-daemon is installed");
        let stdout = daemon.stdout.take().expect("its output is captured");
        let daemon = Process(daemon);
        let mut address = String::new();
        BufReader::new(stdout)
            .read_line(&mut address)
            .expect("dbus-daemon prints its address");
        assert!(!address.trim().is_empty(), "dbus-daemon did not start");
        Self {
            address: address.trim().into(),
            directory,
            _daemon: daemon,
        }
    }

    /// Starts a bus where the current user may own the daemon's name.
    #[must_use]
    pub fn start_for_current_user() -> Self {
        Self::start(&rustix::process::getuid().as_raw().to_string())
    }

    #[must_use]
    pub fn address(&self) -> &str {
        &self.address
    }

    /// Temporary directory that lives as long as the bus.
    #[must_use]
    pub fn directory(&self) -> &Path {
        self.directory.path()
    }

    pub async fn connect(&self) -> Connection {
        connection::Builder::address(self.address.as_str())
            .build()
            .await
            .expect("the bus accepts clients")
    }
}
