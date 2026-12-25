// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Runs the daemon on a private D-Bus bus that uses the packaged policy.

use std::{
    collections::HashSet,
    fs,
    io::{BufRead, BufReader, Read},
    path::Path,
    process::{Command, Output, Stdio},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use interpres::authorization;
use interpres_client::{
    API_VERSION, BUS_NAME, Capabilities, Client, DAEMON_INTERFACE, ErrorCode, FlagState,
    OBJECT_PATH, Version,
};
use interpres_testing::{Bus, POLICY, Process};
use zbus::{connection, interface};

const FLAGS: &str = include_str!("../../../packaging/config/flags.toml");
const DEADLINE: Duration = Duration::from_secs(20);

fn flags_file(bus: &Bus, text: &str) -> String {
    let path = bus.directory().join("flags.toml");
    fs::write(&path, text).expect("the flags are written");
    path.display().to_string()
}

fn command(bus: &Bus, flags: &str) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_interpres"));
    command
        .args(["--flags", flags, "--sessions"])
        .arg(bus.directory().join("sessions"))
        .env("DBUS_SYSTEM_BUS_ADDRESS", bus.address())
        .stderr(Stdio::piped());
    command
}

/// Starts the daemon and waits until it is ready.
fn daemon(bus: &Bus, flags: &str) -> Process {
    let mut child = command(bus, flags).spawn().expect("the daemon starts");
    let stderr = child.stderr.take().expect("its output is captured");
    let process = Process(child);
    let mut line = String::new();
    BufReader::new(stderr)
        .read_line(&mut line)
        .expect("the daemon prints a line");
    assert_eq!(line.trim(), "interpres: ready");
    process
}

/// Waits for a daemon that must stop by itself.
fn finish(mut command: Command) -> Output {
    let mut process = Process(command.spawn().expect("the daemon starts"));
    let started = Instant::now();
    let status = loop {
        if let Some(status) = process.0.try_wait().expect("its state is known") {
            break status;
        }
        assert!(started.elapsed() < DEADLINE, "the daemon did not stop");
        thread::sleep(Duration::from_millis(20));
    };
    let mut stderr = Vec::new();
    if let Some(mut output) = process.0.stderr.take() {
        output.read_to_end(&mut stderr).expect("its output is read");
    }
    Output {
        status,
        stdout: Vec::new(),
        stderr,
    }
}

fn state(capabilities: &Capabilities, name: &str) -> FlagState {
    let flag = capabilities.flags.iter().find(|flag| flag.name == name);
    flag.expect("the flag is reported").state
}

#[tokio::test]
async fn reports_versions_no_buses_and_every_flag() {
    let bus = Bus::start_for_current_user();
    let _daemon = daemon(&bus, "/nonexistent/flags.toml");
    let client = Client::with_connection(&bus.connect().await)
        .await
        .expect("the versions match");
    let capabilities = client.capabilities().await.expect("the daemon answers");

    assert_eq!(capabilities.api_version, API_VERSION);
    assert_eq!(capabilities.program_version, env!("CARGO_PKG_VERSION"));
    assert!(capabilities.bridges.is_empty() && capabilities.status.is_empty());
    assert_eq!(capabilities.flags.len(), 9);
}

#[tokio::test]
async fn the_file_changes_only_the_flags_that_it_names() {
    let bus = Bus::start_for_current_user();
    let _daemon = daemon(&bus, &flags_file(&bus, "net_api = true"));
    let client = Client::with_connection(&bus.connect().await)
        .await
        .expect("the versions match");
    let capabilities = client.capabilities().await.expect("the daemon answers");
    assert_eq!(state(&capabilities, "net_api"), FlagState::On);
    assert_eq!(state(&capabilities, "can_listen"), FlagState::Off);
}

#[test]
fn an_unknown_flag_stops_the_daemon() {
    let bus = Bus::start_for_current_user();
    let flags = flags_file(&bus, "machinery_tx = true");
    let output = finish(command(&bus, &flags));
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success());
    assert!(error.contains("`machinery_tx`"), "{error}");
    assert!(error.contains(&flags), "{error}");
}

#[test]
fn another_user_cannot_take_the_name() {
    // Root exists everywhere, and the tests never run as root.
    let bus = Bus::start("root");
    let output = finish(command(&bus, &flags_file(&bus, "")));
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success());
    assert!(error.contains("cannot publish the service"), "{error}");
}

#[test]
fn a_second_daemon_is_refused() {
    let bus = Bus::start_for_current_user();
    let flags = flags_file(&bus, "");
    let _daemon = daemon(&bus, &flags);
    assert!(!finish(command(&bus, &flags)).status.success());
}

#[test]
fn losing_the_bus_is_a_failure() {
    let bus = Bus::start_for_current_user();
    let mut daemon = daemon(&bus, &flags_file(&bus, ""));
    drop(bus);
    let started = Instant::now();
    let status = loop {
        if let Some(status) = daemon.0.try_wait().expect("its state is known") {
            break status;
        }
        assert!(started.elapsed() < DEADLINE, "the daemon did not stop");
        thread::sleep(Duration::from_millis(20));
    };
    assert!(
        !status.success(),
        "systemd restarts it only after a failure"
    );
}

