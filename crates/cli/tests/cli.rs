// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Runs the real program against the daemon's service on a private bus.

use std::{
    io::{BufRead, BufReader, Read as _, Write as _},
    net::{TcpListener, UdpSocket},
    process::{Command, Output, Stdio},
    sync::Arc,
};

use interpres::{
    flags,
    hardware::{Adapters, Hardware},
    logic::Source,
    operations::Operator,
    remote::Place,
    service::Service,
    sessions::Recorder,
    sim::{
        AdcInput, AirTraffic, CanBus, Flash, GpioChip, I2cBus, InfraredDevice, OneWireLine,
        SerialLine, SpiBus, adapters,
    },
};
use interpres_client::ReceptionErrors;
use interpres_decoders::modbus;
use interpres_testing::{
    AccessPoint, Answer, Bluez, Bus, LORA_READER, NetworkManager, Polkit, Process, RTL_SDR, SIGROK,
    Sysfs, misread,
};
use serde_json::{Value, json};
use tokio::sync::mpsc::{self, Sender};
use zbus::connection;

/// Runs the daemon's service with a fake device tree. Dropping the sender stops it.
async fn serve(bus: &Bus, sysfs: &Sysfs) -> Sender<()> {
    serve_with(bus, sysfs, &I2cBus::new()).await.0
}

async fn serve_with(bus: &Bus, sysfs: &Sysfs, i2c: &I2cBus) -> (Sender<()>, Polkit) {
    serve_adapters(bus, sysfs, i2c.adapters()).await
}

async fn serve_adapters(bus: &Bus, sysfs: &Sysfs, adapters: Adapters) -> (Sender<()>, Polkit) {
    serve_flags(bus, sysfs, adapters, "").await
}

async fn serve_flags(
    bus: &Bus,
    sysfs: &Sysfs,
    adapters: Adapters,
    flags: &str,
) -> (Sender<()>, Polkit) {
    let polkit = Polkit::start(bus).await;
    let path = bus.directory().join("flags.toml");
    std::fs::write(&path, flags).expect("the flags are written");
    let flags = flags::load(&path).expect("they are valid");
    let (sender, changes) = mpsc::channel(1);
    let hardware = Hardware {
        sysfs: sysfs.path().into(),
        changes,
        adapters,
    };
    let recorder = Recorder::new(bus.directory().join("sessions")).expect("it works");
    let builder = connection::Builder::address(bus.address());
    let service = Service::start(builder, flags, hardware, Operator::new(recorder))
        .await
        .expect("the service starts");
    tokio::spawn(service.run());
    (sender, polkit)
}

/// The example of the datasheet, in a chip that is asleep.
fn add_bme280(i2c: &I2cBus, address: u8, identity: u8) {
    let calibration = [
        0x70, 0x6b, 0x43, 0x67, 0x18, 0xfc, 0x7d, 0x8e, 0x43, 0xd6, 0xd0, 0x0b, 0x27, 0x0b, 0x8c,
        0x00, 0xf9, 0xff, 0x8c, 0x3c, 0xf8, 0xc6, 0x70, 0x17, 0x00, 0x4b,
    ];
    i2c.add(
        address,
        &[
            (0xd0, &[identity]),
            (0x88, &calibration),
            (0xe1, &[0x72, 0x01, 0x00, 0x13, 0x29, 0x03, 0x1e]),
            (0xf7, &[0x65, 0x5a, 0xc0, 0x7e, 0xed, 0x00, 0x6d, 0x60]),
        ],
    );
}

/// Runs the program with lines as its input.
async fn cli_with_lines(address: &str, arguments: &[&str], lines: &str) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_interpres-cli"));
    command
        .args(arguments)
        .env("DBUS_SYSTEM_BUS_ADDRESS", address);
    with_lines(command, lines).await
}

async fn with_lines(mut command: Command, lines: &str) -> Output {
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let lines = lines.to_owned();
    let run = move || {
        let mut child = command.spawn().expect("the program runs");
        let mut input = child.stdin.take().expect("it is piped");
        input.write_all(lines.as_bytes()).expect("it reads");
        drop(input);
        child.wait_with_output().expect("it ends")
    };
    tokio::task::spawn_blocking(run)
        .await
        .expect("it does not panic")
}

async fn cli(address: &str, arguments: &[&str]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_interpres-cli"));
    command
        .args(arguments)
        .env("DBUS_SYSTEM_BUS_ADDRESS", address);
    // The service runs in this process, so it must not be blocked.
    tokio::task::spawn_blocking(move || command.output().expect("the program runs"))
        .await
        .expect("it does not panic")
}

fn stdout(output: &Output) -> &str {
    std::str::from_utf8(&output.stdout).expect("it is text")
}

fn stderr(output: &Output) -> &str {
    std::str::from_utf8(&output.stderr).expect("it is text")
}

fn parse(output: &Output) -> Value {
    serde_json::from_str(stdout(output)).expect("standard output is JSON")
}

#[tokio::test]
async fn a_running_daemon_is_reported() {
    let bus = Bus::start_for_current_user();
    let _service = serve(&bus, &Sysfs::new()).await;
    let version = env!("CARGO_PKG_VERSION");

    let output = cli(bus.address(), &["status"]).await;
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout(&output),
        format!("Interpres {version} is running (API 1.0)\n")
    );

    let output = cli(bus.address(), &["status", "--json"]).await;
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        parse(&output),
        json!({ "schema": 1, "result": {
            "running": true,
            "api_version": { "major": 1, "minor": 0 },
            "program_version": version,
            "power_warnings": [],
        }})
    );

    let output = cli(bus.address(), &["--json", "capabilities"]).await;
    let value = parse(&output);
    assert_eq!(value["schema"], 1);
    assert_eq!(value["result"]["bridges"], json!([]));
    assert_eq!(value["result"]["status"], json!([]));
    assert_eq!(value["result"]["flags"][3]["name"], "ble_capture");

    let output = cli(bus.address(), &["capabilities"]).await;
    assert!(stdout(&output).contains("Buses\n  none\n"));
    assert!(stdout(&output).contains("net_api         off\n"));
}

#[tokio::test]
async fn a_stopped_daemon_has_its_own_code_and_advice() {
    let bus = Bus::start_for_current_user();
    let output = cli(bus.address(), &["status"]).await;
    assert_eq!(output.status.code(), Some(3));
    assert_eq!(stdout(&output), "");
    assert!(stderr(&output).contains("systemctl start interpres"));

    let output = cli(bus.address(), &["status", "--json"]).await;
    assert_eq!(output.status.code(), Some(3));
    let error = &parse(&output)["error"];
    assert_eq!(error["code"], "daemon_unavailable");
    assert_eq!(error["bus"], Value::Null);
    assert!(error["message"].is_string() && error["action"].is_string());
}

#[tokio::test]
async fn an_unreachable_bus_is_a_connection_error() {
    let output = cli("unix:path=/nonexistent/bus", &["status"]).await;
    assert_eq!(output.status.code(), Some(3), "{}", stderr(&output));
}

#[tokio::test]
async fn invalid_commands_never_contact_the_daemon() {
    // Contacting this address would end with the connection code.
    let address = "unix:path=/nonexistent/bus";
    for arguments in [&["explode"][..], &[], &["status", "--wrong"]] {
        let output = cli(address, arguments).await;
        assert_eq!(output.status.code(), Some(2), "{arguments:?}");
        assert_eq!(stdout(&output), "");
    }
    let output = cli(address, &["explode", "--json"]).await;
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(parse(&output)["error"]["code"], "usage");
}

#[tokio::test]
async fn help_lists_the_exit_codes() {
    let output = cli("", &["--help"]).await;
    assert_eq!(output.status.code(), Some(0));
    assert!(stdout(&output).contains("Exit codes:\n  0  Success\n"));
}

#[tokio::test]
async fn bridges_are_listed_with_buses_and_limits() {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_mcp2221("1-2", None, 8);
    let _service = serve(&bus, &sysfs).await;

    let output = cli(bus.address(), &["bridges"]).await;
    let text = stdout(&output);
    assert!(text.starts_with("mcp2221-usb1-2\n  MCP2221, USB 04d8:00dd on port 1-2\n"));
    assert!(text.contains("mcp2221-usb1-2/i2c"), "{text}");
    assert!(text.contains("400 kHz, fixed (driver)"), "{text}");
    assert!(text.contains("unmeasured\n"), "{text}");

    let output = cli(bus.address(), &["bridges", "--json"]).await;
    let bridge = &parse(&output)["result"][0];
    assert_eq!(bridge["buses"][0]["node"], "i2c-8");
    assert_eq!(bridge["limits"][0]["source"], "driver");

    let output = cli(bus.address(), &["capabilities", "--json"]).await;
    assert_eq!(
        parse(&output)["result"]["bridges"][0]["buses"][3]["protocol"],
        "uart"
    );
    let output = cli(bus.address(), &["capabilities"]).await;
    let text = stdout(&output);
    assert!(
        text.contains("  mcp2221-usb1-2/i2c              free\n"),
        "{text}"
    );
}

#[tokio::test]
async fn a_usb_power_problem_is_in_the_status() {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_mcp2221("1-2", None, 8);
    sysfs.overcurrent("usb1", 2, 0);
    let service = serve(&bus, &sysfs).await;
    sysfs.overcurrent("usb1", 2, 1);
    service.send(()).await.expect("the service runs");
    let text = loop {
        let output = cli(bus.address(), &["status"]).await;
        if stdout(&output).contains("WARNING") {
            break stdout(&output).to_owned();
        }
    };
    for part in [
        "too much current in the USB port 1-2 at 20",
        "may be affected: mcp2221-usb1-2",
        "Disconnect the circuit and use a powered hub",
    ] {
        assert!(text.contains(part), "{text}");
    }
    let output = cli(bus.address(), &["status", "--json"]).await;
    let warnings = &parse(&output)["result"]["power_warnings"];
    assert_eq!(warnings[0]["port"], "1-2");
    assert_eq!(warnings[0]["events"], 1);
}

#[tokio::test]
async fn watch_shows_changes_and_ends_with_the_daemon() {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_mcp2221("1-2", None, 8);
    let service = serve(&bus, &sysfs).await;

    let mut child = Command::new(env!("CARGO_BIN_EXE_interpres-cli"))
        .args(["watch", "--json"])
        .env("DBUS_SYSTEM_BUS_ADDRESS", bus.address())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("the program runs");
    let stdout = BufReader::new(child.stdout.take().expect("it is captured"));
    let mut process = Process(child);
    let (sender, mut lines) = mpsc::unbounded_channel();
    std::thread::spawn(move || {
        for line in stdout.lines() {
            let _ = sender.send(line.expect("it is text"));
        }
    });
    let mut next = async || {
        let line = lines.recv().await.expect("there is another line");
        let value: Value = serde_json::from_str(&line).expect("each line is JSON");
        let change = &value["result"];
        (change["kind"].clone(), change["bridge"]["id"].clone())
    };
    assert_eq!(next().await, (json!("connected"), json!("mcp2221-usb1-2")));

    sysfs.plug_cp2112("1-3", None, 9);
    service.send(()).await.expect("the service runs");
    assert_eq!(next().await, (json!("connected"), json!("cp2112-usb1-3")));

    sysfs.overcurrent("usb1", 3, 1);
    service.send(()).await.expect("the service runs");
    assert_eq!(next().await.0, json!("overcurrent"));

    sysfs.unplug("1-3");
    service.send(()).await.expect("the service runs");
    assert_eq!(
        next().await,
        (json!("disconnected"), json!("cp2112-usb1-3"))
    );

    drop(service);
    let status = tokio::task::spawn_blocking(move || process.0.wait())
        .await
        .expect("it does not panic")
        .expect("its state is known");
    assert_eq!(status.code(), Some(3));
}

#[tokio::test]
async fn sessions_are_opened_listed_and_closed() {
    let bus = Bus::start_for_current_user();
    let _service = serve(&bus, &Sysfs::new()).await;
    let run = async |arguments: &[&str]| cli(bus.address(), arguments).await;

    assert_eq!(stdout(&run(&["session", "list"]).await), "No sessions\n");
    let output = run(&["session", "close"]).await;
    assert_eq!(stdout(&output), "No session was open\n");
    let output = run(&["session", "open", "Client A"]).await;
    assert!(stdout(&output).contains("open"), "{}", stdout(&output));
    assert!(stdout(&output).contains("Client A"));
    let output = run(&["session", "open", "Client B"]).await;
    assert_eq!(output.status.code(), Some(2));
    let output = run(&["session", "close", "--json"]).await;
    assert_eq!(parse(&output)["result"][0]["state"], "closed");
    let output = run(&["session", "list", "--json"]).await;
    assert_eq!(parse(&output)["result"][0]["name"], "Client A");
    let output = run(&["session", "show"]).await;
    let text = stdout(&output);
    assert!(text.contains("Client A") && text.contains("Opened by      interpres-cli (PID "));
    let output = run(&["session", "show", "--json"]).await;
    assert_eq!(parse(&output)["result"]["format"], 2);
    let output = run(&["session", "show", "nothing"]).await;
    assert_ne!(output.status.code(), Some(0));
}

/// Commands of a document with the output that it shows for each one.
fn documented(document: &str) -> Vec<(Vec<&str>, &str)> {
    document
        .split("```console\n$ interpres-cli ")
        .skip(1)
        .map(|rest| {
            let (example, _) = rest.split_once("```").expect("the block ends");
            let (command, output) = example.split_once('\n').expect("it shows an output");
            (command.split(' ').collect(), output)
        })
        .collect()
}

#[tokio::test]
async fn the_documents_show_the_real_output() {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_mcp2221("1-2", Some("0001"), 8);
    let (i2c, chip, adc) = (I2cBus::new(), GpioChip::new(4), AdcInput::default());
    add_bme280(&i2c, 0x76, 0x60);
    adc.set(0, 731, Some(2.0));
    adc.set(1, 731, Some(1.0));
    let line = SerialLine::new();
    line.answer(b"version\r", b"U-Boot 2024.01\r\n");
    let mut adapters = adapters(&i2c, &chip, &adc);
    let port = line.clone();
    adapters.uart = Arc::new(move |_| port.adapter());
    let _service = serve_adapters(&bus, &sysfs, adapters).await;

    for (document, count) in [
        (include_str!("../../../docs/protocols/i2c.md"), 7),
        (include_str!("../../../docs/protocols/gpio.md"), 3),
        (include_str!("../../../docs/protocols/adc.md"), 3),
        (include_str!("../../../docs/protocols/uart.md"), 2),
        (include_str!("../../../docs/guide/find-an-i2c-sensor.md"), 2),
        (
            include_str!("../../../docs/guide/read-a-serial-console.md"),
            2,
        ),
    ] {
        // It says it once.
        line.greet(b"ST,+00012.5 kg\r\n");
        let examples = documented(document);
        assert_eq!(examples.len(), count);
        for (arguments, expected) in examples {
            // They need other chips: `chips_without_an_identifier…` compares them.
            if ["ina219", "ads1115"]
                .iter()
                .any(|own| arguments.contains(own))
            {
                continue;
            }
            let output = cli(bus.address(), &arguments).await;
            let error = stderr(&output);
            assert_eq!(stdout(&output), expected, "{arguments:?} {error}");
        }
    }
    assert!(chip.outputs().is_empty());
}

#[tokio::test]
async fn i2c_results_and_errors_are_available_as_json() {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_mcp2221("1-2", Some("0001"), 8);
    let i2c = I2cBus::new();
    i2c.add(0x50, &[(0x0102, &[0xab])]);
    let _service = serve_with(&bus, &sysfs, &i2c).await;
    let name = "mcp2221-0001/i2c";
    let run = async |arguments: &[&str]| cli(bus.address(), arguments).await;

    let output = run(&["i2c", "scan", name, "--json"]).await;
    assert_eq!(parse(&output)["result"]["present"], json!([0x50]));
    let wide = [
        "i2c", "read", name, "80", "-r", "0x0102", "--wide", "--json",
    ];
    let result = &parse(&run(&wide).await)["result"];
    assert_eq!(*result, json!({ "data": "ab", "method": "raw" }));

    let output = run(&["i2c", "read", name, "0x20", "--json"]).await;
    assert_eq!(output.status.code(), Some(5));
    assert_eq!(parse(&output)["error"]["code"], "no_response");
    let output = run(&["i2c", "read", name, "0x20", "-n", "9000"]).await;
    assert_eq!(output.status.code(), Some(2));
    let output = run(&["i2c", "read", name, "0x176"]).await;
    assert_eq!(output.status.code(), Some(2));
    let output = run(&["i2c", "scan", "i2c-0"]).await;
    assert!(
        stderr(&output).contains("no such bus"),
        "{}",
        stderr(&output)
    );
}

#[tokio::test]
async fn i2c_writes_explain_what_is_missing() {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_mcp2221("1-2", Some("0001"), 8);
    let i2c = I2cBus::new();
    i2c.add(0x50, &[]);
    let (_service, polkit) = serve_with(&bus, &sysfs, &i2c).await;
    let write = async |more: &[&str]| {
        let command = [
            "i2c",
            "write",
            "mcp2221-0001/i2c",
            "0x50",
            "-r",
            "1",
            "0xab",
        ];
        cli(bus.address(), &[&command, more].concat()).await
    };

    let output = write(&["--memory"]).await;
    assert_eq!(output.status.code(), Some(2));
    assert!(
        stderr(&output).contains("--voltage 3.3"),
        "{}",
        stderr(&output)
    );
    let output = write(&["--voltage", "3.3"]).await;
    assert_eq!(output.status.code(), Some(2));
    assert!(stderr(&output).contains("--memory"), "{}", stderr(&output));
    polkit.answer(Answer::NoAgent);
    let output = write(&["--voltage", "3.3", "--memory"]).await;
    assert_eq!(output.status.code(), Some(4));
    assert_eq!(i2c.log(), Vec::<String>::new());

    polkit.answer(Answer::Allow);
    let output = write(&["--voltage", "5", "--memory", "--verify", "--json"]).await;
    let expected = json!({ "written": "ab", "verified": true });
    assert_eq!(parse(&output)["result"], expected);
    assert_eq!(i2c.log().len(), 2);
}

/// `script` gives the program a terminal, and `pkttyagent` is the real one.
#[tokio::test]
async fn a_text_agent_is_registered_in_a_terminal() {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_mcp2221("1-2", Some("0001"), 8);
    let i2c = I2cBus::new();
    i2c.add(0x76, &[]);
    let (_service, polkit) = serve_with(&bus, &sysfs, &i2c).await;
    let command = format!(
        "{} i2c write mcp2221-0001/i2c 0x76 0xf4 --voltage 3.3",
        env!("CARGO_BIN_EXE_interpres-cli")
    );
    let mut script = Command::new("script");
    script
        .args(["--quiet", "--return", "--command", &command, "/dev/null"])
        .env("DBUS_SYSTEM_BUS_ADDRESS", bus.address())
        // `script` would use the account's shell, which may not allow logins.
        .env("SHELL", "/bin/sh")
        .stdin(Stdio::null());
    let output = tokio::task::spawn_blocking(move || script.output().expect("it runs"))
        .await
        .expect("it does not panic");
    assert_eq!(output.status.code(), Some(0), "{}", stdout(&output));
    assert_eq!(polkit.agents(), 1);
}

