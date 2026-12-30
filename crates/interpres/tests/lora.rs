// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! LoRa nodes through a board in a serial port, with a program that only pretends to read
//! it.

mod common;

use std::{
    fs,
    io::BufReader,
    os::unix::fs::symlink,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

use common::{client, serve_with_polkit};
use interpres::{
    lora::Reader,
    sim::{I2cBus, SerialLine},
};
use interpres_client::{
    Client, ErrorCode, LiveStream, LoraMessage, LoraRequest, LoraTransmission, StreamRecord,
    UartParity, UartSettings,
};
use interpres_common::lora;
use interpres_testing::{Answer, Bus, LORA_READER, Polkit, Sysfs};
use serde_json::Value;
use tokio::sync::mpsc::Sender;

const BUS: &str = "cp210x-usb1-4/uart0";
const ON: &str = "lora_sensors = true";
const ROOF: &str = "!a1b2c3d4";

struct Setup {
    bus: Bus,
    line: SerialLine,
    polkit: Polkit,
    sysfs: Sysfs,
    service: Sender<()>,
}

/// A board that behaves in a way that `crates/testing/programs/lora-reader` knows.
async fn setup_with(behavior: &str, flags: &str) -> Setup {
    let bus = Bus::start_for_current_user();
    let programs = bus.directory().join("programs");
    fs::create_dir(&programs).expect("it is created");
    if behavior != "missing" {
        symlink(LORA_READER, programs.join("reader")).expect("it is linked");
    }
    fs::write(programs.join("behavior"), behavior).expect("it is written");
    let sysfs = Sysfs::new();
    sysfs.plug_cable("1-4", "10c4", "ea60", 4);
    let line = SerialLine::new();
    let mut adapters = I2cBus::new().adapters();
    let port = line.clone();
    adapters.uart = Arc::new(move |_| port.adapter());
    adapters.lora = Reader {
        program: programs.join("reader"),
        limit: Duration::from_secs(if behavior == "silent" { 1 } else { 10 }),
    };
    let (service, polkit) = serve_with_polkit(&bus, &sysfs, flags, adapters).await;
    Setup {
        bus,
        line,
        polkit,
        sysfs,
        service,
    }
}

async fn setup(behavior: &str) -> Setup {
    setup_with(behavior, ON).await
}

impl Setup {
    async fn ready(&self) -> Client {
        let client = client(&self.bus).await;
        client.acquire(BUS).await.expect("it is free");
        client
    }

    /// What the program left about how it was started.
    fn left(&self, name: &str) -> String {
        let path = self.bus.directory().join("programs").join(name);
        fs::read_to_string(path).unwrap_or_default()
    }

    /// Programs that are alive. Each test has its own directory.
    fn processes(&self) -> usize {
        let directory = self.bus.directory().join("programs").display().to_string();
        let entries = fs::read_dir("/proc").expect("it exists").flatten();
        entries
            .filter_map(|entry| fs::read(entry.path().join("cmdline")).ok())
            .filter(|line| String::from_utf8_lossy(line).contains(&directory))
            .count()
    }

    fn session(&self) -> PathBuf {
        let sessions = fs::read_dir(self.bus.directory().join("sessions")).expect("it exists");
        sessions.flatten().next().expect("a session").path()
    }

    /// Every record of an operation, also the intents.
    fn records(&self, operation: &str) -> Vec<Value> {
        let text = fs::read_to_string(self.session().join("transacciones.jsonl"));
        let text = text.expect("it exists");
        let lines = text.lines().map(serde_json::from_str::<Value>);
        let lines = lines.map(|line| line.expect("it is valid"));
        lines
            .filter(|line| line["operation"] == operation)
            .collect()
    }

    /// Every file of the session, as text.
    fn everything(&self) -> String {
        let files = fs::read_dir(self.session()).expect("it exists").flatten();
        files
            .map(|entry| fs::read(entry.path()).unwrap_or_default())
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
            .collect()
    }
}

fn request(seconds: u32, saved: &[&str]) -> LoraRequest {
    LoraRequest {
        seconds,
        saved: saved.iter().map(|node| (*node).into()).collect(),
    }
}

fn is_saved(message: &LoraMessage) -> bool {
    message.reading.as_ref().is_some_and(|own| own.saved)
}

/// Reads messages until one is as expected, or to the end.
async fn heard(stream: &mut LiveStream, is: impl Fn(&LoraMessage) -> bool) -> Vec<LoraMessage> {
    let mut all = Vec::new();
    loop {
        let next = tokio::time::timeout(Duration::from_secs(20), stream.next());
        match next.await.expect("it answers").expect("it is valid") {
            Some(StreamRecord::Data { data, .. }) => {
                all.push(LoraMessage::decode(&data).expect("it is valid"));
                if all.last().is_some_and(&is) {
                    return all;
                }
            }
            Some(_) => {}
            None => return all,
        }
    }
}

#[tokio::test]
async fn the_flag_is_needed_and_nothing_is_opened_without_it() {
    let setup = setup_with("good", "").await;
    let client = setup.ready().await;
    let errors = [
        client.lora_describe(BUS).await.map(|_| ()),
        client.lora_receive(BUS, request(1, &[])).await.map(|_| ()),
        client.lora_choose(BUS, ROOF, true).await,
    ];
    for error in errors {
        let error = error.expect_err("it is off");
        assert!(error.action.contains("lora_sensors = true"), "{error}");
    }
    assert!(setup.left("starts").is_empty() && setup.line.pending().is_empty());
}

#[tokio::test]
async fn a_board_says_its_state_and_the_port_is_released() {
    let setup = setup("good").await;
    let client = setup.ready().await;
    let board = client.lora_describe(BUS).await.expect("it answers");
    assert_eq!(
        (board.node.as_str(), board.region.as_str()),
        ("!11111111", "ANZ")
    );
    assert_eq!(board.transmission, LoraTransmission::On);
    assert_eq!(setup.processes(), 0);

    // The intent was on the disk before the first byte.
    let records = setup.records("lora.open");
    assert_eq!(records.len(), 2, "{records:?}");
    assert_eq!(
        (&records[0]["type"], &records[1]["type"]),
        (&"intent".into(), &"operation".into())
    );
    // Anything else can open the port again.
    let settings = UartSettings {
        baud: 115_200,
        data_bits: 8,
        parity: UartParity::None,
        stop_bits: 1,
    };
    let _open = client
        .uart_monitor(BUS, &settings)
        .await
        .expect("it is free");
    let error = client.lora_describe(BUS).await.expect_err("it is used");
    assert_eq!(error.code, ErrorCode::Busy, "{error}");
    assert_eq!(setup.left("starts").lines().count(), 1);
}

#[tokio::test]
async fn the_program_only_gets_the_port_and_two_pipes() {
    let setup = setup("quiet").await;
    let client = setup.ready().await;
    let board = client.lora_describe(BUS).await.expect("it answers");
    assert_eq!(board.transmission, LoraTransmission::Off);
    assert_eq!(setup.line.received(5), b"state");
    let descriptors = setup.left("descriptors");
    let reader = fs::canonicalize(LORA_READER).expect("it exists");
    let known = |own: &&str| {
        own.starts_with("/dev/pts/")
            || own.starts_with("pipe:")
            || **own == *reader.to_string_lossy()
    };
    assert!(descriptors.lines().all(|own| known(&own)), "{descriptors}");
    assert_eq!(descriptors.matches("/dev/pts/").count(), 1, "{descriptors}");
    let environment = setup.left("environment");
    for private in ["DBUS", "HOME", "CARGO"] {
        assert!(!environment.contains(private), "{environment}");
    }
    let status = setup.left("status");
    for own in ["CapPrm", "CapEff", "CapAmb"] {
        let line = status.lines().find(|line| line.starts_with(own));
        assert!(
            line.expect("it exists").ends_with("\t0000000000000000"),
            "{status}"
        );
    }
}

#[tokio::test]
async fn nobody_is_asked_for_the_permission_to_write() {
    let setup = setup("good").await;
    let client = setup.ready().await;
    setup.polkit.answer(Answer::Decline);
    client.lora_describe(BUS).await.expect("it only reads");
    // And it does not allow writing anything else through the port.
    let error = client.uart_send(BUS, b"x").await;
    assert!(error.is_err());
    assert_eq!(setup.line.received(5), b"state");
    assert!(setup.line.pending().is_empty());
}

#[tokio::test]
async fn what_is_not_a_board_is_explained_and_left() {
    let cases = [
        (
            "silent",
            ErrorCode::NoResponse,
            "did not answer as a Meshtastic board",
        ),
        ("refused", ErrorCode::Timeout, "does not take what is sent"),
        ("crash", ErrorCode::Internal, "something broke"),
        ("missing", ErrorCode::Unsupported, "is not installed"),
    ];
    for (behavior, code, text) in cases {
        let setup = setup(behavior).await;
        let client = setup.ready().await;
        let error = client.lora_receive(BUS, request(5, &[])).await.map(|_| ());
        let error = error.expect_err("there is no board");
        assert_eq!(error.code, code, "{error}");
        assert!(error.message.contains(text), "{error}");
        assert_eq!(setup.processes(), 0, "{behavior}");
        if behavior == "missing" {
            assert!(error.action.contains("`interpres-lora-reader`"), "{error}");
            assert!(setup.line.pending().is_empty());
        }
        // It is asked only once.
        assert!(setup.left("starts").lines().count() <= 1);
        assert!(setup.records("lora.sensors").is_empty());
    }
}

#[tokio::test]
async fn only_the_chosen_nodes_are_saved() {
    let setup = setup("good").await;
    let client = setup.ready().await;
    let other = common::client(&setup.bus).await;
    let started = client.lora_receive(BUS, request(60, &[])).await;
    let (started, mut stream) = started.expect("it starts");
    assert_eq!(started.board.node, "!11111111");
    let seen = heard(&mut stream, |m| *m == LoraMessage::default()).await;
    let far = seen.iter().filter_map(|m| m.reading.as_ref());
    let far = far.into_iter().find(|own| own.node == "!5ec7e700");
    let far = far.expect("everything is shown");
    assert_eq!(
        (far.hops, far.through_internet, far.saved),
        (Some(2), true, false)
    );

    client
        .lora_choose(BUS, ROOF, true)
        .await
        .expect("it is its own");
    // Somebody else only sees what is being saved.
    let mut shared = other.subscribe(BUS).await.expect("it is received");
    assert!(heard(&mut shared, |_| true).await.iter().all(is_saved));
    assert!(other.lora_choose(BUS, "!5ec7e700", true).await.is_err());
    let error = client.lora_choose(BUS, "Neighbor", true).await;
    assert!(
        error
            .expect_err("it is a name")
            .message
            .contains("!a1b2c3d4")
    );
    heard(&mut stream, is_saved).await;
    heard(&mut stream, is_saved).await;
    client.lora_stop(BUS).await.expect("it is its own");
    assert!(heard(&mut shared, |_| false).await.iter().all(is_saved));

    let result = client.lora_result(BUS).await.expect("it ended");
    assert!(!result.complete && result.problem == "It was stopped");
    assert_eq!(result.request.saved, [ROOF]);
    assert!(result.not_chosen > 0 && result.others > 0 && result.damaged > 0);
    assert!(result.saved >= 2 && result.not_stored == 0);
    assert_eq!(
        (result.nodes.len(), result.nodes[0].name.as_str()),
        (1, "Roof")
    );
    let file = fs::File::open(setup.session().join(&result.file)).expect("it exists");
    let mut stored = Vec::new();
    lora::read(BufReader::new(file), |own| stored.push(own)).expect("it is valid");
    assert_eq!(stored.len(), result.saved as usize);
    assert!(
        stored
            .iter()
            .all(|own| own.node == ROOF && own.hops == Some(0))
    );

    // Nobody else is anywhere.
    let everything = setup.everything();
    for text in ["5ec7e700", "Neighbor", "12.98"] {
        assert!(!everything.contains(text), "{text}");
    }
    let record = &setup.records("lora.sensors")[0];
    assert_eq!(record["details"]["board"]["transmission"], "on", "{record}");
    assert_eq!(setup.processes(), 0);
}

#[tokio::test]
async fn a_whole_reception_can_save_from_the_start() {
    let setup = setup("good").await;
    let client = setup.ready().await;
    let started = client.lora_receive(BUS, request(1, &[ROOF])).await;
    let (started, mut stream) = started.expect("it starts");
    assert!(heard(&mut stream, |_| false).await.iter().any(is_saved));
    let result = client.lora_result(BUS).await.expect("it ended");
    assert!(result.complete && result.problem.is_empty(), "{result:?}");
    assert_eq!(
        (result.file.as_str(), result.sha256.len()),
        (started.file.as_str(), 64)
    );
    // The state and the reception share one start of the program.
    assert_eq!(setup.left("starts").lines().count(), 1);

    // Nothing is left of silence.
    let setup = setup_with("alone", ON).await;
    let client = setup.ready().await;
    let started = client.lora_receive(BUS, request(1, &[ROOF])).await;
    let (started, mut stream) = started.expect("it starts");
    heard(&mut stream, |_| false).await;
    let result = client.lora_result(BUS).await.expect("it ended");
    assert!(result.complete && result.file.is_empty() && result.saved == 0);
    assert!(!setup.session().join(started.file).exists());
}

#[tokio::test]
async fn a_board_that_restarts_or_leaves_ends_the_reception() {
    for (behavior, text) in [("restarts", "restarted"), ("leaves", "disconnected")] {
        let setup = setup(behavior).await;
        let client = setup.ready().await;
        let started = client.lora_receive(BUS, request(60, &[ROOF])).await;
        heard(&mut started.expect("it starts").1, |_| false).await;
        let result = client.lora_result(BUS).await.expect("it ended");
        // What arrived before stays, and nobody starts again.
        assert_eq!((result.complete, result.saved), (false, 3), "{result:?}");
        assert!(result.problem.contains(text), "{}", result.problem);
        assert_eq!(setup.left("starts").lines().count(), 1);
        assert_eq!(setup.processes(), 0);
    }

    let setup = setup("good").await;
    let client = setup.ready().await;
    let started = client.lora_receive(BUS, request(60, &[ROOF])).await;
    let (_, mut stream) = started.expect("it starts");
    heard(&mut stream, is_saved).await;
    setup.sysfs.unplug("1-4");
    setup.service.send(()).await.expect("it runs");
    heard(&mut stream, |_| false).await;
    let start = Instant::now();
    while setup.processes() > 0 || setup.records("lora.sensors").is_empty() {
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "it is still alive"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test]
async fn releasing_the_port_stops_the_program() {
    // While it is asked. The limit for it to answer is longer than this.
    let setup = setup("patient").await;
    fs::write(setup.bus.directory().join("programs/behavior"), "silent").expect("it is written");
    let client = setup.ready().await;
    let receiving = client.lora_receive(BUS, request(60, &[ROOF]));
    let releasing = async {
        let start = Instant::now();
        while setup.processes() == 0 {
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "it did not start"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let start = Instant::now();
        client.release(BUS).await.expect("it is its own");
        assert!(start.elapsed() < Duration::from_secs(3));
    };
    let (received, ()) = tokio::join!(receiving, releasing);
    received.map(|_| ()).expect_err("it was stopped");
    assert_eq!(setup.processes(), 0);
    assert!(setup.records("lora.sensors").is_empty());

    // While it receives.
    fs::write(setup.bus.directory().join("programs/behavior"), "good").expect("it is written");
    client.acquire(BUS).await.expect("it is free");
    let started = client.lora_receive(BUS, request(60, &[ROOF])).await;
    let (_, mut stream) = started.expect("it starts");
    heard(&mut stream, is_saved).await;
    assert!(setup.processes() > 0);
    client.release(BUS).await.expect("it is its own");
    assert_eq!(setup.processes(), 0);
    assert_eq!(setup.records("lora.sensors").len(), 1);
}

#[tokio::test]
async fn a_reception_cut_by_a_crash_keeps_its_lines() {
    let setup = setup("good").await;
    let client = setup.ready().await;
    let started = client.lora_receive(BUS, request(1, &[ROOF])).await;
    heard(&mut started.expect("it starts").1, |_| false).await;
    let result = client.lora_result(BUS).await.expect("it ended");
    let session = setup.session();
    let whole = fs::read(session.join(&result.file)).expect("it exists");
    let copy = setup.bus.directory().join("copy");
    let copied = copy.join(session.file_name().expect("it has a name"));
    fs::create_dir_all(&copied).expect("it is created");
    for entry in fs::read_dir(&session).expect("it exists").flatten() {
        fs::copy(entry.path(), copied.join(entry.file_name())).expect("it is copied");
    }
    let cut = copied.join("sensores-lora-2.jsonl");
    fs::write(&cut, &whole[..whole.len() - 10]).expect("it is written");
    drop(interpres::sessions::Recorder::new(&copy).expect("it is repaired"));
    let kept = fs::read_to_string(cut).expect("it exists");
    assert_eq!(kept.lines().count(), result.saved as usize - 1);
    assert!(kept.ends_with("}\n"));
}