#[tokio::test]
async fn opens_no_network_socket() {
    let bus = Bus::start_for_current_user();
    let daemon = daemon(&bus, &flags_file(&bus, ""));
    let client = Client::with_connection(&bus.connect().await)
        .await
        .expect("the versions match");
    client.capabilities().await.expect("the daemon answers");

    let process = Path::new("/proc").join(daemon.0.id().to_string());
    let sockets: HashSet<String> = fs::read_dir(process.join("fd"))
        .expect("its descriptors are visible")
        .filter_map(|entry| fs::read_link(entry.ok()?.path()).ok())
        .filter_map(|link| {
            let link = link.to_str()?.to_owned();
            Some(link.strip_prefix("socket:[")?.strip_suffix(']')?.to_owned())
        })
        .collect();
    assert!(!sockets.is_empty(), "at least the D-Bus socket is open");

    let unix = fs::read_to_string(process.join("net/unix")).expect("the socket table is visible");
    let unix: HashSet<&str> = unix
        .lines()
        .filter_map(|line| line.split_whitespace().nth(6))
        .collect();
    // Notices of connected devices come from the kernel.
    let netlink = fs::read_to_string(process.join("net/netlink")).expect("the table is visible");
    let netlink = netlink
        .lines()
        .filter_map(|line| line.split_whitespace().nth(9));
    let unix: HashSet<&str> = unix.into_iter().chain(netlink).collect();
    for socket in &sockets {
        assert!(
            unix.contains(socket.as_str()),
            "socket {socket} is not local"
        );
    }
}

#[tokio::test]
async fn a_missing_daemon_is_reported_as_such() {
    let bus = Bus::start_for_current_user();
    let error = Client::with_connection(&bus.connect().await)
        .await
        .expect_err("there is no daemon");
    assert_eq!(error.code, ErrorCode::DaemonUnavailable, "{error}");
}

struct FutureDaemon {
    other_calls: Arc<AtomicUsize>,
}

#[interface(name = "eco.interpres.Daemon")]
impl FutureDaemon {
    fn get_api_version(&self) -> Version {
        Version {
            major: API_VERSION.major + 1,
            minor: 0,
        }
    }

    fn get_capabilities(&self) {
        self.other_calls.fetch_add(1, Ordering::SeqCst);
    }
}

#[tokio::test]
async fn another_major_version_is_refused_before_any_operation() {
    let bus = Bus::start_for_current_user();
    let other_calls = Arc::new(AtomicUsize::new(0));
    let daemon = FutureDaemon {
        other_calls: Arc::clone(&other_calls),
    };
    let _server = connection::Builder::address(bus.address())
        .serve_at(OBJECT_PATH, daemon)
        .name(BUS_NAME)
        .build()
        .await
        .expect("the fake daemon starts");

    let error = Client::with_connection(&bus.connect().await)
        .await
        .expect_err("the versions differ");
    assert_eq!(error.code, ErrorCode::IncompatibleVersion);
    let theirs = format!("API {}.0", API_VERSION.major + 1);
    assert!(
        error.message.contains(&format!("API {API_VERSION}")),
        "{error}"
    );
    assert!(error.message.contains(&theirs), "{error}");
    assert_eq!(other_calls.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn names_agree() {
    // The real daemon answers under the constants...
    let bus = Bus::start_for_current_user();
    let _daemon = daemon(&bus, &flags_file(&bus, FLAGS));
    let reply = bus
        .connect()
        .await
        .call_method(
            Some(BUS_NAME),
            OBJECT_PATH,
            Some(DAEMON_INTERFACE),
            "GetApiVersion",
            &(),
        )
        .await
        .expect("the daemon uses the constants");
    let version: Version = reply.body().deserialize().expect("it is a version");
    assert_eq!(version, API_VERSION);

    // ...which follow the bus name, like the files in `packaging/`.
    assert_eq!(OBJECT_PATH, format!("/{}", BUS_NAME.replace('.', "/")));
    assert!(DAEMON_INTERFACE.starts_with(&format!("{BUS_NAME}.")));
    assert!(POLICY.contains(&format!("own=\"{BUS_NAME}\"")));
    assert!(POLICY.contains(&format!("send_destination=\"{BUS_NAME}\"")));
    let unit = include_str!("../../../packaging/systemd/interpres.service");
    assert!(unit.contains(&format!("BusName={BUS_NAME}\n")));
    for action in [
        authorization::READ,
        authorization::WRITE,
        authorization::MODBUS_READ,
    ] {
        assert!(action.starts_with(&format!("{BUS_NAME}.")));
    }
}

#[test]
fn packaged_flags_document_every_default() {
    let documented: String = FLAGS
        .lines()
        .filter_map(|line| line.strip_prefix('#'))
        .filter(|line| line.contains(" = ") && !line.starts_with(' '))
        .map(|line| format!("{line}\n"))
        .collect();
    assert_eq!(documented.lines().count(), 9);
    let bus = Bus::start_for_current_user();
    drop(daemon(&bus, &flags_file(&bus, &documented)));
}