#[tokio::test]
async fn gpio_and_adc_results_are_available_as_json() {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_mcp2221("1-2", Some("0001"), 8);
    let (chip, adc) = (GpioChip::new(4), AdcInput::default());
    chip.drive(1, true);
    adc.set(0, 1023, None);
    let _service = serve_adapters(&bus, &sysfs, adapters(&I2cBus::new(), &chip, &adc)).await;
    let gpio = "mcp2221-0001/gpio";
    let run = async |arguments: &[&str]| cli(bus.address(), arguments).await;

    let output = run(&["gpio", "list", gpio, "--json"]).await;
    assert_eq!(parse(&output)["result"][3]["direction"], "input");
    let output = run(&["gpio", "get", gpio, "1", "--json"]).await;
    assert_eq!(parse(&output)["result"], json!({ "line": 1, "high": true }));
    let set = [
        "gpio",
        "set",
        gpio,
        "0",
        "high",
        "--voltage",
        "5",
        "--hold",
        "0",
        "--json",
    ];
    let output = run(&set).await;
    let states: Vec<Value> = stdout(&output)
        .lines()
        .map(|line| serde_json::from_str(line).expect("each line is JSON"))
        .collect();
    assert_eq!(states[0]["result"]["state"], "output");
    assert_eq!(states[1]["result"]["state"], "input");
    let output = run(&["gpio", "watch", gpio, "1"]).await;
    assert_eq!(output.status.code(), Some(2));
    assert!(stderr(&output).contains("--every"), "{}", stderr(&output));

    let output = run(&["adc", "read", "mcp2221-0001/adc", "0", "--json"]).await;
    let reading = &parse(&output)["result"];
    assert_eq!(
        (&reading["raw"], &reading["saturated"]),
        (&json!(1023), &json!(true))
    );
    assert_eq!(
        (&reading["millivolts"], &reading["scale_mv"]),
        (&Value::Null, &Value::Null)
    );
}

#[tokio::test]
async fn the_infrared_document_shows_the_real_output() {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_infrared("1-2", Some("0001"), 0);
    let device = InfraredDevice::default();
    let mut button = vec![9000, 4500];
    button.extend([560, 1690].repeat(32));
    button.push(560);
    device.press(&button);
    device.press(&[9000, 2250, 560]);
    let transceiver = device.clone();
    let mut adapters = I2cBus::new().adapters();
    adapters.infrared = Arc::new(move |_| Box::new(transceiver.clone()));
    let _service = serve_flags(&bus, &sysfs, adapters, "ir = true").await;

    let directory = tempfile::tempdir().expect("there is space");
    let run = async |arguments: &[&str]| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_interpres-cli"));
        command
            .args(arguments)
            .current_dir(directory.path())
            .env("DBUS_SYSTEM_BUS_ADDRESS", bus.address());
        with_lines(command, "").await
    };
    let examples = documented(include_str!("../../../docs/protocols/infrared.md"));
    assert_eq!(examples.len(), 4);
    for (arguments, expected) in examples {
        let output = run(&arguments).await;
        assert_eq!(stdout(&output), expected, "{}", stderr(&output));
    }
    assert_eq!(device.sent(), [(button, 38_000)]);
    let output = run(&["ir", "send", "mceusb-0001/ir", "cut.ir"]).await;
    assert_eq!(output.status.code(), Some(2));
    assert!(
        stderr(&output).contains("incomplete"),
        "{}",
        stderr(&output)
    );
    // A file that exists is never replaced, and one without a code does not stay.
    let output = run(&["ir", "record", "mceusb-0001/ir", "tv-power.ir"]).await;
    assert_eq!(output.status.code(), Some(2));
    let output = run(&["ir", "record", "mceusb-0001/ir", "none.ir"]).await;
    assert_eq!(output.status.code(), Some(5));
    assert!(!directory.path().join("none.ir").exists());
    assert_eq!(device.sent().len(), 1);
}

#[tokio::test]
async fn the_interactive_document_shows_the_real_output() {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_mcp2221("1-2", Some("0001"), 8);
    let i2c = I2cBus::new();
    add_bme280(&i2c, 0x76, 0x60);
    let _service = serve_with(&bus, &sysfs, &i2c).await;

    let document = include_str!("../../../docs/cli-syntax.md");
    let session = document.split("```console\n").nth(1).expect("it exists");
    let session = session.split("```").next().expect("it ends");
    let (mut lines, mut expected) = (String::new(), String::new());
    for line in session.lines() {
        match line.split_once("> ") {
            Some((_, entered)) => lines += &format!("{entered}\n"),
            None => expected += &format!("{line}\n"),
        }
    }
    let arguments = ["interactive", "mcp2221-0001/i2c"];
    let output = cli_with_lines(bus.address(), &arguments, &lines).await;
    assert_eq!(stdout(&output), expected, "{}", stderr(&output));
    assert_eq!(output.status.code(), Some(0));
}

#[tokio::test]
async fn interactive_failures_send_nothing_and_do_not_end_it() {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_mcp2221("1-2", Some("0001"), 8);
    let i2c = I2cBus::new();
    add_bme280(&i2c, 0x76, 0x60);
    let (_service, polkit) = serve_with(&bus, &sysfs, &i2c).await;
    let run = async |lines: &str| {
        let arguments = ["interactive", "mcp2221-0001/i2c"];
        cli_with_lines(bus.address(), &arguments, lines).await
    };

    let output = run("[0x76 0x00\n[0xEC r:1]\n[0x76 0xf4 0x27]\n").await;
    assert_eq!(output.status.code(), Some(2));
    let errors = stderr(&output);
    assert!(
        errors.contains("  [0x76 0x00\n            ^ `]` is missing"),
        "{errors}"
    );
    assert!(errors.contains("7-bit equivalent is 0x76"), "{errors}");
    assert!(errors.contains("voltage"), "{errors}");
    assert_eq!(i2c.log(), Vec::<String>::new());

    polkit.answer(Answer::Decline);
    let output = run("voltage 3.3\n[0x76 0xf4 0x27]\n[0x76 0xf4 0x27 r]\n[0x76 0xf4 r]\n").await;
    assert_eq!(output.status.code(), Some(4));
    assert_eq!(stdout(&output), "00\n");
    assert_eq!(i2c.log().len(), 1);

    // Without a bus, a failure does not leave the previous one in use.
    let output = run("use mcp2221-0001/spi\n[0x76 0xf4 r]\nhelp\n").await;
    assert!(stderr(&output).contains("needs an i2c or spi bus"));
    assert!(stdout(&output).contains("use BUS"));
    assert_eq!(i2c.log().len(), 1);
}

#[tokio::test]
async fn spi_transfers_are_authorized_and_promise_nothing() {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_spi("1-5", Some("0001"), 0, 2);
    let spi = SpiBus::flash([0xef, 0x40, 0x18], &[0x11, 0x22]);
    let (_service, polkit) = serve_adapters(&bus, &sysfs, spi.adapters()).await;
    let run = async |more: &[&str]| {
        let arguments = ["spi", "transfer", "simulated-0001/spi"];
        cli(bus.address(), &[&arguments, more].concat()).await
    };

    let output = run(&["0x9f", "--read", "3"]).await;
    assert_eq!(output.status.code(), Some(2), "{}", stderr(&output));
    assert!(stderr(&output).contains("--voltage"), "{}", stderr(&output));
    assert_eq!((polkit.confirmations().len(), spi.log().len()), (0, 0));

    let output = run(&["0x9f", "--read", "3", "--voltage", "3.3"]).await;
    assert_eq!(
        stdout(&output),
        "ef 40 18\n4 bytes transferred. SPI does not tell whether a chip answered.\n"
    );
    assert_eq!(polkit.confirmations().len(), 1);
    assert_eq!(spi.log(), ["mode 0 [9f, ff, ff, ff]"]);

    let clock = ["0x9f", "0", "--voltage", "3.3", "--clock", "10000000"];
    let output = run(&[&clock[..], &["--json"]].concat()).await;
    let expected = json!({
        "data": "ffef",
        "received": "ffef",
        "clock": {
            "requested_hz": 10_000_000, "accepted_hz": 10_000_000, "effective": "unmeasured",
        },
    });
    assert_eq!(parse(&output)["result"], expected);

    // Nothing reaches the bus when it cannot be done, nor when it is declined.
    let sent = spi.log().len();
    for (option, reason) in [
        (["--mode", "1"], "modes 0, 3"),
        (["--clock", "90000000"], "90 MHz is not available"),
    ] {
        let output = run(&[&["0x9f", "--voltage", "3.3"], &option[..]].concat()).await;
        assert!(stderr(&output).contains(reason), "{}", stderr(&output));
    }
    polkit.answer(Answer::Decline);
    let output = run(&["0x06", "--voltage", "3.3"]).await;
    assert_eq!(output.status.code(), Some(4));
    assert_eq!(spi.log().len(), sent);

    polkit.answer(Answer::Allow);
    let lines = "[0x9f r:3]\nvoltage 3.3\n[0x42 r:2]\n";
    let arguments = ["interactive", "simulated-0001/spi-cs1"];
    let output = cli_with_lines(bus.address(), &arguments, lines).await;
    assert!(stderr(&output).contains("voltage"), "{}", stderr(&output));
    assert!(
        stdout(&output).starts_with("ff ff\n"),
        "{}",
        stdout(&output)
    );
    assert!(stdout(&output).contains("Only 0xff arrived"));
}

#[tokio::test]
async fn an_experimental_bridge_warns_before_it_is_used() {
    let sysfs = Sysfs::new();
    sysfs.plug_ch347("1-4", true, Some(6));
    let transfer = [
        "spi",
        "transfer",
        "ch347-usb1-4/spi",
        "0x9f",
        "--voltage",
        "3.3",
    ];
    for (flags, buses, notice) in [
        ("", false, "ch347 = true"),
        ("ch347 = true", true, "never tested"),
    ] {
        let bus = Bus::start_for_current_user();
        let adapters = SpiBus::joined().adapters();
        let (_service, _polkit) = serve_flags(&bus, &sysfs, adapters, flags).await;
        let output = cli(bus.address(), &["bridges"]).await;
        let text = stdout(&output);
        assert!(text.contains(notice), "{text}");
        assert_eq!(text.contains("/spi-cs1"), buses, "{text}");
        let output = cli(bus.address(), &transfer).await;
        assert_eq!(output.status.success(), buses, "{}", stderr(&output));
        assert_eq!(
            stderr(&output).contains("this bridge is experimental"),
            buses
        );
    }
}

/// The examples that anybody can repeat, without a bridge.
#[tokio::test]
async fn the_guide_can_be_followed_without_hardware() {
    let bus = Bus::start_for_current_user();
    let _service = serve(&bus, &Sysfs::new()).await;
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../");
    for (document, count) in [
        (include_str!("../../../README.md"), 2),
        (include_str!("../../../README-ES.md"), 2),
        (include_str!("../../../docs/guide/first-ten-minutes.md"), 3),
        (include_str!("../../../docs/guide/see-machine-faults.md"), 1),
        (include_str!("../../../docs/guide/look-at-a-signal.md"), 1),
    ] {
        let examples = documented(document);
        assert_eq!(examples.len(), count);
        for (arguments, expected) in examples {
            let arguments: Vec<_> = arguments
                .iter()
                .map(|argument| argument.replace("tests/data", &format!("{root}tests/data")))
                .collect();
            let arguments: Vec<_> = arguments.iter().map(String::as_str).collect();
            let output = cli(bus.address(), &arguments).await;
            assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
            assert_eq!(stdout(&output), expected, "{arguments:?}");
        }
    }
}

/// They need no daemon, so there is no bus.
#[tokio::test]
async fn the_captures_of_the_guide_are_decoded() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../");
    let file = |name: &str| format!("{root}tests/data/captures/{name}.sr");
    let before = std::fs::read(file("i2c")).expect("it exists");
    let guide = include_str!("../../../docs/protocols/logic-analyzer.md");
    let mut examples = 0;
    for example in guide.split("$ interpres-cli logic decode ").skip(1) {
        let (command, rest) = example.split_once('\n').expect("it has an answer");
        let (expected, _) = rest.split_once("```").expect("the example ends");
        let command = command.replace("tests/data", &format!("{root}tests/data"));
        let arguments: Vec<_> = ["logic", "decode"]
            .into_iter()
            .chain(command.split(' '))
            .collect();
        let output = cli("unix:path=/nowhere", &arguments).await;
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
        assert_eq!(stdout(&output), expected);
        examples += 1;
    }
    assert_eq!(examples, 3);

    let i2c = file("i2c");
    let decode = ["logic", "decode", &i2c, "i2c", "--scl", "SCL", "--sda"];
    let output = cli(
        "unix:path=/nowhere",
        &[&decode[..], &["SDA", "--json"]].concat(),
    )
    .await;
    let result = &parse(&output)["result"];
    assert_eq!(result["settings"]["protocol"], "i2c");
    assert_eq!(result["settings"]["sda"], "SDA");
    assert_eq!(result["decoder"], 1);
    assert_eq!(result["sha256"].as_str().map(str::len), Some(64));
    let last = result["annotations"].as_array().and_then(|all| all.last());
    assert_eq!(last.expect("there are some")["type"], "stop");
    assert!(before == std::fs::read(&i2c).expect("it exists"));

    let output = cli("unix:path=/nowhere", &[&decode[..], &["X"]].concat()).await;
    assert_ne!(output.status.code(), Some(0));
    assert!(stderr(&output).contains("The capture has SCL, SDA"));
}

/// The ones of `docs/protocols/logic-analyzer.md`.
#[tokio::test]
async fn signals_are_captured_as_in_the_guide() {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_analyzer("1-3", true);
    let analyzer = |driver: &'static str| Adapters {
        logic: Arc::new(move |_| {
            Ok(Source {
                program: SIGROK.into(),
                driver: driver.into(),
                board: None,
            })
        }),
        ..Adapters::kernel()
    };
    let (service, _polkit) = serve_adapters(&bus, &sysfs, analyzer("fx2lafw")).await;
    let guide = include_str!("../../../docs/protocols/logic-analyzer.md").replace("\n   ", "\n");
    let mut capture = Vec::new();
    let mut examples = 0;
    for example in guide.split("$ interpres-cli ").skip(1) {
        // These have their own test.
        if example.starts_with("logic decode") {
            continue;
        }
        let (command, rest) = example.split_once('\n').expect("it has an answer");
        let (expected, _) = rest.split_once("```").expect("the example ends");
        let arguments: Vec<_> = command.split(' ').collect();
        let output = cli(bus.address(), &arguments).await;
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
        // The session, the hash and how to take it out change or repeat.
        let shown = stdout(&output);
        assert!(
            shown.starts_with(expected.trim_end_matches("...\n")),
            "{shown}"
        );
        capture = arguments;
        examples += 1;
    }
    assert_eq!(examples, 2);
    let output = cli(bus.address(), &[&capture[..], &["--json"]].concat()).await;
    let result = &parse(&output)["result"];
    assert_eq!(result["complete"], true);
    assert_eq!(result["samples"], 2_000_000);
    let output = cli(bus.address(), &[&capture[..], &["--samples", "5"]].concat()).await;
    assert_eq!(output.status.code(), Some(2));

    // D0 has a signal of 1 kHz, which is 0x55 at 2000 baud.
    let session = result["session"].as_str().expect("it has one");
    let decode = ["logic", "decode", "captura-1.sr", "--session", session];
    let uart = ["uart", "--line", "D0", "--baud", "2000", "--json"];
    let output = cli(bus.address(), &[&decode[..], &uart].concat()).await;
    let decoded = &parse(&output)["result"];
    assert_eq!(decoded["samples"], 2_000_000, "{}", stderr(&output));
    assert_eq!(decoded["annotations"][5]["value"], 0x55);

    // An incomplete capture is not a success.
    drop(service);
    let bus = Bus::start_for_current_user();
    let (_service, _polkit) = serve_adapters(&bus, &sysfs, analyzer("x-short")).await;
    let output = cli(bus.address(), &capture).await;
    assert_eq!(output.status.code(), Some(5));
    let text = stdout(&output);
    assert!(
        text.contains("INCOMPLETE: 1500000 samples are missing"),
        "{text}"
    );
}

/// The simulated receiver, with its programs in a directory.
fn receiver(programs: &std::path::Path) -> Adapters {
    for name in ["rtl_test", "rtl_power", "rtl_433"] {
        std::os::unix::fs::symlink(RTL_SDR, programs.join(name)).expect("it is linked");
    }
    let directory = programs.to_owned();
    Adapters {
        radio: Arc::new(move |node| interpres::radio::Source {
            test: directory.join("rtl_test"),
            power: directory.join("rtl_power"),
            sensors: directory.join("rtl_433"),
            ..interpres::radio::Source::usb(node)
        }),
        ..Adapters::kernel()
    }
}

#[tokio::test]
async fn sensors_are_shown_as_in_the_guide_and_only_the_named_ones_saved() {
    let bus = Bus::start_for_current_user();
    let programs = bus.directory().join("programs");
    std::fs::create_dir(&programs).expect("it is created");
    let adapters = receiver(&programs);
    let behave = |how: &str| std::fs::write(programs.join("behavior"), how).expect("written");
    behave("presses");
    let sysfs = Sysfs::new();
    sysfs.plug_receiver("1-3", "00000001", None);
    let (_service, _polkit) = serve_flags(&bus, &sysfs, adapters, "radio_sensors = true").await;
    let guide = include_str!("../../../docs/protocols/radio.md");
    let example = guide.split("$ interpres-cli radio sensors ").nth(1);
    let example = example
        .expect("it has one")
        .split_once("```")
        .expect("it ends");
    let (command, expected) = example.0.split_once('\n').expect("it has an answer");
    let command = format!("radio sensors {}", command.replace("10s", "1s"));
    let command: Vec<_> = command.split(' ').collect();
    let output = cli(bus.address(), &command).await;
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let shown = stdout(&output);
    for line in expected.lines().filter(|line| *line != "...") {
        // Without its time.
        assert!(shown.contains(&line[8..]), "{line}\n{shown}");
    }
    for text in [
        "\n3 messages saved from 433.92 MHz.",
        "3 more of sensors that you did not choose.",
        "6 more of something that is not a sensor.",
        "temperature      last 20.5 °C, from 20.5 °C to 22.5 °C",
        "3 without a check",
        "sensores-radio-1.jsonl",
    ] {
        assert!(shown.contains(text), "{text}: {shown}");
    }
    assert!(!shown.contains("c0dec0de") && !shown.contains("987654"));

    let bus_name = "rtlsdr-00000001/radio";
    let json = ["radio", "sensors", bus_name, "--time", "1s", "--json"];
    let output = cli(bus.address(), &json).await;
    let shown = stdout(&output);
    let lines: Vec<Value> = shown
        .lines()
        .map(|line| serde_json::from_str(line).expect("each line is JSON"))
        .collect();
    assert_eq!(lines.len(), 13);
    let first = &lines[0]["result"]["sensor"];
    assert_eq!(first["name"], "Nexus-TH/92:1");
    assert_eq!(
        (&first["saved"], &first["check"]),
        (&Value::Bool(false), &Value::Null)
    );
    assert_eq!(lines[1]["result"]["sensor"]["battery"], Value::Null);
    let end = &lines[12]["result"];
    assert_eq!(
        (&end["file"], &end["saved"]),
        (&Value::Null, &Value::from(0))
    );
    assert!(stderr(&output).contains("nothing is saved"));

    behave("silent");
    let quiet = [
        "radio",
        "sensors",
        bus_name,
        "--time",
        "1s",
        "--save",
        "Nexus-TH/92:1",
    ];
    let output = cli(bus.address(), &quiet).await;
    assert_eq!(output.status.code(), Some(0));
    let shown = stdout(&output);
    assert!(
        shown.contains("this does not mean that they are off"),
        "{shown}"
    );

    // Ctrl+C stops it, and what it saved stays.
    behave("good");
    let mut command = Command::new(env!("CARGO_BIN_EXE_interpres-cli"));
    command.env("DBUS_SYSTEM_BUS_ADDRESS", bus.address());
    command
        .args(&quiet[..3])
        .args(&quiet[5..])
        .stdout(Stdio::piped());
    let mut child = command.spawn().expect("it starts");
    let mut output = BufReader::new(child.stdout.take().expect("it is a pipe"));
    let ended = tokio::task::spawn_blocking(move || {
        // It already receives when it says something.
        let mut shown = String::new();
        output.read_line(&mut shown).expect("it is text");
        let mut interrupt = Command::new("kill");
        let interrupt = interrupt.args(["-INT", &child.id().to_string()]).status();
        assert!(interrupt.expect("it runs").success());
        output.read_to_string(&mut shown).expect("it is text");
        (child.wait().expect("it ends"), shown)
    });
    let (status, shown) = ended.await.expect("it does not panic");
    assert_eq!(status.code(), Some(5));
    assert!(
        shown.contains("INCOMPLETE") && shown.contains("It was stopped"),
        "{shown}"
    );
}

/// A simulated LoRa board, with its reader in a directory.
fn lora_board(programs: &std::path::Path) -> Adapters {
    std::os::unix::fs::symlink(LORA_READER, programs.join("reader")).expect("it is linked");
    let line = SerialLine::new();
    let mut adapters = I2cBus::new().adapters();
    adapters.uart = Arc::new(move |_| line.adapter());
    adapters.lora.program = programs.join("reader");
    // Half of the usual one. Less fails when the computer is busy with the other tests.
    adapters.lora.limit = std::time::Duration::from_secs(10);
    adapters
}

#[tokio::test]
async fn lora_nodes_are_shown_as_in_the_guide_and_only_the_named_ones_saved() {
    let bus = Bus::start_for_current_user();
    let programs = bus.directory().join("programs");
    std::fs::create_dir(&programs).expect("it is created");
    let adapters = lora_board(&programs);
    let behave = |how: &str| std::fs::write(programs.join("behavior"), how).expect("written");
    behave("good");
    let sysfs = Sysfs::new();
    sysfs.plug_cable("1-4", "10c4", "ea60", 4);
    let (_service, _polkit) = serve_flags(&bus, &sysfs, adapters, "lora_sensors = true").await;
    let guide = include_str!("../../../docs/protocols/lora.md");
    let example = |command: &str| {
        let own = guide.split(command).nth(1).expect("it has one");
        let own = own.split_once("```").expect("it ends").0;
        own.split_once('\n').expect("it has an answer")
    };

    let (rest, expected) = example("$ interpres-cli lora show ");
    let output = cli(bus.address(), &["lora", "show", rest]).await;
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(stdout(&output), expected);

    let (rest, expected) = example("$ interpres-cli lora sensors ");
    let command = format!("lora sensors {}", rest.replace("2h", "1s"));
    let command: Vec<_> = command.split(' ').collect();
    let output = cli(bus.address(), &command).await;
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let shown = stdout(&output);
    for line in expected.lines().filter(|line| *line != "...") {
        // Without its time.
        assert!(shown.contains(&line[8..]), "{line}\n{shown}");
    }
    for text in [
        "messages saved.",
        "of nodes that you did not choose.",
        "of something else in the mesh.",
        "damaged and discarded.",
        "temperature      last ",
        "sensores-lora-1.jsonl",
    ] {
        assert!(shown.contains(text), "{text}: {shown}");
    }
    assert!(stderr(&output).contains("this board transmits by itself"));

    let bus_name = "cp210x-usb1-4/uart0";
    let json = ["lora", "sensors", bus_name, "--time", "1s", "--json"];
    let output = cli(bus.address(), &json).await;
    let shown = stdout(&output);
    let lines: Vec<Value> = shown
        .lines()
        .map(|line| serde_json::from_str(line).expect("each line is JSON"))
        .collect();
    let first = &lines[0]["result"]["reading"];
    assert_eq!(
        (&first["node"], &first["saved"]),
        (&"!a1b2c3d4".into(), &false.into())
    );
    let end = &lines[lines.len() - 1]["result"];
    assert_eq!((&end["file"], &end["saved"]), (&Value::Null, &0.into()));
    assert_eq!(end["board"]["transmission"], "on");
    assert!(stderr(&output).contains("nothing is saved"));

    // Silence is not a failure, but another device is.
    behave("alone");
    let quiet = [&json[..5], &["--save", "!a1b2c3d4"]].concat();
    let output = cli(bus.address(), &quiet).await;
    assert_eq!(output.status.code(), Some(0));
    let shown = stdout(&output);
    assert!(
        shown.contains("this does not mean that they are off"),
        "{shown}"
    );
    behave("silent");
    let output = cli(bus.address(), &quiet).await;
    assert_ne!(output.status.code(), Some(0));
    let shown = stderr(&output);
    assert!(
        shown.contains("did not answer as a Meshtastic board"),
        "{shown}"
    );

    // Ctrl+C stops it, and what it saved stays.
    behave("good");
    let mut command = Command::new(env!("CARGO_BIN_EXE_interpres-cli"));
    command.env("DBUS_SYSTEM_BUS_ADDRESS", bus.address());
    command
        .args(&quiet[..3])
        .args(&quiet[5..])
        .stdout(Stdio::piped());
    let child = command.spawn().expect("it starts");
    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    let mut interrupt = Command::new("kill");
    let interrupt = interrupt.args(["-INT", &child.id().to_string()]).status();
    assert!(interrupt.expect("it runs").success());
    let output = tokio::task::spawn_blocking(move || child.wait_with_output()).await;
    let output = output.expect("it does not panic").expect("it ends");
    assert_eq!(output.status.code(), Some(5));
    let shown = String::from_utf8(output.stdout).expect("it is text");
    assert!(
        shown.contains("INCOMPLETE") && shown.contains("It was stopped"),
        "{shown}"
    );
}

/// The ones of `docs/protocols/radio.md`.
#[tokio::test]
async fn a_spectrum_is_measured_as_in_the_guide() {
    let bus = Bus::start_for_current_user();
    let programs = bus.directory().join("programs");
    std::fs::create_dir(&programs).expect("it is created");
    let adapters = receiver(&programs);
    let behave = |how: &str| std::fs::write(programs.join("behavior"), how).expect("written");
    behave("good");
    let sysfs = Sysfs::new();
    sysfs.plug_receiver("1-3", "00000001", None);
    let flags = "radio_spectrum = true";
    let (_service, _polkit) = serve_flags(&bus, &sysfs, adapters, flags).await;
    let guide = include_str!("../../../docs/protocols/radio.md").replace("\n   ", "\n");
    let examples: Vec<_> = guide.split("$ interpres-cli ").skip(1).collect();
    assert_eq!(examples.len(), 3);
    let example = |index: usize| {
        let (command, rest) = examples[index].split_once('\n').expect("it has an answer");
        let (expected, _) = rest.split_once("```").expect("the example ends");
        (command.split(' ').collect::<Vec<_>>(), expected)
    };
    let (show, expected) = example(0);
    let output = cli(bus.address(), &show).await;
    assert_eq!(stdout(&output), expected, "{}", stderr(&output));

    let (measure, expected) = example(1);
    let short = |more: &[&'static str]| {
        let mut arguments = measure.clone();
        let time = arguments.iter().position(|a| *a == "10s").expect("a time");
        arguments[time] = "1s";
        arguments.extend(more);
        arguments
    };
    let output = cli(bus.address(), &short(&[])).await;
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let shown = stdout(&output);
    // The simulated one is quicker, so only their number changes.
    for line in expected
        .lines()
        .filter(|l| !l.contains("sweeps") && *l != "...")
    {
        assert!(shown.contains(line), "{line}\n{shown}");
    }
    for text in [
        "not calibrated",
        "(?) The receiver",
        "can be missed",
        "espectro-1.csv",
    ] {
        assert!(shown.contains(text), "{text}: {shown}");
    }
    assert!(!shown.contains("dBm"));

    let output = cli(bus.address(), &short(&["--gain", "auto", "--json"])).await;
    let result = &parse(&output)["result"];
    assert_eq!(result["complete"], true);
    assert_eq!(result["calibrated"], false);
    assert_eq!(result["gain_db"], Value::Null);
    assert_eq!(result["peaks"][1]["doubtful"], true);
    let output = cli(bus.address(), &short(&["--gain", "3"])).await;
    assert_ne!(output.status.code(), Some(0));
    assert!(stderr(&output).contains("-9.9, 0.0, 7.1, 19.7"));

    // What it measured is shown although it failed.
    behave("ends");
    let output = cli(bus.address(), &measure).await;
    assert_eq!(output.status.code(), Some(5));
    let shown = stdout(&output);
    assert!(shown.contains("INCOMPLETE: 3 sweeps"), "{shown}");

    // Ctrl+C stops it, and what it measured stays.
    behave("good");
    let mut command = Command::new(env!("CARGO_BIN_EXE_interpres-cli"));
    command.env("DBUS_SYSTEM_BUS_ADDRESS", bus.address());
    command.args(&measure).stdout(Stdio::piped());
    let child = command.spawn().expect("it starts");
    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    let mut interrupt = Command::new("kill");
    let interrupt = interrupt.args(["-INT", &child.id().to_string()]).status();
    assert!(interrupt.expect("it runs").success());
    let output = tokio::task::spawn_blocking(move || child.wait_with_output()).await;
    let output = output.expect("it does not panic").expect("it ends");
    assert_eq!(output.status.code(), Some(5));
    let shown = String::from_utf8(output.stdout).expect("it is text");
    assert!(
        shown.contains("INCOMPLETE") && shown.contains("It was stopped"),
        "{shown}"
    );
}

/// The one of `docs/protocols/spi.md`.
#[tokio::test]
async fn the_loop_of_the_guide_returns_the_same_bytes() {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_spi("1-5", Some("0001"), 0, 1);
    let (_service, _polkit) = serve_adapters(&bus, &sysfs, SpiBus::joined().adapters()).await;
    let guide = include_str!("../../../docs/protocols/spi.md");
    let mut examples = 0;
    for example in guide.split("$ interpres-cli ").skip(1) {
        let (command, rest) = example.split_once('\n').expect("it has an answer");
        // The others need a chip.
        if command.contains("--read") || command.starts_with("flash") {
            continue;
        }
        let (expected, _) = rest.split_once("```").expect("the example ends");
        let arguments: Vec<_> = command.split(' ').collect();
        assert_eq!(stdout(&cli(bus.address(), &arguments).await), expected);
        examples += 1;
    }
    assert_eq!(examples, 1);
}

#[tokio::test]
async fn a_programmer_that_can_drive_5_v_must_be_measured() {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_ch341a("1-3", 0);
    let spi = SpiBus::flash([0xef, 0x40, 0x18], &[]);
    let (_service, polkit) = serve_adapters(&bus, &sysfs, spi.adapters()).await;
    let run = async |more: &[&str]| {
        let arguments = ["spi", "transfer", "ch341a-usb1-3/spi", "0x9f", "--read"];
        cli(bus.address(), &[&arguments, more].concat()).await
    };

    let output = cli(bus.address(), &["bridges"]).await;
    let bridges = stdout(&output);
    for text in [
        "only mode 0",
        "not adjustable",
        "960 bytes",
        "5 V",
        "unmeasured",
    ] {
        assert!(bridges.contains(text), "{text}: {bridges}");
    }

    let output = run(&["3", "--voltage", "3.3"]).await;
    assert_eq!(output.status.code(), Some(2), "{}", stderr(&output));
    assert!(stderr(&output).contains("--signals-checked"));
    assert!(stderr(&output).contains("5 V"));
    let checked = ["3", "--voltage", "3.3", "--signals-checked"];
    let output = run(&[&checked[..], &["--mode", "3"]].concat()).await;
    assert!(stderr(&output).contains("only mode 0"));
    let output = run(&["960", "--voltage", "3.3", "--signals-checked"]).await;
    assert!(stderr(&output).contains("at most 960"));
    assert_eq!((polkit.confirmations().len(), spi.log().len()), (0, 0));

    let output = run(&checked).await;
    assert!(
        stdout(&output).starts_with("ef 40 18\n"),
        "{}",
        stderr(&output)
    );

    let lines = "voltage 3.3\n[0x9f r:3]\nchecked [0x9f r:3]\n";
    let arguments = ["interactive", "ch341a-usb1-3/spi"];
    let output = cli_with_lines(bus.address(), &arguments, lines).await;
    assert!(stderr(&output).contains("signals"), "{}", stderr(&output));
    assert!(
        stdout(&output).starts_with("ef 40 18\n"),
        "{}",
        stdout(&output)
    );
    assert_eq!(spi.log().len(), 2);
}

#[tokio::test]
async fn a_chip_is_identified_before_showing_values() {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_mcp2221("1-2", Some("0001"), 8);
    let i2c = I2cBus::new();
    add_bme280(&i2c, 0x76, 0x60);
    add_bme280(&i2c, 0x77, 0x58);
    let (_service, polkit) = serve_with(&bus, &sysfs, &i2c).await;
    let run = async |address: &str, more: &[&str]| {
        let arguments = ["i2c", "profile", "mcp2221-0001/i2c", address, "bme280"];
        cli(bus.address(), &[&arguments, more].concat()).await
    };

    let output = run("0x77", &["--voltage", "3.3"]).await;
    assert_eq!(output.status.code(), Some(2));
    assert!(stderr(&output).contains("BMP280, which has no humidity"));
    assert_eq!((stdout(&output), i2c.log().len()), ("", 1));

    // It is asleep, so it needs a write that is explained first.
    let output = run("0x76", &[]).await;
    assert_eq!(output.status.code(), Some(2));
    assert!(stderr(&output).contains("[0x76 0xf2 0x01 0xf4 0x25] takes one measurement"));
    assert_eq!(polkit.confirmations().len(), 0);
    let output = run("0x76", &["--voltage", "3.3", "--json"]).await;
    assert_eq!(polkit.confirmations().len(), 1);
    let result = &parse(&output)["result"];
    let value = result["quantities"][0]["value"]
        .as_f64()
        .expect("it was measured");
    assert!((value - 25.08).abs() < 0.005);
    assert_eq!(result["registers"][2]["data"], "655ac07eed006d60");

    i2c.break_register(0x88);
    let output = run("0x76", &["--voltage", "3.3"]).await;
    assert_eq!((output.status.code(), stdout(&output)), (Some(5), ""));
    let error = stderr(&output);
    assert!(error.contains("calibration at register 0x88"), "{error}");
}

/// The bytes of the guide for each chip without an identifier.
fn add_chips(i2c: &I2cBus) {
    i2c.add_words(0x40, &[(0, 0x399f), (1, 1000), (2, 1500 << 3 | 2)], false);
    i2c.add_words(0x48, &[(0, 0x2ee0), (1, 0x8583)], true);
    // An answer without a register comes from the first one.
    i2c.add(0x44, &[(0, &[0x66, 0x66, 0x93, 0x80, 0x00, 0xa2])]);
    let clock = [
        0x05, 0x10, 0x22, 7, 0x26, 0x12, 0x26, 0, 0, 0, 0, 0, 0, 0, 0x1c, 0, 0, 0x19, 0x40,
    ];
    i2c.add(0x68, &[(0, &clock)]);
}

#[tokio::test]
async fn chips_without_an_identifier_say_that_they_are_not_confirmed() {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_mcp2221("1-2", Some("0001"), 8);
    let i2c = I2cBus::new();
    add_chips(&i2c);
    let (_service, polkit) = serve_with(&bus, &sysfs, &i2c).await;
    let run = async |arguments: &str| {
        let words = ["i2c", "profile", "mcp2221-0001/i2c"].into_iter();
        let words: Vec<_> = words.chain(arguments.split_whitespace()).collect();
        cli(bus.address(), &words).await
    };

    // The examples of the guide.
    let guide = include_str!("../../../docs/protocols/i2c.md");
    for chip in ["ina219", "ads1115"] {
        let example = guide.split("$ interpres-cli i2c profile mcp2221-0001/i2c ");
        let mut example = example.filter_map(|own| own.split_once('\n'));
        let (arguments, rest) = example
            .find(|(arguments, _)| arguments.contains(chip))
            .expect("the guide has it");
        let (shown, _) = rest.split_once("```").expect("it ends");
        let output = run(arguments).await;
        assert_eq!(stdout(&output), shown, "{}", stderr(&output));
    }

    // These two are only read.
    let writes = |log: Vec<String>| log.iter().filter(|own| own.starts_with("write")).count();
    let before = (writes(i2c.log()), polkit.confirmations().len());
    let output = run("0x40 ina219 --json").await;
    let result = &parse(&output)["result"];
    assert_eq!(result["confirmed"], false);
    assert_eq!(result["settings"], json!({}));
    assert_eq!(result["quantities"][2]["value"], Value::Null);
    let note = result["quantities"][2]["note"].as_str().expect("a text");
    assert!(note.contains("needs the shunt resistor"), "{note}");
    let output = run("0x68 ds3231").await;
    let clock = stdout(&output);
    for text in [
        "2026-12-26 22:10:05",
        "25.25 °C",
        "local time of this computer",
        "UTC",
    ] {
        assert!(clock.contains(text), "{text} {clock}");
    }
    assert_eq!((writes(i2c.log()), polkit.confirmations().len()), before);

    // Its command is a write, however harmless.
    let output = run("0x44 sht31").await;
    assert_eq!(output.status.code(), Some(2), "{}", stderr(&output));
    let notes = stderr(&output);
    assert!(notes.contains("[0x44 0x24 0x00] measures once"), "{notes}");
    assert_eq!(writes(i2c.log()), before.0);
    let output = run("0x44 sht31 --voltage 3.3").await;
    let text = stdout(&output);
    assert!(
        text.contains("25.00 °C") && text.contains("50.00 %RH"),
        "{text}"
    );
    i2c.add(0x44, &[(0, &[0x66, 0x67, 0x93, 0x80, 0x00, 0xa2])]);
    let output = run("0x44 sht31 --voltage 3.3").await;
    assert_eq!((output.status.code(), stdout(&output)), (Some(5), ""));
    assert!(stderr(&output).contains("CRC of its temperature"));

    // Another chip, a measurement that never ends and settings that do not exist.
    i2c.add_words(0x40, &[(0, 0xffff), (1, 0xffff), (2, 0xffff)], false);
    let output = run("0x40 ina219 --set shunt=0.1").await;
    assert_eq!((output.status.code(), stdout(&output)), (Some(5), ""));
    assert!(stderr(&output).contains("does not look like an INA219"));
    i2c.add_words(0x48, &[(0, 0), (1, 0x0583)], false);
    let sent = writes(i2c.log());
    let output = run("0x48 ads1115 --voltage 3.3").await;
    assert_eq!((output.status.code(), stdout(&output)), (Some(5), ""));
    assert!(
        stderr(&output).contains("did not finish"),
        "{}",
        stderr(&output)
    );
    assert_eq!(writes(i2c.log()), sent + 1, "it is not repeated");
    for wrong in ["shunt=0", "shunt=a", "gain=1"] {
        let output = run(&format!("0x40 ina219 --set {wrong}")).await;
        assert_eq!(output.status.code(), Some(2), "{wrong}");
    }
}

#[tokio::test]
async fn a_loop_is_measured_as_in_the_guide() {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_mcp2221("1-2", Some("0001"), 8);
    let (i2c, input) = (I2cBus::new(), AdcInput::default());
    add_chips(&i2c);
    input.set(0, 600, Some(2.0));
    let adapters = interpres::sim::adapters(&i2c, &GpioChip::new(4), &input);
    let _service = serve_adapters(&bus, &sysfs, adapters).await;
    let run = async |arguments: &[&str]| {
        let words = [&["loop"], arguments].concat();
        cli(bus.address(), &words).await
    };
    let adc = "mcp2221-0001/adc";

    let guide = include_str!("../../../docs/protocols/current-loop.md");
    let start = "$ interpres-cli loop read mcp2221-0001/adc 0 --resistor 100 --tolerance 1 \
                 --range \"0..10 bar\"\n";
    let (_, shown) = guide.split_once(start).expect("the guide has it");
    let (shown, _) = shown.split_once("```").expect("it ends");
    let usual = ["read", adc, "0", "--resistor", "100", "--tolerance", "1"];
    let output = run(&[&usual[..], &["--range", "0..10 bar"]].concat()).await;
    assert_eq!(stdout(&output), shown, "{}", stderr(&output));
    // What it can damage goes first.
    assert!(stderr(&output).starts_with("Opening a loop in service"));

    let output = run(&["read", adc, "0", "--resistor", "250", "--json"]).await;
    let result = &parse(&output)["result"];
    assert_eq!(result["state"], "normal");
    assert_eq!(result["value"], Value::Null);
    assert_eq!(result["current_uncertainty_ma"], Value::Null);
    let warning = stderr(&output);
    assert!(warning.contains("21 mA give 5.25 V"), "{warning}");

    input.set(0, 1023, Some(2.0));
    let output = run(&usual).await;
    let text = stdout(&output);
    assert!(
        text.contains("Over the scale") && !text.contains("mA"),
        "{text}"
    );
    input.set(0, 1, Some(2.0));
    let output = run(&usual).await;
    assert!(stdout(&output).contains("Possibly open"));
    input.set(0, 600, Some(1.0));
    let output = run(&usual).await;
    assert!(
        stdout(&output).contains("Unknown"),
        "its reference is not known"
    );
    let output = run(&[&usual[..], &["--reference", "3.3"]].concat()).await;
    assert!(stdout(&output).contains("19.34"), "{}", stdout(&output));

    // An ADS1115 needs a write, which is confirmed.
    let ads1115 = ["read", "mcp2221-0001/i2c", "0x48:0", "--resistor", "100"];
    let output = run(&ads1115).await;
    assert_eq!(output.status.code(), Some(2), "{}", stderr(&output));
    let output = run(&[&ads1115[..], &["--voltage", "3.3"]].concat()).await;
    assert!(stdout(&output).contains("15.00 mA"), "{}", stderr(&output));

    let file = bus.directory().join("loops.toml");
    std::fs::write(
        &file,
        include_str!("../../../docs/protocols/current-loop-example.toml"),
    )
    .expect("written");
    let path = file.to_str().expect("it is text");
    input.set(0, 600, Some(2.0));
    let output = run(&["read", adc, "Tank pressure", "--sensors", path]).await;
    assert!(
        stdout(&output).starts_with("Tank pressure: Normal"),
        "{}",
        stderr(&output)
    );
    let output = run(&["correct", adc, "0", "--resistor", "96"]).await;
    assert_eq!((output.status.code(), stdout(&output)), (Some(0), ""));

    for (wrong, problem) in [
        (&["read", adc, "0"][..], "--resistor"),
        (&["read", adc, "0", "--resistor", "0"], "must be from"),
        (
            &["read", adc, "0x48:1", "--resistor", "100"],
            "ends in /i2c",
        ),
        (&["read", adc, "9", "--sensors", path], "its sensors are"),
        (&["read", adc, "--sensors", path], "ends in /i2c"),
        (
            &["read", adc, "0", "--resistor", "100", "--every", "0.5"],
            "shortest",
        ),
        (
            &["read", adc, "0", "--resistor", "100", "--range", "5..5"],
            "same value",
        ),
    ] {
        let output = run(wrong).await;
        assert_eq!(output.status.code(), Some(2), "{wrong:?}");
        assert!(
            stderr(&output).contains(problem),
            "{wrong:?} {}",
            stderr(&output)
        );
    }
}

#[tokio::test]
async fn a_repeated_loop_has_gaps_and_goes_on() {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_mcp2221("1-2", Some("0001"), 8);
    let i2c = I2cBus::new();
    add_chips(&i2c);
    let _service = serve_with(&bus, &sysfs, &i2c).await;
    let arguments = [
        "loop",
        "read",
        "mcp2221-0001/i2c",
        "0x48:0",
        "--resistor",
        "100",
        "--voltage",
        "3.3",
        "--every",
        "1",
    ];
    let mut child = Command::new(env!("CARGO_BIN_EXE_interpres-cli"))
        .args(arguments)
        .env("DBUS_SYSTEM_BUS_ADDRESS", bus.address())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("it starts");
    let shown = child.stdout.take().expect("it is piped");
    let (sender, mut lines) = mpsc::channel(100);
    std::thread::spawn(move || {
        for line in BufReader::new(shown).lines().map_while(Result::ok) {
            if sender.blocking_send(line).is_err() {
                break;
            }
        }
    });
    let mut until = async |text: &str| {
        while !lines.recv().await.expect("it goes on").contains(text) {}
    };
    until("Normal · 15.00 mA").await;
    i2c.fail_with(Some(rustix::io::Errno::NXIO));
    until("no reading").await;
    i2c.fail_with(None);
    until("15.00 mA").await;
    let mut interrupt = Command::new("kill");
    let interrupt = interrupt.args(["-INT", &child.id().to_string()]).status();
    assert!(interrupt.expect("it runs").success());
    let output = tokio::task::spawn_blocking(|| child.wait_with_output()).await;
    let output = output.expect("no panic").expect("it ends");
    assert_eq!(output.status.code(), Some(0));
    let end = stderr(&output);
    assert!(
        !end.contains(" 0 failed") && end.contains(" failed, lowest 15.00 mA"),
        "{end}"
    );
}

#[tokio::test]
async fn a_script_reads_a_chip_with_its_settings() {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_mcp2221("1-2", Some("0001"), 8);
    let i2c = I2cBus::new();
    add_chips(&i2c);
    let _service = serve_with(&bus, &sysfs, &i2c).await;
    let path = bus.directory().join("chips.txt");
    let run = async |text: &str, action: &str| {
        std::fs::write(&path, text).expect("it is written");
        let path = path.to_str().expect("it is text");
        let yes: &[&str] = if action == "run" { &["--yes"] } else { &[] };
        cli(bus.address(), &[&["script", action, path], yes].concat()).await
    };
    let good = "bus i2c\nchip 0x40 ina219 shunt=0.1\nvoltage 3.3\nchip 0x48 ads1115 input=2\n";
    let output = run(good, "check").await;
    assert!(
        stdout(&output).contains("It writes once"),
        "{}",
        stdout(&output)
    );
    let output = run(good, "run").await;
    let text = stdout(&output);
    for expected in [
        "100.00 mA",
        "Shunt resistor 0.1 Ω",
        "ADS1115 at 0x48",
        "Input 2",
    ] {
        assert!(
            text.contains(expected),
            "{expected} {text}{}",
            stderr(&output)
        );
    }
    for (line, problem) in [
        ("chip 0x48 ads1115", "voltage"),
        ("chip 0x40 ina218", "the known chips are"),
        ("chip 0x40 ina219 shunt", "is not a setting"),
        ("chip 0x40 ina219 gain=1", "no setting gain"),
        ("chip 0x40 ina219 shunt=1 shunt=2", "twice"),
        ("chip 0x90 ina219", "7-bit"),
        ("chip 0x40", "is missing"),
    ] {
        let output = run(&format!("bus i2c\n{line}\n"), "check").await;
        let all = format!("{}{}", stdout(&output), stderr(&output));
        assert!(
            !output.status.success() && all.contains(problem),
            "{line} {all}"
        );
    }
}

/// `script` gives the program a terminal, so the line editor is the real one.
#[tokio::test]
async fn the_interactive_mode_works_in_a_terminal() {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_mcp2221("1-2", Some("0001"), 8);
    let i2c = I2cBus::new();
    add_bme280(&i2c, 0x76, 0x60);
    let _service = serve_with(&bus, &sysfs, &i2c).await;
    let program = env!("CARGO_BIN_EXE_interpres-cli");
    let command = format!("{program} interactive mcp2221-0001/i2c");
    // `timeout` ends the output, so a failure cannot leave this test waiting.
    let mut script = Command::new("timeout");
    script
        .args(["--foreground", "30", "script", "--quiet", "--return"])
        .args(["--command", &command, "/dev/null"])
        .env("DBUS_SYSTEM_BUS_ADDRESS", bus.address())
        .env("SHELL", "/bin/sh")
        .env("TERM", "xterm")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped());
    let run = move || {
        let mut child = script.spawn().expect("it runs");
        let mut input = child.stdin.take().expect("it is piped");
        let mut output = child.stdout.take().expect("it is piped");
        let mut unread = String::new();
        // What must appear, and what is typed then. Tab completes `quit`.
        for (expected, typed) in [
            ("i2c> ", "[0x76 0xd0 r]\r"),
            ("\n60\r\n", ""),
            ("i2c> ", "[0x76\r"),
            ("^ `]` is missing", ""),
            ("i2c> ", "qu\t"),
            ("quit", "\r"),
        ] {
            let end = loop {
                if let Some(start) = unread.find(expected) {
                    break start + expected.len();
                }
                let mut bytes = [0; 4096];
                let length = output.read(&mut bytes).expect("it writes");
                assert!(length > 0, "no {expected:?} in {unread:?}");
                unread += &String::from_utf8_lossy(&bytes[..length]);
            };
            unread.drain(..end);
            input.write_all(typed.as_bytes()).expect("it reads");
        }
        // Closing the input would end the program by itself.
        let status = child.wait().expect("it ends");
        drop(input);
        status
    };
    let status = tokio::task::spawn_blocking(run)
        .await
        .expect("it shows what is expected");
    assert_eq!(status.code(), Some(0));
}

#[tokio::test]
async fn serial_ports_are_available_as_json() {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_mcp2221("1-2", Some("0001"), 8);
    let line = SerialLine::new();
    let mut adapters = I2cBus::new().adapters();
    let port = line.clone();
    adapters.uart = Arc::new(move |_| port.adapter());
    let (_service, polkit) = serve_adapters(&bus, &sysfs, adapters).await;
    let port = ["mcp2221-0001/uart0", "--baud", "9600", "--json"];

    line.greet(b"\x1b\xff");
    let monitor = [&["uart", "monitor", "--seconds", "0.5"][..], &port].concat();
    let output = cli(bus.address(), &monitor).await;
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let lines: Vec<Value> = stdout(&output)
        .lines()
        .map(|line| serde_json::from_str(line).expect("each line is JSON"))
        .collect();
    assert_eq!(lines[0]["result"]["port"]["baud"], 9600);
    assert_eq!(lines[0]["result"]["port"]["errors_available"], false);
    assert_eq!(lines[1]["result"]["data"], "1bff");
    assert!(polkit.confirmations().is_empty() && line.pending().is_empty());

    let options = ["02 ff", "--bytes", "--seconds", "0.1"];
    let send = [&["uart", "send"][..], &port, &options].concat();
    let output = cli(bus.address(), &send).await;
    assert_eq!(output.status.code(), Some(2));
    assert!(stdout(&output).contains(r#""code":"voltage_required""#));
    let output = cli(
        bus.address(),
        &[&send[..], &["--voltage", "rs232"]].concat(),
    )
    .await;
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(line.received(2), b"\x02\xff");
}

/// Runs the bench script against simulated devices, with the answers of a person.
async fn bench(bus: &Bus, answers: &str) -> Output {
    let mut command = Command::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/bench/m0"));
    command
        .args(["mcp2221-0001", "i2c", "gpio", "adc", "unplug"])
        .env("INTERPRES_CLI", env!("CARGO_BIN_EXE_interpres-cli"))
        .env("INTERPRES_BENCH_RESULTS", bus.directory().join("results"))
        .env("DBUS_SYSTEM_BUS_ADDRESS", bus.address());
    with_lines(command, answers).await
}

#[tokio::test]
async fn the_bench_script_detects_wrong_results() {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_mcp2221("1-2", Some("0001"), 8);
    let (i2c, chip, adc) = (I2cBus::new(), GpioChip::new(4), AdcInput::default());
    add_bme280(&i2c, 0x76, 0x60);
    adc.set(0, 731, Some(1.0));
    let _service = serve_adapters(&bus, &sysfs, adapters(&i2c, &chip, &adc)).await;

    // The bridge disappears once the script reads without end.
    let unplug = |i2c: I2cBus| async move {
        let reads = |i2c: &I2cBus| {
            let log = i2c.log();
            log.iter().filter(|l| l.starts_with("read 76 [d0]")).count()
        };
        let enough = reads(&i2c) + 8;
        while reads(&i2c) < enough {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        i2c.fail_with(Some(rustix::io::Errno::NODEV));
    };
    let unplugged = tokio::spawn(unplug(i2c.clone()));
    let output = bench(&bus, "\n25\n\ny\n5.04\n3.6\n\n").await;
    let text = stdout(&output);
    assert_eq!(output.status.code(), Some(0), "{text}{}", stderr(&output));
    assert_eq!(text.matches("\nok ").count(), 10, "{text}");
    unplugged.await.expect("it does not panic");

    // Another chip, a wrong thermometer, a dead LED and a wrong multimeter.
    i2c.fail_with(None);
    add_bme280(&i2c, 0x76, 0x58);
    let unplugged = tokio::spawn(unplug(i2c));
    let output = bench(&bus, "\n\nn\n5.04\n1.2\n\n").await;
    let text = stdout(&output);
    assert_eq!(output.status.code(), Some(1), "{text}");
    for wrong in ["identity", "temperature", "LED or relay", "ADC"] {
        let found = text
            .lines()
            .any(|l| l.starts_with("FAIL") && l.contains(wrong));
        assert!(found, "{wrong}: {text}");
    }
    unplugged.await.expect("it does not panic");
    let results = std::fs::read_dir(bus.directory().join("results")).expect("it exists");
    assert_eq!(results.count(), 2);
}

#[tokio::test]
async fn a_detected_speed_is_shown_with_its_evidence() {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_mcp2221("1-2", Some("0001"), 8);
    let line = SerialLine::new();
    let mut adapters = I2cBus::new().adapters();
    let port = line.clone();
    adapters.uart = Arc::new(move |_| port.adapter());
    let _service = serve_adapters(&bus, &sysfs, adapters).await;
    let detect = |options: &'static [&'static str]| {
        [&["uart", "detect", "mcp2221-0001/uart0"][..], options].concat()
    };

    let output = cli(
        bus.address(),
        &detect(&["--speeds", "9600", "--seconds", "1"]),
    )
    .await;
    assert!(
        stdout(&output).starts_with("No traffic."),
        "{}",
        stderr(&output)
    );

    let sent = b"ST,+00012.5 kg\r\n".repeat(8);
    for speed in [9600, 19_200, 38_400] {
        let (bytes, framing) = misread(&sent, 9600, speed);
        let errors = ReceptionErrors {
            framing,
            ..ReceptionErrors::default()
        };
        line.at_speed(speed, bytes, errors);
    }
    let output = cli(bus.address(), &detect(&["--speeds", "38400,9600,19200"])).await;
    let text = stdout(&output);
    let first =
        "Probably 9600 baud, 8N1. Check that the text makes sense.\n   9600 8N1  0.90  100 %";
    assert!(text.starts_with(first), "{text}");
    // Nothing confirms that an MCP2221 counts them, so its zero is not evidence.
    assert!(text.contains("does not report framing errors"), "{text}");
    assert!(
        text.contains("Received at 9600 baud:\n  ST,+00012.5 kg\n"),
        "{text}"
    );

    // Without the right speed there is nothing to choose.
    let output = cli(
        bus.address(),
        &detect(&["--speeds", "38400,19200", "--seconds", "2"]),
    )
    .await;
    assert!(
        stdout(&output).starts_with("The speed could not be decided."),
        "{}",
        stdout(&output)
    );
    let output = cli(
        bus.address(),
        &detect(&["--speeds", "19200", "--seconds", "1", "--json"]),
    )
    .await;
    assert_eq!(parse(&output)["result"]["baud"], Value::Null);
    assert_eq!(parse(&output)["result"]["traffic"], true);
    assert!(line.pending().is_empty());
}

#[tokio::test]
async fn can_traffic_is_shown_filtered_and_summarized() {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_can("1-3", Some("0001"), 0);
    let can = CanBus::new();
    let _service = serve_flags(&bus, &sysfs, can.adapters(), "can_listen = true").await;
    let run = async |arguments: &[&str]| {
        for frame in [
            "123#0102",
            "18FEF100#FF",
            "20000008#0000040000000000",
            "123#0304",
        ] {
            can.send(frame);
        }
        let start = [
            "can",
            arguments[0],
            "candlelight-0001/can0",
            "--bitrate",
            "250000",
        ];
        cli(bus.address(), &[&start, &arguments[1..]].concat()).await
    };
    let time = ["--seconds", "0.5"];

    let output = run(&[&["monitor"], &time[..]].concat()).await;
    let text = stdout(&output);
    let shown: Vec<_> = text.lines().map(|line| line[14..].trim_start()).collect();
    assert_eq!(
        shown,
        ["123  [2]  01 02", "18FEF100  [1]  FF", "123  [2]  03 04"],
        "{text}"
    );
    let notes = stderr(&output);
    assert!(
        notes.contains("safety: On machinery") && notes.contains("wrong speed"),
        "{notes}"
    );

    let output = run(&[&["monitor", "--id", "18FEF100", "--json"], &time[..]].concat()).await;
    let lines: Vec<Value> = stdout(&output)
        .lines()
        .map(|line| serde_json::from_str(line).expect("it is JSON"))
        .collect();
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert_eq!(lines[0]["result"]["id"], 0x18fe_f100);
    assert!(lines[1]["result"]["error"].is_string());

    let output = run(&[&["stats"], &time[..]].concat()).await;
    let text = stdout(&output);
    assert!(
        text.contains("     123         2") && text.contains("03 04"),
        "{text}"
    );
    assert!(text.ends_with("3 frames, 0 lost, 1 errors\n"), "{text}");
    let output = run(&[&["stats", "--json"], &time[..]].concat()).await;
    assert_eq!(parse(&output)["result"]["ids"][1]["data"], "ff");

    // PRU-21: there is no command to send.
    let output = cli(bus.address(), &["can", "send", "candlelight-0001/can0"]).await;
    assert_eq!(output.status.code(), Some(2));
    assert!(!can.is_up());
}

/// An engine that says its speed, a DM1 with three faults in packets, and a
/// terminal that asks for the hours without a response.
const MACHINE: [&str; 13] = [
    "0CF00400#F07D87681300F087",
    "18EEFF26#0100A02A001D00A0",
    "18FEEE00#82FFFFFFFFFFFFFF",
    "0CF00400#FFFFFFFFFFFFFFFF",
    "18ECFF00#200E0002FFCAFE00",
    "18EBFF00#0104FF6E00000364",
    "18EBFF00#02000101BE00047F",
    "18FF1200#0102",
    "18EA0026#E5FE00",
    "18ECFF00#201A0004FFCAFE00",
    "18EBFF00#0104FF6E00000364",
    "18EBFF00#03000101BE00047F",
    "18EBFF00#04000101BE00047F",
];

/// Without the times, which are different in each run.
fn without_times(text: &str) -> Vec<String> {
    text.lines().map(|line| line[12..].to_owned()).collect()
}

/// The recordings that a daemon wrote.
fn recordings(bus: &Bus) -> Vec<std::path::PathBuf> {
    let sessions = std::fs::read_dir(bus.directory().join("sessions")).expect("it exists");
    sessions
        .map(|session| session.expect("it exists").path().join("can0.log"))
        .filter(|path| path.exists())
        .collect()
}

#[tokio::test]
async fn j1939_is_the_same_live_and_in_a_recording() {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_can("1-3", Some("0001"), 0);
    let can = CanBus::new();
    let _service = serve_flags(&bus, &sysfs, can.adapters(), "can_listen = true").await;
    MACHINE.iter().for_each(|frame| can.send(frame));
    let start = ["j1939", "monitor"];
    let port = ["candlelight-0001/can0", "--seconds", "1"];
    let output = cli(bus.address(), &[&start[..], &port].concat()).await;
    let live = stdout(&output);
    let expected = [
        "  00     61444   Driver's demand engine torque (SPN 512): 0 %  (not verified)",
        "  00     61444   Actual engine torque (SPN 513): 10 %",
        "  00     61444   Engine speed (SPN 190): 621.0 rpm",
        "  26     60928   unknown: 01 00 A0 2A 00 1D 00 A0",
        "  00     65262   Engine coolant temperature (SPN 110): 90 °C",
        "  00     65262   Engine fuel temperature (SPN 174): not available  (not verified)",
        "  00     65262   Engine oil temperature (SPN 175): not available",
        "  00     61444   Driver's demand engine torque (SPN 512): not available  (not verified)",
        "  00     61444   Actual engine torque (SPN 513): not available",
        "  00     61444   Engine speed (SPN 190): not available",
        "  00     65226   3 active faults, amber warning lamp on",
        "  00     65226     SPN 110 FMI 0: Engine coolant temperature, above normal (most severe), \
         3 times",
        "  00     65226     SPN 100 FMI 1: Engine oil pressure, below normal (most severe), once",
        "  00     65226     SPN 190 FMI 4: Engine speed, voltage below normal",
        "  00     65298   unknown: 01 02",
        "  26 00  59904   unknown: E5 FE 00",
        "  00     65226   incomplete: some packets were not heard, packet 2 of 4 is missing",
    ];
    let normal = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    let shown: Vec<_> = without_times(live).iter().map(|l| normal(l)).collect();
    let expected: Vec<_> = expected.iter().map(|line| normal(line)).collect();
    assert_eq!(shown, expected, "{live}\n{}", stderr(&output));

    // A recording does not need the daemon.
    let files = recordings(&bus);
    let [file] = &files[..] else {
        panic!("{files:?}");
    };
    let file = file.to_str().expect("it is text");
    let recorded = [&start[..], &["--file", file]].concat();
    let output = cli("unix:path=/nonexistent", &recorded).await;
    assert_eq!(stdout(&output), live);
    assert_eq!(stderr(&output), "");

    let json = [&recorded[..], &["--json", "--pgn", "65226"]].concat();
    let output = cli("unix:path=/nonexistent", &json).await;
    let lines: Vec<Value> = stdout(&output)
        .lines()
        .map(|line| serde_json::from_str(line).expect("it is JSON"))
        .collect();
    assert_eq!(lines.len(), 2);
    let faults = &lines[0]["result"]["faults"];
    assert_eq!(faults["lamps"]["amber_warning"], "on");
    assert_eq!(faults["list"][2]["occurrences"], Value::Null);
    let incomplete = &lines[1]["result"]["incomplete"];
    assert_eq!(incomplete["missing_packets"], json!([2]));
}

#[tokio::test]
async fn j1939_tables_say_what_they_replace() {
    let directory = tempfile();
    let log = directory.join("other.log");
    let line = "(1700000000.000000) can1 0CF00400#F07D876813\n";
    std::fs::write(&log, line.repeat(3)).expect("it is written");
    let table = directory.join("table.toml");
    let text = include_str!("../../../docs/protocols/j1939-example.toml");
    std::fs::write(&table, text).expect("it is written");
    let (log, table) = (log.to_str().expect("text"), table.to_str().expect("text"));
    let run = async |arguments: &[&str]| cli("unix:path=/nonexistent", arguments).await;

    // The example of the documentation loads, and has a conflict on purpose.
    let output = run(&["j1939", "table", "--table", table]).await;
    assert!(stdout(&output).contains("Hopper level, in %"));
    let notes = stderr(&output);
    assert!(
        notes.contains("SPN 190 of PGN 61444 is defined twice. Using the one of \"Workshop"),
        "{notes}"
    );
    let monitor = ["j1939", "monitor", "--file", log, "--table", table];
    let output = run(&[&monitor[..], &["--changes", "--json"]].concat()).await;
    let text = stdout(&output);
    assert_eq!(text.lines().count(), 1, "only the first one is new");
    let speed = &parse(&output)["result"]["parameters"][2];
    assert_eq!(speed["name"], "Engine speed, from the manual");
    assert_eq!(
        speed["sources"][0],
        "Workshop manual of the machine, page 12"
    );
    // Nobody knows what another program lost.
    assert!(
        stderr(&output).contains("Nobody knows"),
        "{}",
        stderr(&output)
    );

    for (wrong, reason) in [
        ("[sources]\n[[parameter]]\nspn = 1", "missing field"),
        ("nothing", "expected"),
    ] {
        std::fs::write(table, wrong).expect("it is written");
        let output = run(&monitor).await;
        assert_eq!(output.status.code(), Some(2));
        assert!(stderr(&output).contains(reason), "{}", stderr(&output));
    }
    std::fs::write(log, "not a recording\n").expect("it is written");
    let output = run(&monitor[..4]).await;
    assert_ne!(output.status.code(), Some(0));
    assert!(stderr(&output).contains("line 1 is not a CAN frame"));
    std::fs::remove_dir_all(directory).expect("it exists");
}

/// A directory for the files of a test, which removes it.
fn tempfile() -> std::path::PathBuf {
    let path = std::env::temp_dir().join(format!("interpres-j1939-{}", std::process::id()));
    std::fs::create_dir_all(&path).expect("it can be created");
    path
}

#[tokio::test]
async fn isobus_shows_who_is_heard() {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_can("1-3", Some("0001"), 0);
    let can = CanBus::new();
    let _service = serve_flags(&bus, &sysfs, can.adapters(), "can_listen = true").await;
    let run = async |lost: u64| {
        MACHINE.iter().for_each(|frame| can.send(frame));
        can.lose(lost);
        let arguments = [
            "isobus",
            "nodes",
            "candlelight-0001/can0",
            "--seconds",
            "1",
            "--wait",
            "0.3",
        ];
        cli(bus.address(), &arguments).await
    };
    let output = run(0).await;
    let live = stdout(&output);
    let file = recordings(&bus).pop().expect("there is one");
    let file = file.to_str().expect("it is text");
    let recorded = ["isobus", "nodes", "--file", file, "--wait", "0.3"];
    let again = cli("unix:path=/nonexistent", &recorded).await;
    // The duration depends on when each one stopped.
    let stable = |text: &str| -> Vec<String> {
        let lines = text.lines().skip(1);
        lines
            .map(|line| match line.split_once("  unknown") {
                Some((start, _)) => start[..18].into(),
                None if line.starts_with("     ") && !line.contains(':') => line[..18].into(),
                None => line.into(),
            })
            .collect()
    };
    assert_eq!(stable(stdout(&again)), stable(live));
    let terminal = "virtual terminal, agriculture and forestry, manufacturer 341, serial 1";
    assert!(live.starts_with("13 frames in "), "{live}");
    assert!(live.contains(&format!(" 26: {terminal}\n")), "{live}");
    assert!(live.contains("     00        11  "), "{live}");
    assert!(live.contains("  unknown\n"), "{live}");
    let request = "26 asked 00 for PGN 65253: no response observed";
    assert!(live.contains(&format!("{request}\n")), "{live}");

    let output = cli(
        "unix:path=/nonexistent",
        &[&recorded[..], &["--json"]].concat(),
    )
    .await;
    let result = &parse(&output)["result"];
    assert_eq!(result["nodes"][0]["name"], Value::Null);
    assert_eq!(result["nodes"][1]["name"]["function"], 29);
    assert_eq!(result["lost"]["frames"], 0);

    // The losses are next to the silence that they could explain.
    let output = run(7).await;
    let live = stdout(&output);
    assert!(live.contains("7 frames were lost.\n"), "{live}");
    assert!(
        live.contains(&format!("{request}. Frames were lost then")),
        "{live}"
    );
}

#[tokio::test]
async fn modbus_traffic_is_understood_without_sending() {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_mcp2221("1-2", None, 8);
    let line = SerialLine::new();
    let mut fake = I2cBus::new().adapters();
    let port = line.clone();
    fake.uart = Arc::new(move |_| port.adapter());
    let _service = serve_flags(&bus, &sysfs, fake, "modbus_read = true").await;
    let frame = |content: &[u8]| [content, &modbus::crc(content)].concat();
    let ask = frame(&[5, 3, 0, 100, 0, 2]);
    let mut wrong = frame(&[5, 3, 4, 0, 1, 0, 1]);
    wrong[3] ^= 0x10;
    // Everything together, as an adapter can deliver it.
    let traffic = [
        ask.clone(),
        frame(&[5, 3, 4, 0, 250, 0xff, 0x9c]),
        frame(&[6, 1, 0, 0, 0, 3]),
        frame(&[6, 0x81, 2]),
        ask.clone(),
        wrong.clone(),
        frame(&[7, 4, 0, 0, 0, 1]),
    ];
    line.greet(&traffic.concat());
    let sniff = ["modbus", "sniff"];
    let port = ["mcp2221-usb1-2/uart0", "--baud", "9600", "--seconds", "2"];
    let output = cli(bus.address(), &[&sniff[..], &port].concat()).await;
    let live = stdout(&output);
    let shown: Vec<_> = live
        .lines()
        .take(9)
        .map(|line| {
            let words: Vec<_> = line[12..].split_whitespace().collect();
            words.join(" ")
        })
        .collect();
    let invalid: Vec<_> = wrong.iter().map(|byte| format!("{byte:02X}")).collect();
    assert_eq!(
        shown,
        [
            "device 5 asked: read holding registers 100 to 101",
            "device 5 100 to 101 = 250 65436",
            "device 6 asked: read coils 0 to 2",
            "device 6 refused to read coils: it does not have this address (exception 2)",
            "device 5 asked: read holding registers 100 to 101",
            &format!("invalid: {}", invalid.join(" ")),
            "device 5 no response observed to: read holding registers 100 to 101. Something wrong \
             was heard meanwhile, which could be the response",
            "device 7 asked: read input registers 0",
            "device 7 no response observed to: read input registers 0",
        ],
        "{live}"
    );
    let end = "6 frames, 1 groups of bytes without a valid frame, 2 requests with no response";
    assert!(live.contains(end), "{live}");
    assert!(line.was_opened_to_listen());
    assert!(line.pending().is_empty(), "something was sent");

    let session = std::fs::read_dir(bus.directory().join("sessions")).expect("it exists");
    let path = session.last().expect("there is one").expect("ok").path();
    let file = path.join("transacciones.jsonl");
    let file = file.to_str().expect("it is text");
    let recorded = [&sniff[..], &["--file", file]].concat();
    let output = cli("unix:path=/nonexistent", &recorded).await;
    assert_eq!(stdout(&output), live, "{}", stderr(&output));
    let output = cli(
        "unix:path=/nonexistent",
        &[&recorded[..], &["--json"]].concat(),
    )
    .await;
    let lines: Vec<Value> = stdout(&output)
        .lines()
        .map(|line| serde_json::from_str(line).expect("it is JSON"))
        .collect();
    assert_eq!(lines[1]["result"]["data"]["registers"], json!([250, 65436]));
    assert_eq!(lines[6]["result"]["doubtful"], true);
    let summary = &lines[9]["result"]["summary"];
    assert_eq!(summary["invalid"], 1);
    // Nothing confirms that an MCP2221 counts them, so there is no zero to show.
    assert!(live.contains("does not report reception errors"), "{live}");
    assert_eq!(summary["reception_errors"], Value::Null);
    let text = std::fs::read_to_string(file).expect("it reads");
    let counted = text.replace(
        r#""reception_errors":"unavailable""#,
        r#""reception_errors":"available""#,
    );
    assert_ne!(counted, text);
    let copy = bus.directory().join("counted.jsonl");
    std::fs::write(&copy, counted).expect("it is written");
    let copy = copy.to_str().expect("it is text");
    let output = cli(
        "unix:path=/nonexistent",
        &[&sniff[..], &["--file", copy]].concat(),
    )
    .await;
    assert!(!stdout(&output).contains("reception errors"));
}

#[tokio::test]
async fn a_session_is_exported_verified_and_opened_without_interpres() {
    use std::os::unix::fs::PermissionsExt as _;

    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_can("1-3", Some("0001"), 0);
    let can = CanBus::new();
    let _service = serve_flags(&bus, &sysfs, can.adapters(), "can_listen = true").await;
    let run = async |arguments: &[&str]| cli(bus.address(), arguments).await;
    run(&["session", "open", "Client A"]).await;
    can.send("123#0102");
    let monitor = [
        "can",
        "monitor",
        "candlelight-0001/can0",
        "--bitrate",
        "250000",
    ];
    run(&[&monitor[..], &["--seconds", "0.5"]].concat()).await;
    let open = parse(&run(&["session", "list", "--json"]).await)["result"][0]["id"].clone();
    let id = open.as_str().expect("it is text");
    let package = bus.directory().join("package.tar.zst");
    let package = package.to_str().expect("it is text");

    // It is still open.
    let export = ["session", "export", id, "--output", package];
    let output = run(&export).await;
    assert_ne!(output.status.code(), Some(0));
    assert!(
        stderr(&output).contains("session close"),
        "{}",
        stderr(&output)
    );
    assert!(!std::path::Path::new(package).exists());

    run(&["session", "close"]).await;
    let output = run(&["session", "export", "--output", package, "--json"]).await;
    assert!(stderr(&output).contains("passwords"), "{}", stderr(&output));
    let hash = parse(&output)["result"]["sha256"].clone();
    let details = std::fs::metadata(package).expect("it exists");
    assert_eq!(details.permissions().mode() & 0o777, 0o600);
    assert_eq!(parse(&output)["result"]["size"], details.len());
    // An existing file is not replaced.
    assert_ne!(run(&export).await.status.code(), Some(0));
    assert_eq!(std::fs::metadata(package).expect("ok").len(), details.len());

    let verify = ["session", "verify", package];
    let output = cli("unix:path=/nonexistent", &verify).await;
    assert!(
        stdout(&output).contains("not who made it"),
        "{}",
        stderr(&output)
    );
    let output = cli(
        "unix:path=/nonexistent",
        &[&verify[..], &["--json"]].concat(),
    )
    .await;
    assert_eq!(parse(&output)["result"]["sha256"], hash);
    let files = &parse(&output)["result"]["files"];
    assert_eq!(*files, json!(["can0.log", "transacciones.jsonl"]));

    // The commands of `docs/sessions.md`.
    let shell = |script: &str| {
        let output = Command::new("sh")
            .args(["-ec", script])
            .current_dir(bus.directory())
            .env("LC_ALL", "C")
            .env("ID", id)
            .output()
            .expect("there is a shell");
        String::from_utf8_lossy(&[output.stdout, output.stderr].concat()).into_owned()
    };
    let by_hand = "sha256sum package.tar.zst; tar --zstd -xf package.tar.zst; cd $ID; \
                   sed -n 's/^\"\\(.*\\)\" = \"\\([0-9a-f]\\{64\\}\\)\"$/\\2  \\1/p' sesion.toml \
                   | sha256sum -c";
    let text = shell(by_hand);
    assert!(text.contains(hash.as_str().expect("it is text")), "{text}");
    let good = "can0.log: OK\ntransacciones.jsonl: OK\n";
    assert!(text.ends_with(good), "{text}");
    let log = shell("cat $ID/can0.log");
    assert!(log.ends_with("can0 123#0102\n"), "{log}");

    // One byte is enough.
    shell(
        "sed -i s/0102/0103/ $ID/can0.log; tar --zstd -cf package.tar.zst $ID/sesion.toml \
           $ID/transacciones.jsonl $ID/can0.log",
    );
    let output = cli("unix:path=/nonexistent", &verify).await;
    assert_ne!(output.status.code(), Some(0));
    let text = stderr(&output);
    assert!(
        text.contains("The package was altered: can0.log changed"),
        "{text}"
    );
}

/// The blocks of a kind in a document.
fn blocks<'a>(document: &'a str, kind: &str) -> Vec<&'a str> {
    let start = format!("```{kind}\n");
    let parts = document.split(&start).skip(1);
    parts
        .map(|part| part.split("```").next().expect("it is there"))
        .collect()
}

#[tokio::test]
async fn the_scripts_of_the_guide_work() {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_mcp2221("1-2", Some("0001"), 8);
    let (i2c, chip, adc) = (I2cBus::new(), GpioChip::new(4), AdcInput::default());
    add_bme280(&i2c, 0x76, 0x60);
    adc.set(0, 300, Some(2.0));
    let _service = serve_adapters(&bus, &sysfs, adapters(&i2c, &chip, &adc)).await;
    let guide = include_str!("../../../docs/scripts.md");
    let scripts = blocks(guide, "script");
    assert_eq!(scripts.len(), 3);
    let run = async |script: &str, more: &[&str]| {
        let path = bus.directory().join("bme280.txt");
        std::fs::write(&path, script).expect("it is written");
        let path = path.to_str().expect("it is text");
        cli(bus.address(), &[&["script", "run", path], more].concat()).await
    };
    for script in &scripts[1..] {
        let output = run(script, &[]).await;
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    }
    let output = run(scripts[2], &[]).await;
    let text = stdout(&output);
    assert!(text.contains("the script allows it: No response"), "{text}");
    assert!(text.contains("Not compared"), "{text}");

    // The commands of the guide, with their exact output.
    let output = run(scripts[0], &["--yes"]).await;
    let path = bus.directory().join("bme280.txt");
    let check = ["script", "check", path.to_str().expect("it is text")];
    let checked = cli("unix:path=/nonexistent", &check).await;
    let shown = blocks(guide, "console")[0];
    let expected = format!(
        "$ interpres-cli script check bme280.txt\n{}$ interpres-cli script run bme280.txt --yes\n{}",
        stdout(&checked),
        stdout(&output)
    );
    assert_eq!(shown, expected);
}

#[tokio::test]
async fn a_script_is_checked_first_and_stops_at_a_failure() {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_mcp2221("1-2", Some("0001"), 8);
    let (i2c, chip, adc) = (I2cBus::new(), GpioChip::new(4), AdcInput::default());
    add_bme280(&i2c, 0x76, 0x58);
    let (service, polkit) = serve_adapters(&bus, &sysfs, adapters(&i2c, &chip, &adc)).await;
    let path = bus.directory().join("script.txt");
    let run = async |script: &str, more: &[&str]| {
        std::fs::write(&path, script).expect("it is written");
        let path = path.to_str().expect("it is text");
        cli(bus.address(), &[&["script", "run", path], more].concat()).await
    };
    let transactions = || {
        let sessions = std::fs::read_dir(bus.directory().join("sessions")).expect("it exists");
        let sessions = sessions.map(|entry| entry.expect("it is readable").path());
        let mut all = String::new();
        for session in sessions.filter(|path| path.is_dir()) {
            let file = session.join("transacciones.jsonl");
            all += &std::fs::read_to_string(file).unwrap_or_default();
        }
        all.lines().count()
    };

    // An error on the last line: nothing runs.
    let output = run("bus i2c\n[0x76 0xd0 r]\n  [0x76 0xd0 r", &[]).await;
    assert_eq!(output.status.code(), Some(2));
    let text = stderr(&output);
    assert!(text.contains("script.txt, line 3:"), "{text}");
    assert!(text.contains("`]` is missing"), "{text}");
    assert_eq!((stdout(&output), transactions()), ("", 0));
    let output = run("bus i2c\n[0x76", &["--json"]).await;
    assert_eq!(parse(&output)["error"]["code"], "usage");

    // The third operation fails, and the fourth does not run.
    let script = "bus i2c\n[0x76 0xd0 r]\n[0x20 r]\n[0x76 0xd0 r]\nscan";
    let output = run(script, &[]).await;
    assert_eq!(output.status.code(), Some(5));
    let text = stderr(&output);
    assert!(text.contains("Line 3, `[0x20 r]`: No response"), "{text}");
    assert!(text.contains("The 2 steps after it did not run"), "{text}");
    assert_eq!(transactions(), 2);
    let output = run(&script.replace("[0x20", "allow-fail [0x20"), &["--json"]).await;
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let lines: Vec<Value> = stdout(&output)
        .lines()
        .map(|line| serde_json::from_str(line).expect("it is JSON"))
        .collect();
    assert_eq!(lines.len(), 5);
    assert_eq!(lines[1]["result"]["answer"]["data"], "58");
    assert_eq!(lines[2]["result"]["state"], "failed");
    assert_eq!(lines[2]["result"]["answer"]["code"], "no_response");

    // Another identifier.
    let output = run("bus i2c\n[0x76 0xd0 r]\nexpect 0x60", &[]).await;
    assert_eq!(output.status.code(), Some(5));
    let text = stderr(&output);
    assert!(text.contains("Expected 0x60, but received 0x58"), "{text}");

    // Writes are listed, and need acceptance and their own authorization.
    let before = transactions();
    let script = "bus i2c\nvoltage 3.3\n[0x76 0xf4 0x27]\nbus gpio\nvoltage 5\nset 1 high\nget 1";
    let output = run(script, &[]).await;
    assert_eq!(output.status.code(), Some(2));
    let text = stderr(&output);
    for line in [
        "It writes 2 times:",
        "line 3    mcp2221-0001/i2c  [0x76 0xf4 0x27]  (3.3 V)",
        "line 6    mcp2221-0001/gpio  set 1 high  (5 V)",
        "Nothing was sent",
    ] {
        assert!(text.contains(line), "{line}\n{text}");
    }
    assert_eq!(transactions(), before);
    let output = run(script, &["--yes"]).await;
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(chip.outputs().is_empty(), "they are inputs again");
    polkit.answer(Answer::Decline);
    let denied = script.replace("[0x76 0xf4", "allow-fail [0x76 0xf4");
    let output = run(&denied, &["--yes"]).await;
    assert_eq!(output.status.code(), Some(4), "{}", stderr(&output));
    assert!(stderr(&output).contains("Line 3"), "{}", stderr(&output));

    // It must be clear which bus it is.
    sysfs.plug_mcp2221("1-3", Some("0002"), 9);
    service.send(()).await.expect("it is running");
    let script = "bus i2c\n[0x76 0xd0 r]";
    let mut output = run(script, &[]).await;
    for _ in 0..50 {
        if output.status.code() != Some(0) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        output = run(script, &[]).await;
    }
    assert_eq!(output.status.code(), Some(2));
    assert!(
        stderr(&output).contains("several i2c buses"),
        "{}",
        stderr(&output)
    );
    let output = run(script, &["--bus", "mcp2221-0002/i2c"]).await;
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let output = run(script, &["--bus", "mcp2221-0009/i2c"]).await;
    assert!(
        stderr(&output).contains("not connected"),
        "{}",
        stderr(&output)
    );
}

/// What the equivalent commands of Glossa promise.
#[tokio::test]
async fn a_copied_command_does_the_same_operation() {
    use interpres_client::{Client, I2cMessage, I2cReadRequest, I2cTransferRequest};
    use interpres_common::command;

    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_mcp2221("1-2", Some("0001"), 8);
    let i2c = I2cBus::new();
    i2c.add(0x50, &[(0x0010, &[1, 2, 3])]);
    i2c.add(0x76, &[(0xd0, &[0x60, 0x61])]);
    let _service = serve_with(&bus, &sysfs, &i2c).await;
    let connection = connection::Builder::address(bus.address()).build().await;
    let connection = connection.expect("it connects");
    let client = Client::with_connection(&connection)
        .await
        .expect("it works");
    let sessions = bus.directory().join("sessions");

    // The last record, without what depends on the moment.
    let last = || {
        let session = std::fs::read_dir(&sessions)
            .expect("it exists")
            .map(|entry| entry.expect("it is readable").path())
            .find(|path| path.is_dir())
            .expect("there is one");
        let text = std::fs::read_to_string(session.join("transacciones.jsonl")).expect("ok");
        let last = text.lines().last().expect("there is one");
        let mut last: Value = serde_json::from_str(last).expect("it is JSON");
        let fields = last.as_object_mut().expect("it is an object");
        for changing in [
            "seq",
            "time",
            "elapsed_us",
            "intent",
            "client",
            "duration_us",
        ] {
            fields.remove(changing);
        }
        last
    };
    // A person pastes it in a shell.
    let paste = async |command: String| {
        let expected = last();
        let script = command.replace("interpres-cli", env!("CARGO_BIN_EXE_interpres-cli"));
        let address = bus.address().to_owned();
        let output = tokio::task::spawn_blocking(move || {
            Command::new("sh")
                .args(["-c", &script])
                .env("DBUS_SYSTEM_BUS_ADDRESS", address)
                .output()
                .expect("there is a shell")
        });
        let output = output.await.expect("it ends");
        assert_eq!(
            output.status.code(),
            Some(0),
            "{command}: {}",
            stderr(&output)
        );
        assert_eq!(last(), expected, "{command}");
        expected
    };

    let name = "mcp2221-0001/i2c";
    for (address, register, register_bytes, length) in
        [(0x76, 0xd0, 1, 1), (0x76, 0xd0, 1, 2), (0x50, 0x0010, 2, 3)]
    {
        let request = I2cReadRequest {
            address,
            register,
            register_bytes,
            length,
            clock_hz: 0,
        };
        client.acquire(name).await.expect("it is free");
        client.i2c_read(name, request).await.expect("it answers");
        client.release(name).await.expect("it is ours");
        let done = paste(command::i2c_read(name, &request)).await;
        assert_eq!(done["operation"], "i2c.read", "{done}");
    }
    for (address, memory_confirmed) in [(0x76, false), (0x50, true)] {
        let request = I2cTransferRequest {
            address,
            messages: vec![I2cMessage::write(vec![0x10, 0x27])],
            clock_hz: 0,
            memory_confirmed,
        };
        client.acquire(name).await.expect("it is free");
        client.declare_voltage(name, 3300).await.expect("valid");
        client.i2c_transfer(name, &request).await.expect("it works");
        client.release(name).await.expect("it is ours");
        let done = paste(command::i2c_write(name, &request, Some(3300))).await;
        assert_eq!(done["written"], "1027", "{done}");
    }
}

#[tokio::test]
async fn a_report_is_the_same_from_the_session_and_from_its_file() {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_mcp2221("1-2", Some("0001"), 10);
    let i2c = I2cBus::new();
    add_bme280(&i2c, 0x76, 0x60);
    let _service = serve_with(&bus, &sysfs, &i2c).await;
    let run = async |arguments: &[&str]| cli(bus.address(), arguments).await;
    run(&["session", "open", "Client A"]).await;
    let read = ["i2c", "read", "mcp2221-0001/i2c", "0x76", "-r", "0xd0"];
    let output = run(&read).await;
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let list = parse(&run(&["session", "list", "--json"]).await);
    let id = list["result"][0]["id"]
        .as_str()
        .expect("it is text")
        .to_owned();
    let path = |name: &str| bus.directory().join(name).display().to_string();
    let (package, first, second) = (path("p.tar.zst"), path("1.html"), path("2.html"));
    let report = |session: &str, output: &str| {
        let all = ["session", "report", session, "--output", output];
        let more = [
            "--technician",
            "Ana",
            "--language",
            "es",
            "--exclude",
            "writes",
        ];
        [&all[..], &more]
            .concat()
            .into_iter()
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    let arguments = report(&id, &first);
    let arguments: Vec<_> = arguments.iter().map(String::as_str).collect();
    assert_ne!(run(&arguments).await.status.code(), Some(0), "it is open");
    run(&["session", "close"]).await;
    let output = run(&arguments).await;
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    // An existing file is not replaced.
    assert_ne!(run(&arguments).await.status.code(), Some(0));
    run(&["session", "export", &id, "--output", &package]).await;
    let arguments = report(&package, &second);
    let arguments: Vec<_> = arguments.iter().map(String::as_str).collect();
    let output = cli("unix:path=/nonexistent", &arguments).await;
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let read = |path: &str| std::fs::read_to_string(path).expect("it exists");
    // Exporting again gives the same file, so the hash is the same too.
    assert_eq!(read(&first), read(&second));
    assert!(read(&first).contains("dejó afuera estas partes: Escrituras."));
    let output = run(&["session", "report", &id, "--exclude", "failures"]).await;
    assert!(
        stderr(&output).contains("measurements"),
        "{}",
        stderr(&output)
    );
}

/// The traffic that the bench uses, with the results that a person compares.
#[tokio::test]
async fn the_traffic_of_the_bench_has_its_known_results() {
    let traffic = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/data");
    let read = |name: &str| std::fs::read_to_string(format!("{traffic}/{name}")).expect("exists");
    let log = format!("{traffic}/machine.log");
    let nobody = "unix:path=/nonexistent";
    let output = cli(nobody, &["j1939", "monitor", "--file", &log, "--changes"]).await;
    assert_eq!(stdout(&output), read("machine-j1939.txt"));
    let output = cli(nobody, &["isobus", "nodes", "--file", &log]).await;
    assert_eq!(stdout(&output), read("machine-isobus.txt"));

    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_mcp2221("1-2", None, 8);
    let line = SerialLine::new();
    let mut fake = I2cBus::new().adapters();
    let port = line.clone();
    fake.uart = Arc::new(move |_| port.adapter());
    let _service = serve_flags(&bus, &sysfs, fake, "modbus_read = true").await;
    let network = read("network.txt");
    let frames = network.lines().filter(|line| !line.starts_with('#'));
    let bytes: Vec<u8> = frames
        .filter_map(|line| line.split(' ').nth(1))
        .flat_map(|frame| (0..frame.len()).step_by(2).map(|at| &frame[at..at + 2]))
        .map(|byte| u8::from_str_radix(byte, 16).expect("it is hexadecimal"))
        .collect();
    line.greet(&bytes);
    let sniff = ["modbus", "sniff", "mcp2221-usb1-2/uart0", "--baud", "9600"];
    let output = cli(bus.address(), &[&sniff[..], &["--seconds", "2"]].concat()).await;
    let shown: String = stdout(&output)
        .lines()
        .take_while(|line| !line.is_empty())
        .map(|line| line[12..].split_whitespace().collect::<Vec<_>>().join(" ") + "\n")
        .collect();
    assert_eq!(shown, read("network-modbus.txt"));
}

/// A PLC of the network that answers the registers of the example. The register 9
/// does not exist. Returns its address and how many requests arrived.
fn network_device() -> (String, Arc<std::sync::atomic::AtomicUsize>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("it opens");
    let address = listener.local_addr().expect("it has one").to_string();
    let asked = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let count = Arc::clone(&asked);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.expect("it connects");
            let mut request = [0; 12];
            while stream.read_exact(&mut request).is_ok() {
                count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let [high, low, _, _, _, _, unit, function, _, start, _, length] = request;
                let content = match (function, start, length) {
                    (_, 9, _) => vec![function | 0x80, 2],
                    (1, ..) => vec![1, 1, 1],
                    (4, ..) => vec![4, 2, 0xff, 0x9c],
                    (_, _, 1) => vec![3, 2, 0x08, 0xfc],
                    (_, 100, _) => vec![3, 4, 0x08, 0xfc, 0xff, 0x9c],
                    _ => vec![3, 4, 0, 1, 0, 2],
                };
                let length = u8::try_from(content.len() + 1).expect("it is short");
                let answer = [&[high, low, 0, 0, 0, length, unit][..], &content].concat();
                stream.write_all(&answer).expect("it is sent");
            }
        }
    });
    (address, asked)
}

#[tokio::test]
async fn a_network_device_is_read_as_in_the_guide() {
    let bus = Bus::start_for_current_user();
    let adapters = I2cBus::new().adapters();
    let _service = serve_flags(&bus, &Sysfs::new(), adapters, "modbus_read = true").await;
    let (address, asked) = network_device();
    let asked = || asked.load(std::sync::atomic::Ordering::SeqCst);

    let guide = include_str!("../../../docs/protocols/modbus.md");
    let (_, example) = guide
        .split_once("$ interpres-cli modbus tcp read 192.168.1.50 ")
        .expect("the guide has it");
    let (arguments, example) = example.split_once('\n').expect("it has an output");
    let (shown, _) = example.split_once("```").expect("it ends");
    let read = ["modbus", "tcp", "read", &address];
    let arguments: Vec<_> = arguments.split_whitespace().collect();
    let output = cli(bus.address(), &[&read[..], &arguments].concat()).await;
    let notes = stderr(&output);
    assert_eq!(stdout(&output), shown, "{notes}");
    assert!(notes.contains("sends requests") && !notes.contains("gateway"));

    let map = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/protocols/modbus-example.toml"
    );
    let output = cli(bus.address(), &[&read[..], &["--map", map]].concat()).await;
    let text = stdout(&output);
    for value in ["230.0 V", "131.073 kWh", "-10.0 °C"] {
        assert!(text.contains(value), "{text}{}", stderr(&output));
    }

    // The command that Glossa shows, behind a gateway.
    let request = modbus::ReadRequest::new(1, modbus::ReadFunction::HoldingRegisters, 100, 2);
    let request = request.expect("it is valid");
    let command = interpres_common::command::modbus_tcp_read(&address, 7, &request);
    let direct = command.split_whitespace().skip(1).chain(["--json"]);
    let output = cli(bus.address(), &direct.collect::<Vec<_>>()).await;
    assert!(stderr(&output).contains("gateway"));
    let result = &parse(&output)["result"];
    assert_eq!(result["registers"], json!([2300, 65436]));
    assert_eq!(
        (&result["device"], &result["address"]),
        (&json!(7), &json!(address))
    );

    let output = cli(bus.address(), &[&read[..], &["holding", "9"]].concat()).await;
    assert_eq!(output.status.code(), Some(5));
    let notes = stderr(&output);
    assert!(notes.contains("exception 2"), "{notes}");

    // None of these reaches the device.
    let before = asked();
    for wrong in [
        &["holding", "100", "--every", "0.2"][..],
        &["holding", "100", "--unit", "250"],
        &["write", "9"],
        &["holding", "100", "126"],
    ] {
        let output = cli(bus.address(), &[&read[..], wrong].concat()).await;
        assert!(!output.status.success(), "{wrong:?}");
    }
    let output = cli(
        bus.address(),
        &[&read[..], &["input", "0", "--every", "0.2"]].concat(),
    )
    .await;
    assert!(stderr(&output).contains("1 second"), "{}", stderr(&output));
    assert_eq!(asked(), before);
}

#[tokio::test]
async fn a_repeated_reading_ends_with_ctrl_c_and_frees_the_device() {
    let bus = Bus::start_for_current_user();
    let adapters = I2cBus::new().adapters();
    let _service = serve_flags(&bus, &Sysfs::new(), adapters, "modbus_read = true").await;
    let (address, asked) = network_device();
    let read = ["modbus", "tcp", "read", &address, "input", "0"];
    let child = Command::new(env!("CARGO_BIN_EXE_interpres-cli"))
        .args(read)
        .args(["--every", "1"])
        .env("DBUS_SYSTEM_BUS_ADDRESS", bus.address())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("it starts");
    let asked = || asked.load(std::sync::atomic::Ordering::SeqCst);
    while asked() < 3 {
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    let mut interrupt = Command::new("kill");
    let interrupt = interrupt.args(["-INT", &child.id().to_string()]).status();
    assert!(interrupt.expect("it runs").success());
    let output = tokio::task::spawn_blocking(|| child.wait_with_output()).await;
    let output = output.expect("no panic").expect("it ends");
    assert!(output.status.success(), "{}", stderr(&output));
    let text = stdout(&output);
    assert!(text.matches("0 = 65436").count() >= 2, "{text}");
    // Another one can read it at once.
    let output = cli(bus.address(), &read).await;
    assert_eq!(stdout(&output), "0 = 65436\n", "{}", stderr(&output));
}

#[tokio::test]
async fn modbus_registers_are_read_with_a_map_or_directly() {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_mcp2221("1-2", None, 8);
    let line = SerialLine::new();
    let mut fake = I2cBus::new().adapters();
    let port = line.clone();
    fake.uart = Arc::new(move |_| port.adapter());
    let _service = serve_flags(&bus, &sysfs, fake, "modbus_read = true").await;
    let device = std::thread::spawn({
        let line = line.clone();
        move || {
            let frame = |content: &[u8]| [content, &modbus::crc(content)].concat();
            for answer in [
                // The groups of the example: a coil, holding and input registers.
                frame(&[5, 1, 1, 1]),
                frame(&[5, 3, 2, 0x08, 0xfc]),
                frame(&[5, 3, 4, 0, 1, 0, 2]),
                frame(&[5, 4, 2, 0xff, 0x9c]),
                frame(&[5, 3, 4, 0, 250, 0xff, 0x9c]),
                frame(&[5, 0x83, 2]),
            ] {
                while line.pending().is_empty() {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                line.send(&answer);
            }
        }
    });
    let read = ["modbus", "read", "mcp2221-usb1-2/uart0", "--baud", "9600"];
    let read = [&read[..], &["--device", "5"]].concat();
    let level = ["--voltage", "rs485"];
    let map = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/protocols/modbus-example.toml"
    );

    let output = cli(bus.address(), &[&read[..], &["holding", "100"]].concat()).await;
    assert!(stderr(&output).contains("--voltage"), "{}", stderr(&output));

    let output = cli(
        bus.address(),
        &[&read[..], &level, &["--map", map]].concat(),
    )
    .await;
    let notes = stderr(&output);
    assert!(notes.contains("sends requests"), "{notes}");
    let words = |line: &str| line.split_whitespace().collect::<Vec<_>>().join(" ");
    let shown: Vec<_> = stdout(&output).lines().map(words).collect();
    assert_eq!(
        shown,
        [
            "Running on",
            "Battery voltage 230.0 V",
            "Energy 131.073 kWh",
            "Temperature -10.0 °C"
        ],
        "{notes}"
    );

    // The command that Glossa shows.
    let request = modbus::ReadRequest::new(5, modbus::ReadFunction::HoldingRegisters, 100, 2);
    let settings = interpres_client::UartSettings {
        baud: 9600,
        data_bits: 8,
        parity: interpres_client::UartParity::None,
        stop_bits: 1,
    };
    let command = interpres_common::command::modbus_read(
        "mcp2221-usb1-2/uart0",
        &settings,
        &request.expect("it is valid"),
        Some(interpres_client::RS485_MV),
    );
    let direct = command.split_whitespace().skip(1).chain(["--json"]);
    let direct: Vec<_> = direct.collect();
    let output = cli(bus.address(), &direct).await;
    let result = &parse(&output)["result"];
    assert_eq!(result["registers"], json!([250, 65436]));
    assert_eq!(result["start"], 100);

    let output = cli(
        bus.address(),
        &[&read[..], &level, &["holding", "9"]].concat(),
    )
    .await;
    assert_eq!(output.status.code(), Some(5));
    assert!(
        stderr(&output).contains("exception 2"),
        "{}",
        stderr(&output)
    );
    device.join().expect("every request arrived once");
    assert!(line.pending().is_empty());

    // Not even the syntax allows a write.
    let output = cli(
        bus.address(),
        &[&read[..], &level, &["write", "9"]].concat(),
    )
    .await;
    assert_eq!(output.status.code(), Some(2));
}

#[tokio::test]
async fn a_flash_memory_is_identified_and_copied() {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_spi("1-5", Some("0001"), 0, 1);
    let content: Vec<u8> = (0..=255).cycle().take(64 * 1024).collect();
    let mut memory = Flash {
        identity: [0xef, 0x40, 0x10],
        memory: content.clone(),
        parameters: Flash::parameters(64 * 1024, false),
        ..Flash::default()
    };
    let spi = SpiBus::memory(memory.clone());
    let (service, _polkit) = serve_adapters(&bus, &sysfs, spi.adapters()).await;
    let run = async |more: &[&str]| cli(bus.address(), &[&["flash"], more].concat()).await;
    let place = ["simulated-0001/spi", "--voltage", "3.3"];

    let output = run(&[&["identify"], &place[..]].concat()).await;
    assert_eq!(
        stdout(&output),
        "JEDEC ID      ef 40 10\nManufacturer  Winbond\nMemory        not known\n\
         Capacity      65536 bytes, the memory says it\n"
    );
    let guide = include_str!("../../../docs/protocols/spi.md").replace("\n   ", "\n");
    let command = "$ interpres-cli flash identify simulated-0001/spi --voltage 3.3\n";
    assert!(guide.contains(&format!("{command}{}```", stdout(&output))));
    let output = run(&[&["dump"], &place[..], &["--json"]].concat()).await;
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let dump = &parse(&output)["result"];
    assert_eq!(dump["complete"], true);
    assert_eq!(dump["comparison"], "identical");
    assert_eq!(dump["identity"]["name"], Value::Null);
    let session = dump["session"].as_str().expect("a session");
    let directory = bus.directory().join("sessions").join(session);
    let file = directory.join(dump["file"].as_str().expect("a file"));
    assert!(std::fs::read(file).expect("it exists") == content);
    let output = run(&[&["erase"], &place[..]].concat()).await;
    assert_eq!(output.status.code(), Some(2));

    // An unreliable copy is not a success.
    drop(service);
    memory.unstable = Some(16);
    let bus = Bus::start_for_current_user();
    let spi = SpiBus::memory(memory);
    let (_service, _polkit) = serve_adapters(&bus, &sysfs, spi.adapters()).await;
    let output = cli(bus.address(), &[&["flash", "dump"], &place[..]].concat()).await;
    assert_eq!(output.status.code(), Some(5));
    let text = stdout(&output);
    assert!(
        text.contains("UNRELIABLE") && text.contains("0x10"),
        "{text}"
    );
    assert!(text.contains("memoria-1.bin"), "{text}");
}

#[tokio::test]
async fn ble_shows_what_the_document_says() {
    let bus = Bus::start_for_current_user();
    let bluez = Bluez::start(&bus).await;
    bluez.nearby("C4:11:22:33:44:55", Some("Station"), -61);
    bluez.nearby("D0:00:00:00:00:01", None, -88);
    bluez.greet(&[0xc4, 0x09]);
    let _service = serve_with(&bus, &Sysfs::new(), &I2cBus::new()).await;
    let examples = documented(include_str!("../../../docs/protocols/ble.md"));
    assert_eq!(examples.len(), 4);
    for (arguments, expected) in examples {
        let output = cli(bus.address(), &arguments).await;
        let error = stderr(&output);
        assert_eq!(stdout(&output), expected, "{arguments:?} {error}");
    }
    assert!(!bluez.calls().iter().any(|call| call.contains("Write")));

    let run = async |arguments: &[&str]| cli(bus.address(), arguments).await;
    let output = run(&["ble", "scan", "--seconds", "1", "--json"]).await;
    let devices = &parse(&output)["result"];
    assert_eq!(devices[0]["rssi_dbm"], -61);
    assert_eq!(devices[1]["name"], json!(null));
    let station = "c4:11:22:33:44:55";
    let output = run(&["ble", "inspect", station, "--json"]).await;
    let services = &parse(&output)["result"];
    assert_eq!(services[0]["characteristics"][0]["handle"], 11);
    let output = run(&["ble", "read", station, "0x000b", "--json"]).await;
    assert_eq!(parse(&output)["result"]["data"], "57");
    let watch = ["ble", "watch", station, "2a6e", "--seconds", "1", "--json"];
    assert!(stdout(&run(&watch).await).contains("\"data\":\"c409\""));

    let output = run(&["ble", "read", station, "2a6e"]).await;
    assert_eq!(output.status.code(), Some(2), "{}", stderr(&output));
    assert!(stderr(&output).contains("It permits: notify"));
    let output = run(&["ble", "read", station, "2aff"]).await;
    assert!(stderr(&output).contains("ble inspect"));
    let output = run(&["ble", "read", station, "battery"]).await;
    assert_eq!(output.status.code(), Some(2));
    bluez.power(Some("off"));
    let output = run(&["ble", "scan", "--seconds", "1"]).await;
    assert!(stderr(&output).contains("bluetoothctl power on"));
}

#[tokio::test]
async fn the_traffic_of_a_device_is_recorded() {
    let bus = Bus::start_for_current_user();
    let _bluez = Bluez::start(&bus).await;
    let air = AirTraffic::default();
    let (sysfs, flags) = (Sysfs::new(), "ble_capture = true");
    let _service = serve_flags(&bus, &sysfs, air.adapters(), flags).await;
    let station = "c4:11:22:33:44:55";
    let connection = connection::Builder::address(bus.address()).build().await;
    let connection = connection.expect("it connects");
    let client = interpres_client::Client::with_connection(&connection)
        .await
        .expect("it works");
    let speak = tokio::spawn(async move {
        while !client
            .ble_traffic()
            .await
            .expect("it answers")
            .progress
            .active
        {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        air.announce([0xc4, 0x11, 0x22, 0x33, 0x44, 0x55]);
        air.announce([0xd0, 0, 0, 0, 0, 1]);
    });
    let output = cli(
        bus.address(),
        &["ble", "capture", station, "--seconds", "2"],
    )
    .await;
    speak.await.expect("it speaks");
    let (text, notes) = (stdout(&output), stderr(&output));
    assert!(output.status.success(), "{notes}");
    for expected in [
        "1 packets in",
        "Left out: 1 of other devices or unknown, and 0 that can have keys.",
        "trafico-1.btsnoop",
    ] {
        assert!(text.contains(expected), "{expected}: {text}");
    }
    assert!(notes.contains("Ask whoever owns it") && notes.contains("Connect to the device now"));
    let guide = include_str!("../../../docs/protocols/ble.md");
    assert!(guide.contains("interpres-cli ble capture C4:11:22:33:44:55 --seconds 60"));
    let output = cli(
        bus.address(),
        &["ble", "capture", station, "--seconds", "3601"],
    )
    .await;
    assert_eq!(output.status.code(), Some(2));
}

#[tokio::test]
async fn wifi_shows_what_the_document_says() {
    let bus = Bus::start_for_current_user();
    let points = vec![
        AccessPoint::new("Workshop", "02:00:00:00:00:01", 2437, 71),
        AccessPoint {
            age: Some(40),
            ..AccessPoint::new("Workshop", "02:00:00:00:00:02", 5500, 88)
        },
        AccessPoint {
            ssid: Vec::new(),
            flags: 0,
            rsn: 0,
            age: None,
            ..AccessPoint::new("", "02:00:00:00:00:03", 5180, 20)
        },
    ];
    let manager = NetworkManager::start(&bus, points, Some(0)).await;
    let mut adapters = I2cBus::new().adapters();
    adapters.wifi = Arc::new(|_| {
        vec![interpres::wifi::Signal {
            bssid: [2, 0, 0, 0, 0, 1],
            dbm: -47,
            age_ms: 5,
        }]
    });
    let _service = serve_adapters(&bus, &Sysfs::new(), adapters).await;
    // The clock can change of second between the network and the command.
    let seconds = |text: &str| {
        text.replace("    41 s", "    40 s")
            .replace("     1 s ", "     0 s ")
    };
    let examples = documented(include_str!("../../../docs/protocols/wifi.md"));
    assert_eq!(examples.len(), 3);
    for (arguments, expected) in examples {
        let output = cli(bus.address(), &arguments).await;
        let error = stderr(&output);
        assert_eq!(seconds(stdout(&output)), expected, "{arguments:?} {error}");
    }

    let run = async |arguments: &[&str]| cli(bus.address(), arguments).await;
    let status = &parse(&run(&["wifi", "status", "--json"]).await)["result"][0];
    assert_eq!(status["network"]["signal_dbm"], -47);
    manager.refuse_scans(true);
    let output = run(&["wifi", "scan", "--json"]).await;
    let scan = &parse(&output)["result"];
    assert_eq!(scan["fresh"], false);
    assert_eq!(scan["networks"][0]["signal_dbm"], json!(null));
    assert!(stderr(&output).contains("there is no new scan"));
    let far = ["wifi", "watch", "02:00:00:00:00:99", "--seconds", "1"];
    assert!(stdout(&run(&far).await).contains("not heard"));
    manager.radio(false, true);
    assert!(stdout(&run(&["wifi", "status"]).await).starts_with("wlan9: off\n"));
    let output = run(&["wifi", "scan"]).await;
    assert_eq!(output.status.code(), Some(2));
    assert!(stderr(&output).contains("nmcli radio wifi on"));
}

/// The ports are fixed, as in the document. Each test program runs once at a time.
#[tokio::test]
async fn network_messages_are_shown_as_the_document_says() {
    let bus = Bus::start_for_current_user();
    let (_service, polkit) = serve_with(&bus, &Sysfs::new(), &I2cBus::new()).await;
    let document = include_str!("../../../docs/protocols/network.md");
    let examples = documented(document);
    assert_eq!(examples.len(), 3);
    let same = |(arguments, expected): &(Vec<&str>, &str), output: &Output| {
        let error = stderr(output);
        assert_eq!(stdout(output), *expected, "{arguments:?} {error}");
    };

    let board = UdpSocket::bind("127.0.0.1:40001").expect("the port is free");
    let sender = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(1000));
        for message in [&b"temp=21.5 C\n"[..], b"\x01\xff"] {
            board.send_to(message, "127.0.0.1:5005").expect("sent");
        }
    });
    let output = cli(bus.address(), &examples[0].0).await;
    sender.join().expect("it ends");
    same(&examples[0], &output);
    let error = stderr(&output);
    assert!(error.contains("reachable at:\n  127.0.0.1\n"), "{error}");

    let board = UdpSocket::bind("127.0.0.1:5006").expect("the port is free");
    let answer = std::thread::spawn(move || {
        let mut buffer = [0; 64];
        let (length, from) = board.recv_from(&mut buffer).expect("it arrives");
        assert_eq!(&buffer[..length], b"status");
        board.send_to(b"ok", from).expect("sent");
    });
    let output = cli(bus.address(), &examples[1].0).await;
    answer.join().expect("it ends");
    same(&examples[1], &output);
    assert!(stderr(&output).contains("Sent 6 bytes"));

    let device = TcpListener::bind("127.0.0.1:5007").expect("the port is free");
    let greeting = std::thread::spawn(move || {
        let (mut peer, _) = device.accept().expect("it connects");
        peer.write_all(b"READY v1.4.2\r\n").expect("sent");
        std::thread::sleep(std::time::Duration::from_millis(300));
    });
    let output = cli(bus.address(), &examples[2].0).await;
    greeting.join().expect("it ends");
    same(&examples[2], &output);

    let run = async |arguments: &[&str]| cli(bus.address(), arguments).await;
    let send = ["net", "udp", "send", "127.0.0.1:5008", "02 31", "--bytes"];
    polkit.answer(Answer::NoAgent);
    assert_eq!(run(&send).await.status.code(), Some(4));
    polkit.answer(Answer::Allow);
    let output = run(&send).await;
    assert_eq!(output.status.code(), Some(0));
    assert!(stderr(&output).contains("Nothing arrived"));
    let output = run(&["net", "tcp", "connect", "127.0.0.1:5009", "--json"]).await;
    let error = &parse(&output)["error"];
    assert!(error["message"].as_str().expect("text").contains("refused"));
}

/// `tests/docker/check-network` starts the other computer, which returns what it
/// receives, and runs this test.
#[tokio::test]
#[ignore = "needs another computer"]
async fn messages_reach_another_computer_and_return() {
    let Ok(peer) = std::env::var("INTERPRES_PEER") else {
        eprintln!("there is no other computer, so nothing was checked");
        return;
    };
    let bus = Bus::start_for_current_user();
    let (_service, _polkit) = serve_with(&bus, &Sysfs::new(), &I2cBus::new()).await;
    for (protocol, port, message) in [("udp", 5005, "over UDP"), ("tcp", 5006, "over TCP")] {
        let to = format!("{peer}:{port}");
        let arguments = ["net", protocol, "send", &to, message, "--json"];
        let output = cli(bus.address(), &arguments).await;
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
        let events = stdout(&output).lines().map(|line| {
            let value: Value = serde_json::from_str(line).expect("it is JSON");
            ["event", "from", "data"].map(|name| value["result"][name].clone())
        });
        let data: Vec<_> = events.filter(|[event, ..]| event == "data").collect();
        let returned: String = message.bytes().map(|b| format!("{b:02x}")).collect();
        let expected = [["data".into(), to.into(), returned.into()] as [Value; 3]];
        assert_eq!(data, expected, "{}", stderr(&output));
    }
}

/// A program that looks at another computer, without any D-Bus.
fn looking(code: &str, arguments: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_interpres-cli"));
    command
        .args(arguments)
        .env("DBUS_SYSTEM_BUS_ADDRESS", "unix:path=/nonexistent")
        .env("INTERPRES_REMOTE", code);
    command
}

async fn finish(mut command: Command) -> Output {
    tokio::task::spawn_blocking(move || command.output().expect("the program runs"))
        .await
        .expect("it does not panic")
}

/// CU-11 between two programs of this computer.
#[tokio::test]
async fn another_computer_sees_the_same_and_operates_nothing() {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_can("1-3", Some("0001"), 0);
    let can = CanBus::new();
    let flags = "can_listen = true\nnet_api = true";
    let _service = serve_flags(&bus, &sysfs, can.adapters(), flags).await;
    let mut child = Command::new(env!("CARGO_BIN_EXE_interpres-cli"))
        .args(["remote", "share", "--on", "lo", "--port", "0", "--json"])
        .env("DBUS_SYSTEM_BUS_ADDRESS", bus.address())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("the program runs");
    let mut lines = BufReader::new(child.stdout.take().expect("it is captured"));
    let mut sharing = Process(child);
    let (code, _lines) = tokio::task::spawn_blocking(move || {
        let mut line = String::new();
        lines.read_line(&mut line).expect("it says something");
        let shared: Value = serde_json::from_str(&line).expect("it is JSON");
        let code = shared["result"]["code"].as_str().map(str::to_owned);
        (code.expect("it has a code"), lines)
    })
    .await
    .expect("it does not panic");

    let port = "candlelight-0001/can0";
    let mut local = Command::new(env!("CARGO_BIN_EXE_interpres-cli"));
    local
        .args(["j1939", "monitor", port, "--seconds", "4", "--json"])
        .env("DBUS_SYSTEM_BUS_ADDRESS", bus.address());
    let local = tokio::spawn(finish(local));
    loop {
        let state = finish(looking(&code, &["remote", "look", "--json"])).await;
        let state = parse(&state)["result"].take();
        assert_eq!(state["bridges"][0]["id"], "candlelight-0001");
        if state["captures"][0]["bus"] == port {
            break;
        }
    }
    let follow = [
        "remote",
        "follow",
        port,
        "--j1939",
        "--seconds",
        "2",
        "--json",
    ];
    let remote = tokio::spawn(finish(looking(&code, &follow)));
    // Both are listening before anything arrives.
    let status = ["remote", "status", "--json"];
    while parse(&cli(bus.address(), &status).await)["result"]["guests"][0]["address"] == "" {}
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    MACHINE.iter().for_each(|frame| can.send(frame));
    let (remote, local) = (
        remote.await.expect("it ends"),
        local.await.expect("it ends"),
    );
    assert_eq!(remote.status.code(), Some(0), "{}", stderr(&remote));
    assert!(
        stdout(&remote).contains("Engine speed"),
        "{}",
        stderr(&remote)
    );
    assert_eq!(stdout(&remote), stdout(&local));
    assert!(stderr(&remote).contains("read only"));

    let records = finish(looking(&code, &["remote", "records"])).await;
    let records: Vec<Value> = stdout(&records)
        .lines()
        .map(|line| serde_json::from_str(line).expect("it is JSON"))
        .collect();
    assert!(
        records
            .iter()
            .any(|record| record["operation"] == "can.monitor"),
        "{records:?}"
    );

    // Nothing else can be said to the other computer.
    let help = finish(looking("", &["remote", "--help"])).await;
    let commands: Vec<_> = stdout(&help)
        .lines()
        .skip_while(|line| *line != "Commands:")
        .skip(1)
        .take_while(|line| !line.is_empty())
        .filter_map(|line| line.split_whitespace().next())
        .collect();
    let expected = [
        "share", "invite", "status", "revoke", "stop", "look", "follow", "records", "help",
    ];
    assert_eq!(commands, expected);

    let another = cli(bus.address(), &["remote", "invite", "--minutes", "1"]).await;
    let another = stdout(&another).trim();
    let look = finish(looking(another, &["remote", "look"])).await;
    assert!(stdout(&look).contains(port), "{}", stderr(&look));

    let wrong = finish(looking("interpres://x", &["remote", "look"])).await;
    assert_eq!(wrong.status.code(), Some(2), "{}", stderr(&wrong));
    let stop = cli(bus.address(), &["remote", "stop"]).await;
    assert_eq!(stop.status.code(), Some(0));
    let ended = tokio::task::spawn_blocking(move || sharing.0.wait());
    assert!(
        ended
            .await
            .expect("it ends")
            .expect("it is known")
            .success()
    );
    let late = finish(looking(&code, &["remote", "look"])).await;
    assert_ne!(late.status.code(), Some(0));
}

/// Asks a container of `tests/docker/check-network` to do something.
fn ask_peer(peer: &str, words: &[&str]) -> String {
    let mut stream = std::net::TcpStream::connect((peer, 5007)).expect("it listens");
    writeln!(stream, "{}", words.join("\n")).expect("it is sent");
    let mut answer = String::new();
    stream.read_to_string(&mut answer).expect("it answers");
    answer.trim().into()
}

/// PRU-24 between computers of two networks: only the chosen one can look.
#[tokio::test]
#[ignore = "needs other computers"]
async fn only_another_computer_of_the_chosen_network_can_look() {
    let peers = ["INTERPRES_PEER", "INTERPRES_OUTSIDER"].map(|name| std::env::var(name).ok());
    let [Some(peer), Some(outsider)] = peers else {
        eprintln!("there are no other computers, so nothing was checked");
        return;
    };
    let place = |other: &str| {
        let other = other.parse().expect("it is an address");
        let mut all = ["eth0", "eth1"]
            .iter()
            .filter_map(|name| Place::find(name).ok());
        all.find(|place| place.admits(other))
            .expect("both are connected")
    };
    let (chosen, other) = (place(&peer), place(&outsider));
    assert_ne!(chosen.interface, other.interface);
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_can("1-3", Some("0001"), 0);
    let can = CanBus::new();
    let flags = "can_listen = true\nnet_api = true";
    let _service = serve_flags(&bus, &sysfs, can.adapters(), flags).await;
    let connection = bus.connect().await;
    let client = interpres_client::Client::with_connection(&connection).await;
    let client = client.expect("it connects");
    let shared = client.sharing_start(&chosen.interface, 47_373, 5, "").await;
    let (_, code) = shared.expect("it shares");
    let ask = async |peer: &str, words: &[&str]| {
        let (peer, words) = (peer.to_owned(), words.join("\n"));
        tokio::task::spawn_blocking(move || ask_peer(&peer, &[&words]))
            .await
            .expect("it does not panic")
    };
    let (here, there) = (chosen.address.to_string(), other.address.to_string());
    assert_eq!(ask(&peer, &["reach", &here]).await, "open");
    assert_eq!(ask(&peer, &["reach", &there]).await, "closed");
    assert_eq!(ask(&outsider, &["reach", &there]).await, "closed");
    assert_eq!(ask(&outsider, &["reach", &here]).await, "closed");

    let seen: Value = serde_json::from_str(&ask(&peer, &["look", &code]).await).expect("JSON");
    let own = client.capabilities().await.expect("it answers");
    assert_eq!(seen["result"]["bridges"], json!(own.bridges));
    // CU-11: the same capture on both sides.
    let port = "candlelight-0001/can0";
    let mut local = Command::new(env!("CARGO_BIN_EXE_interpres-cli"));
    local
        .args(["j1939", "monitor", port, "--seconds", "5", "--json"])
        .env("DBUS_SYSTEM_BUS_ADDRESS", bus.address());
    let local = tokio::spawn(finish(local));
    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    let far = tokio::spawn({
        let (peer, code) = (peer.clone(), code.clone());
        async move {
            let ask = move || ask_peer(&peer, &["follow", &code]);
            tokio::task::spawn_blocking(ask).await.expect("it works")
        }
    });
    let state = || async { client.sharing_state().await.expect("it answers") };
    while state().await.guests[0].address.is_empty() {
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    MACHINE.iter().for_each(|frame| can.send(frame));
    let (far, local) = (far.await.expect("it ends"), local.await.expect("it ends"));
    assert!(far.contains("Engine speed"), "{far}");
    assert_eq!(far, stdout(&local).trim());

    // With the code but from another network.
    let refused: Value =
        serde_json::from_str(&ask(&outsider, &["look", &code]).await).expect("JSON");
    assert_eq!(refused["error"]["code"], "disconnected");
}

#[tokio::test]
async fn thermometers_are_found_and_doubts_are_said() {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_pico("1-2", "0015", 0);
    sysfs.load_pico("1-2", ["pico-i2c", "dln2-spi", "pico-gpio", "pico-adc"], 9);
    sysfs.pico_onewire("1-2", Some(1));
    let line = OneWireLine::default();
    let mut adapters = I2cBus::new().adapters();
    let own = line.clone();
    adapters.onewire = Arc::new(move |_| Box::new(own.clone()));
    let _service = serve_flags(&bus, &sysfs, adapters, "pico = true").await;
    let run = async |arguments: &[&str]| {
        let output = cli(bus.address(), &[&["onewire"], arguments].concat()).await;
        let text = [stdout(&output), stderr(&output)].map(String::from);
        let [text, error] = text;
        (output.status.code(), text, error)
    };
    let name = "pico-e660/onewire";
    let number = "28-0403020164ff";

    line.turn(false);
    let (code, text, _) = run(&["show", name]).await;
    assert_eq!(code, Some(0));
    assert!(
        text.contains("its pin is GPIO") && text.contains("sudo tee /sys/"),
        "{text}"
    );
    line.turn(true);
    let (_, text, _) = run(&["show", name]).await;
    assert_eq!(text, "The 1-Wire bus is on.\n");

    let search = ["search", name, "--voltage", "3.3"];
    let (code, text, _) = run(&search).await;
    assert_eq!(code, Some(0));
    assert!(text.starts_with("No response observed."), "{text}");
    // Without a voltage nothing is sent.
    let (code, _, error) = run(&["search", name]).await;
    assert_ne!(code, Some(0));
    assert!(error.contains("voltage"), "{error}");
    assert_eq!(line.log(), ["search"]);

    let device = [0x28, 0xff, 0x64, 0x01, 0x02, 0x03, 0x04, 0xb2];
    line.thermometer(device, -162);
    let (_, text, _) = run(&search).await;
    assert_eq!(text, "28-0403020164ff  DS18B20\n");
    let read = ["read", name, number, "--voltage", "3.3"];
    let (code, text, _) = run(&read).await;
    assert_eq!(code, Some(0));
    assert_eq!(text, "-10.1250 °C (12 bits)\n");
    line.thermometer(device, 85 * 16);
    let (_, text, _) = run(&read).await;
    assert!(
        text.contains("85.0000 °C") && text.contains("did not measure"),
        "{text}"
    );
    let (_, text, _) = run(&[&read[..], &["--json"]].concat()).await;
    let answer: Value = serde_json::from_str(&text).expect("it is JSON");
    let answer = &answer["result"];
    assert_eq!(
        (&answer["celsius"], &answer["may_be_initial"]),
        (&json!(85.0), &json!(true))
    );

    // Another kind of device is refused before anything is sent.
    let sent = line.log().len();
    let other = ["read", name, "10-0403020164ff", "--voltage", "3.3"];
    assert_ne!(run(&other).await.0, Some(0));
    assert_eq!(line.log().len(), sent);

    // A script does not accept a value that may not be a measurement.
    let file = bus.directory().join("thermometer.txt");
    let path = file.to_str().expect("it is text").to_owned();
    let text = "bus onewire\nvoltage 3.3\nsearch\nmeasure 28-0403020164ff\nexpect 80..90";
    std::fs::write(&file, text).expect("it is written");
    let output = cli(bus.address(), &["script", "run", &path, "--yes"]).await;
    assert_ne!(output.status.code(), Some(0));
    let all = format!("{}{}", stdout(&output), stderr(&output));
    assert!(
        all.contains("may be a thermometer that did not measure"),
        "{all}"
    );
    line.thermometer(device, 344);
    std::fs::write(&file, text.replace("80..90", "20..25")).expect("it is written");
    let output = cli(bus.address(), &["script", "run", &path, "--yes"]).await;
    assert_eq!(output.status.code(), Some(0), "{}", stdout(&output));

    line.leave_after(0);
    let (code, _, error) = run(&read).await;
    assert_eq!(code, Some(5));
    assert!(error.contains("No response observed"), "{error}");
}

/// Changes a line all the time, and says what happened until it is dropped.
struct Pulses(tokio::task::JoinHandle<()>);

impl Pulses {
    fn start(chip: &GpioChip, line: usize) -> Self {
        let chip = chip.clone();
        Self(tokio::spawn(async move {
            for high in [true, false].into_iter().cycle() {
                chip.drive(line, high);
                tokio::time::sleep(std::time::Duration::from_millis(2)).await;
            }
        }))
    }
}

impl Drop for Pulses {
    fn drop(&mut self) {
        self.0.abort();
    }
}

#[tokio::test]
async fn edges_are_shown_with_what_was_lost() {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_pico("1-2", "0015", 0);
    sysfs.load_pico("1-2", ["pico-i2c", "dln2-spi", "pico-gpio", "pico-adc"], 9);
    sysfs.pico_edges("1-2", 0);
    let chip = GpioChip::new(29);
    let all = adapters(&I2cBus::new(), &chip, &AdcInput::default());
    let _service = serve_flags(&bus, &sysfs, all, "pico = true").await;
    let gpio = "pico-e660/gpio";
    let run = async |arguments: &[&str]| cli(bus.address(), arguments).await;
    let _pulses = Pulses::start(&chip, 7);

    let output = run(&["gpio", "watch", gpio, "6", "7", "--seconds", "0.3"]).await;
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let text = stdout(&output);
    assert!(text.contains("  line 7  rising\n") && text.contains("  line 7  falling\n"));
    assert!(text.contains("Line 6: 0 rising, 0 falling.\n"), "{text}");
    assert!(text.contains("If the board lost the last edges, it did not say so."));
    assert!(text.contains("flancos-1.csv"), "{text}");
    assert!(!text.contains("Hz"), "no frequency is calculated");

    let watch = [
        "gpio",
        "watch",
        gpio,
        "7",
        "--edge",
        "rising",
        "--seconds",
        "0.3",
        "--json",
    ];
    let output = run(&watch).await;
    let text = stdout(&output);
    let lines: Vec<Value> = text
        .lines()
        .map(|line| serde_json::from_str(line).expect("each line is JSON"))
        .collect();
    let (last, edges) = lines.split_last().expect("it has a result");
    assert!(edges.iter().all(|own| own["result"]["edge"] == "rising"));
    let result = &last["result"];
    assert_eq!(result["lines"][0]["rising"], edges.len());
    assert_eq!(
        (&result["lines"][0]["falling"], &result["last_unknown"]),
        (&json!(0), &json!(true))
    );

    // A script has a limit instead, and only gives what they add up to.
    let file = bus.directory().join("edges.txt");
    let script = |text: &str| std::fs::write(&file, text).expect("it is written");
    let path = file.to_str().expect("it is text").to_owned();
    script("bus gpio\nwatch 6 7 falling 200ms");
    let output = run(&["script", "run", &path]).await;
    let text = stdout(&output);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(text.contains("Line 7: 0 rising, "), "{text}");
    assert!(!text.contains("Line 7: 0 rising, 0 falling"), "{text}");
    script("bus gpio\nwatch 7");
    let output = run(&["script", "check", &path]).await;
    assert_eq!(output.status.code(), Some(2));
    assert!(
        stderr(&output).contains("The time, such as `2s`, is missing"),
        "{}",
        stderr(&output)
    );

    // One that reads periodically never speaks of edges, and only for one line.
    let every = [
        "gpio",
        "watch",
        gpio,
        "7",
        "--every",
        "20",
        "--seconds",
        "0.3",
    ];
    let output = run(&every).await;
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(stdout(&output).contains("Line 7 is "));
    assert!(!stdout(&output).contains("rising"));
    let output = run(&["gpio", "watch", gpio, "6", "7", "--every", "20"]).await;
    assert_eq!(output.status.code(), Some(2));
    let output = run(&["gpio", "watch", gpio, "18"]).await;
    assert_eq!(output.status.code(), Some(2));
    assert!(
        stderr(&output).contains("the SPI bus"),
        "{}",
        stderr(&output)
    );
}

#[tokio::test]
async fn signals_are_shown_before_and_stop_with_the_command() {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_pico("1-2", "0015", 0);
    let drivers = ["pico-i2c", "dln2-spi", "pico-gpio", "pico-adc"];
    sysfs.load_pico("1-2", drivers, 9);
    sysfs.pico_pwm("1-2", true);
    let chip = interpres::sim::PwmChip::default();
    let mut adapters = I2cBus::new().adapters();
    let own = chip.clone();
    adapters.pwm = Arc::new(move |_| Box::new(own.adapter()));
    let _service = serve_flags(&bus, &sysfs, adapters, "pico = true").await;
    let run = async |args: &[&str]| cli(bus.address(), args).await;
    let pwm = "pico-e660/pwm";

    let output = run(&[
        "pwm",
        "round",
        pwm,
        "0",
        "--frequency",
        "50",
        "--duty",
        "7.5",
    ])
    .await;
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(stdout(&output).contains("1.5 ms every 20 ms (50 Hz, 7.5 %)"));
    assert!(stdout(&output).contains("nobody measured it"));

    // Without an answer, nothing starts, and everything was shown.
    let set = [
        "pwm",
        "set",
        pwm,
        "0",
        "--period",
        "20ms",
        "--pulse",
        "1.5ms",
        "--voltage",
        "3.3",
        "--hold",
        "0.2",
    ];
    let output = run(&set).await;
    assert_eq!(output.status.code(), Some(2), "{}", stderr(&output));
    let text = stderr(&output);
    assert!(text.contains("will make 1.5 ms every 20 ms"), "{text}");
    assert!(text.contains("goes on while the computer sleeps"), "{text}");
    assert!(chip.log().is_empty());

    let output = run(&[&["--json"], &set[..], &["--yes"]].concat()).await;
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let lines: Vec<Value> = stdout(&output)
        .lines()
        .map(|line| serde_json::from_str(line).expect("each line is JSON"))
        .collect();
    assert_eq!(lines[0]["result"]["period_ns"], 20_000_000);
    assert_eq!(lines[0]["result"]["state"], "on");
    assert_eq!(lines[1]["result"]["state"], "off");
    let once = ["set 0 1500000/20000000", "release 0"];
    assert_eq!(chip.log(), once);
    assert!(chip.on().is_empty());

    for wrong in [
        &["pwm", "set", pwm, "0", "--period", "20", "--pulse", "1ms"][..],
        &["pwm", "set", pwm, "0", "--period", "20ms"],
        &[
            "pwm",
            "set",
            pwm,
            "0",
            "--period",
            "20ms",
            "--frequency",
            "50",
            "--duty",
            "5",
        ],
    ] {
        assert_eq!(run(wrong).await.status.code(), Some(2), "{wrong:?}");
    }

    // A script shows the real values before it starts, and leaves nothing on.
    let file = bus.directory().join("servo.txt");
    let script = "bus pwm\nvoltage 3.3\nround 0 20ms 1ms\nset 0 20ms 1.5ms\nwait 50ms\nrelease";
    std::fs::write(&file, script).expect("it is written");
    let path = file.to_str().expect("it is text").to_owned();
    let output = run(&["script", "run", &path, "--yes"]).await;
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let text = stderr(&output);
    assert!(
        text.contains("The bridge makes 1.5 ms every 20 ms"),
        "{text}"
    );
    assert!(text.contains("goes on while the computer sleeps"), "{text}");
    assert_eq!(chip.log(), [once, once].concat());
}
