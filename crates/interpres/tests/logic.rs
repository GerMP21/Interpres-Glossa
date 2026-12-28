// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Captures of a logic analyzer, through the API and down to the files.

mod common;

use std::{
    fs::{self, File},
    path::PathBuf,
    process::Command,
    sync::Arc,
    time::{Duration, Instant},
};

use common::{client, serve};
use interpres::{hardware::Adapters, logic::Source};
use interpres_client::{
    ApiError, Client, ErrorCode, LogicCapture, LogicCaptureRequest, LogicLevel,
};
use interpres_common::capture::{Capture, Description, Writer};
use interpres_testing::{Bus, SIGROK, Sysfs};
use serde_json::Value;
use tokio::sync::mpsc::Sender;

const BUS: &str = "fx2-usb1-3/logic";
const MHZ: u64 = 1_000_000;

struct Setup {
    bus: Bus,
    sysfs: Sysfs,
    service: Sender<()>,
    driver: String,
}

fn adapters(program: PathBuf, driver: String) -> Adapters {
    let source = Source {
        program,
        driver,
        board: None,
    };
    Adapters {
        logic: Arc::new(move |_| Ok(source.clone())),
        ..Adapters::kernel()
    }
}

/// An analyzer that behaves in a way that `crates/testing/programs/sigrok-cli` knows.
async fn setup(behavior: &str) -> Setup {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_analyzer("1-3", false);
    // The directory makes it unique, to find its processes.
    let driver = format!("{}-{behavior}", bus.directory().display());
    let adapters = adapters(SIGROK.into(), driver.clone());
    let service = serve(&bus, &sysfs, "", adapters).await;
    Setup {
        bus,
        sysfs,
        service,
        driver,
    }
}

impl Setup {
    async fn ready(&self) -> Client {
        let client = client(&self.bus).await;
        client.acquire(BUS).await.expect("it is free");
        client.declare_voltage(BUS, 3300).await.expect("valid");
        client
    }

    fn file(&self, capture: &LogicCapture) -> PathBuf {
        let sessions = self.bus.directory().join("sessions");
        sessions.join(&capture.session).join(&capture.file)
    }

    /// Processes that still use the analyzer.
    fn processes(&self) -> usize {
        let entries = fs::read_dir("/proc").expect("it exists").flatten();
        entries
            .filter_map(|entry| fs::read(entry.path().join("cmdline")).ok())
            .filter(|line| String::from_utf8_lossy(line).contains(&self.driver))
            .count()
    }

    /// Operations of the only session.
    fn records(&self) -> Vec<Value> {
        let sessions = fs::read_dir(self.bus.directory().join("sessions")).expect("it exists");
        let session = sessions.flatten().next().expect("a session").path();
        let text = fs::read_to_string(session.join("transacciones.jsonl")).expect("it exists");
        let lines = text.lines().map(serde_json::from_str);
        let lines = lines.map(|line| line.expect("it is valid"));
        lines
            .filter(|line: &Value| line["type"] == "operation")
            .collect()
    }
}

fn request(samples: u64) -> LogicCaptureRequest {
    LogicCaptureRequest {
        channels: vec!["D0".into(), "D6".into()],
        rate_hz: MHZ,
        samples,
        ..LogicCaptureRequest::default()
    }
}

fn samples(path: PathBuf) -> (Description, Vec<u8>) {
    let mut capture = Capture::open(File::open(path).expect("it exists")).expect("it is valid");
    let mut data = Vec::new();
    let read = capture.read(|piece| {
        data.extend(piece);
        true
    });
    read.expect("it is not damaged");
    (capture.description().clone(), data)
}

async fn until(mut condition: impl AsyncFnMut() -> bool) {
    for _ in 0..200 {
        if condition().await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("it did not happen in time");
}

#[tokio::test]
async fn a_known_signal_is_captured() {
    let setup = setup("good").await;
    let client = setup.ready().await;
    let device = client.logic_describe(BUS).await.expect("it answers");
    assert_eq!(device.channels.len(), 8);
    assert_eq!(device.rates_hz, [20_000, MHZ, 24 * MHZ]);

    let capture = client.logic_capture(BUS, &request(10_300)).await;
    let capture = capture.expect("it works");
    assert!(
        capture.is_complete() && capture.problem.is_empty(),
        "{capture:?}"
    );
    assert_eq!(capture.file, "captura-1.sr");
    let (description, data) = samples(setup.file(&capture));
    assert_eq!(description.rate_hz, MHZ);
    assert_eq!(description.channels, [(0, "D0".into()), (6, "D6".into())]);
    assert_eq!(data.len(), 10_300);
    // 1 kHz at 1 MHz: a cycle of 1000 samples.
    let rises: Vec<_> = (1..data.len())
        .filter(|at| data[*at] & 1 == 1 && data[at - 1] & 1 == 0)
        .collect();
    assert!(rises.windows(2).all(|pair| pair[1] - pair[0] == 1000));
    assert_eq!(rises.len(), 10);

    let record = &setup.records()[0];
    assert_eq!(record["operation"], "logic.capture");
    assert_eq!(record["voltage_mv"], 3300);
    assert_eq!(record["parameters"]["file"], "captura-1.sr");
    assert_eq!(record["details"]["complete"], true);
    assert_eq!(record["details"]["sha256"], capture.sha256.as_str());
    assert_eq!(setup.processes(), 0);
    // Listening is not a write.
    let info = client.sessions().await.expect("it works");
    let writes = setup.bus.directory().join("sessions").join(&info[0].id);
    assert!(!writes.join("escrituras.log").exists());
}

#[tokio::test]
async fn what_cannot_be_done_is_rejected_before_a_file_exists() {
    let setup = setup("good").await;
    let client = client(&setup.bus).await;
    let error = |result: Result<LogicCapture, ApiError>| result.expect_err("it is rejected");
    let result = error(client.logic_capture(BUS, &request(10)).await);
    assert_eq!(result.code, ErrorCode::NotAcquired);
    client.acquire(BUS).await.expect("it is free");
    let result = error(client.logic_capture(BUS, &request(10)).await);
    assert_eq!(result.code, ErrorCode::VoltageRequired);
    // The limit of the clones.
    assert!(client.declare_voltage(BUS, 12_000).await.is_err());
    // Its inputs accept both, and it does not write.
    let check = client.declare_voltage(BUS, 5000).await.expect("valid");
    assert_eq!(check.warning, "");
    let fast = LogicCaptureRequest {
        rate_hz: 100 * MHZ,
        ..request(10)
    };
    let result = error(client.logic_capture(BUS, &fast).await);
    assert_eq!(result.code, ErrorCode::Unsupported);
    assert!(result.message.contains("20 kHz, 1 MHz, 24 MHz"), "{result}");
    let sessions = setup.bus.directory().join("sessions");
    assert_eq!(fs::read_dir(sessions).expect("it exists").count(), 0);
}

#[tokio::test]
async fn a_capture_is_only_opened_to_read_it() {
    use std::io::Write as _;

    let setup = setup("whole").await;
    let client = setup.ready().await;
    let capture = client.logic_capture(BUS, &request(100)).await;
    let capture = capture.expect("it is captured");
    let file = client.open_capture(&capture.session, &capture.file).await;
    let mut file = File::from(file.expect("it exists"));
    assert!(file.write_all(b"x").is_err());
    let capture_file = Capture::open(file).expect("it is valid");
    assert_eq!(capture_file.description().rate_hz, MHZ);
    for name in [
        "captura-2.sr",
        "sesion.toml",
        "captura-.sr",
        "captura-1/../sesion.toml.sr",
    ] {
        assert!(
            client.open_capture(&capture.session, name).await.is_err(),
            "{name}"
        );
    }
    assert!(client.open_capture("../x", &capture.file).await.is_err());
}

#[tokio::test]
async fn missing_samples_are_counted() {
    let setup = setup("short").await;
    let client = setup.ready().await;
    let capture = client.logic_capture(BUS, &request(8000)).await;
    let capture = capture.expect("some arrived");
    assert!(!capture.is_complete());
    assert_eq!(capture.samples, 2000);
    assert!(
        capture.problem.contains("only sent some samples"),
        "{capture:?}"
    );
    assert_eq!(samples(setup.file(&capture)).1.len(), 2000);
    let details = &setup.records()[0]["details"];
    assert_eq!(details["complete"], false);
    assert_eq!(details["samples"], 2000);
}

#[tokio::test]
async fn a_missing_analyzer_leaves_no_file() {
    let setup = setup("missing").await;
    let client = setup.ready().await;
    let error = client.logic_capture(BUS, &request(10)).await;
    let error = error.expect_err("it does not answer");
    assert_eq!(error.code, ErrorCode::NoResponse);
    assert!(error.action.contains("sigrok-firmware-fx2lafw"), "{error}");
    let error = client.logic_describe(BUS).await;
    assert_eq!(error.expect_err("again").code, ErrorCode::NoResponse);
}

#[tokio::test]
async fn a_stopped_capture_keeps_what_arrived_and_no_process() {
    for reason in ["stop", "leave", "release"] {
        let setup = setup("endless").await;
        let owner = setup.ready().await;
        let other = client(&setup.bus).await;
        let wanted = request(1_000_000);
        {
            let capture = owner.logic_capture(BUS, &wanted);
            tokio::pin!(capture);
            let started = until(async || {
                let progress = other.logic_progress(BUS).await.expect("it answers");
                progress.captured == 1500 && progress.requested == 1_000_000
            });
            tokio::select! {
                result = &mut capture => panic!("it ended: {result:?}"),
                () = started => {}
            }
            // More than one while the program starts another, which is a copy at first.
            assert!(setup.processes() > 0);
            let error = other.close_session().await.expect_err("it has a capture");
            assert_eq!(error.code, ErrorCode::Busy);
            assert!(other.logic_stop(BUS).await.is_err());
            match reason {
                "stop" => owner.logic_stop(BUS).await.expect("it is its own"),
                "release" => owner.release(BUS).await.expect("it is its own"),
                _ => {}
            }
            if reason != "leave" {
                let capture = capture.await.expect("some arrived");
                assert_eq!(capture.samples, 1500);
                assert_eq!(capture.problem, "It was stopped");
                assert_eq!(samples(setup.file(&capture)).1.len(), 1500);
            }
        }
        drop(owner);
        until(async || setup.processes() == 0 && setup.records().len() == 1).await;
        let details = &setup.records()[0]["details"];
        assert_eq!(details["stopped"], true, "{reason}");
        assert_eq!(details["samples"], 1500);
    }
}

#[tokio::test]
async fn the_firmware_does_not_change_the_bus() {
    let setup = setup("loading").await;
    let client = setup.ready().await;
    let look = async || setup.service.send(()).await.expect("it runs");
    let describe = client.logic_describe(BUS);
    let change = async {
        tokio::time::sleep(Duration::from_millis(200)).await;
        setup.sysfs.unplug("1-3");
        look().await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        setup.sysfs.plug_analyzer("1-3", true);
        look().await;
    };
    let (device, ()) = tokio::join!(describe, change);
    device.expect("it answers");
    client
        .logic_describe(BUS)
        .await
        .expect("it is still its own");
    // Without a capture, one that leaves is gone.
    setup.sysfs.unplug("1-3");
    look().await;
    until(async || client.bridges().await.expect("it answers").is_empty()).await;
}

#[tokio::test]
async fn the_flag_and_the_table_decide_what_is_an_analyzer() {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_analyzer("1-3", true);
    // An empty chip can be any board.
    let usb = sysfs.plug("1-4", "04b4", "8613", None);
    sysfs.node("bus/usb/devices", &usb);
    let adapters = adapters(SIGROK.into(), "x".into());
    let service = serve(&bus, &sysfs, "", adapters.clone()).await;
    let bridges = client(&bus).await.bridges().await.expect("it answers");
    let ids: Vec<_> = bridges.iter().map(|bridge| bridge.id.as_str()).collect();
    assert_eq!(ids, ["fx2-usb1-3"]);
    drop(service);

    let bus = Bus::start_for_current_user();
    let _service = serve(&bus, &sysfs, "logic_analyzer = false", adapters).await;
    let bridges = client(&bus).await.bridges().await.expect("it answers");
    assert_eq!(bridges, []);
}

#[tokio::test]
async fn a_capture_cut_by_a_crash_keeps_its_samples() {
    let setup = setup("good").await;
    let client = setup.ready().await;
    let capture = client.logic_capture(BUS, &request(10)).await;
    let session = capture.expect("it works").session;
    let directory = setup.bus.directory().join("sessions").join(&session);
    // What a crash leaves: an open session and a file without its end.
    let description = Description {
        rate_hz: MHZ,
        unit: 1,
        channels: vec![(0, "D0".into())],
    };
    let path = directory.join("captura-2.sr");
    let file = File::create_new(&path).expect("it is created");
    let mut writer = Writer::new(file, &description).expect("it is written");
    writer.add(&vec![1; 3 << 20]).expect("it is written");
    drop(writer);

    let copy = setup.bus.directory().join("copy");
    fs::create_dir_all(copy.join(&session)).expect("it is created");
    for entry in fs::read_dir(&directory).expect("it exists").flatten() {
        fs::copy(entry.path(), copy.join(&session).join(entry.file_name())).expect("copied");
    }
    let recorder = interpres::sessions::Recorder::new(&copy).expect("it is repaired");
    drop(recorder);
    assert_eq!(
        samples(copy.join(&session).join("captura-2.sr")).1.len(),
        3 << 20
    );
    let text = fs::read_to_string(copy.join(&session).join("transacciones.jsonl"));
    let text = text.expect("it exists");
    assert!(
        text.contains("capture_cut") && text.contains("captura-2.sr"),
        "{text}"
    );
    assert!(!text.contains(r#""source":"captura-1.sr""#));
}

const BOARD: &str = "pico-e660/logic";

/// The analyzer of a board, and the file with what `sigrok-cli` was asked.
async fn board(behavior: &str) -> (Setup, Client, PathBuf) {
    use interpres::{bridges::Analyzer, logic::Board};

    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    let usb = sysfs.path().join(sysfs.plug_pico("1-2", "0015", 0));
    let start = bus.directory().display().to_string();
    let driver = format!("{start}-{behavior}");
    let source = driver.clone();
    let adapters = Adapters {
        logic: Arc::new(move |node| {
            let Some(Analyzer::Board(facts)) = node.bridge().analyzer else {
                panic!("it is a board");
            };
            Ok(Source {
                program: SIGROK.into(),
                driver: source.clone(),
                board: Some(Board {
                    model: node.bridge().name,
                    facts,
                    present: usb.clone(),
                }),
            })
        }),
        ..Adapters::kernel()
    };
    let service = serve(&bus, &sysfs, "pico = true", adapters).await;
    let client = client(&bus).await;
    client.acquire(BOARD).await.expect("it is free");
    client.declare_voltage(BOARD, 3300).await.expect("valid");
    let setup = Setup {
        bus,
        sysfs,
        service,
        driver,
    };
    (setup, client, format!("{start}.asked").into())
}

fn wanted(samples: u64) -> LogicCaptureRequest {
    LogicCaptureRequest {
        channels: vec!["4".into(), "9".into()],
        rate_hz: 10 * MHZ,
        samples,
        ..LogicCaptureRequest::default()
    }
}

fn triggered(wait_seconds: u32) -> LogicCaptureRequest {
    LogicCaptureRequest {
        trigger: vec![
            LogicLevel {
                channel: "4".into(),
                high: false,
            },
            LogicLevel {
                channel: "9".into(),
                high: true,
            },
        ],
        before_percent: 25,
        wait_seconds,
        ..wanted(101)
    }
}

#[tokio::test]
async fn the_analyzer_of_a_board_gives_the_same_files() {
    let (setup, client, asked) = board("board").await;
    let device = client.logic_describe(BOARD).await.expect("it answers");
    assert_eq!(device.model, "Pico USB I/O Board");
    assert!(device.triggers && device.memory == 221_760);
    assert!(!device.rates_hz.contains(&(200 * MHZ)));
    // Its pins do not accept 5 V, unlike the ones of an FX2.
    assert!(client.declare_voltage(BOARD, 5000).await.is_err());
    client.declare_voltage(BOARD, 3300).await.expect("valid");

    let capture = client.logic_capture(BOARD, &wanted(101)).await;
    let capture = capture.expect("it works");
    assert!(capture.is_complete(), "{capture:?}");
    let (description, data) = samples(setup.file(&capture));
    assert_eq!(description.unit, 2);
    assert_eq!(description.channels, [(4, "4".into()), (9, "9".into())]);
    assert_eq!(data, b"AB".repeat(101));
    let parameters = &setup.records()[0]["parameters"];
    assert!(parameters.get("trigger").is_none(), "{parameters}");

    let capture = client.logic_capture(BOARD, &triggered(0)).await;
    assert!(capture.expect("it works").is_complete());
    let parameters = &setup.records()[1]["parameters"];
    assert_eq!(
        parameters["trigger"],
        serde_json::json!([{ "channel": "4", "level": "low" }, { "channel": "9", "level": "high" }])
    );
    assert_eq!(parameters["before_percent"], 25);
    assert_eq!(parameters["wait_s"], 30);
    let asked = fs::read_to_string(asked).expect("it was used");
    let asked: Vec<_> = asked.lines().collect();
    // The driver takes groups of 4 samples.
    assert!(asked[0].contains("--config samplerate=10000000 --samples 104 "));
    assert!(asked[1].contains("--triggers 4=0,9=1 --config samplerate=10000000:captureratio=25 "));

    // It goes at once, although the analyzer of a USB device can be away for a moment.
    setup.sysfs.unplug("1-2");
    setup.service.send(()).await.expect("it runs");
    until(async || client.bridges().await.expect("it answers").is_empty()).await;
}

#[tokio::test]
async fn silence_of_a_board_never_lasts_forever() {
    let (setup, client, _) = board("board-hang").await;
    let start = Instant::now();
    let error = client.logic_capture(BOARD, &triggered(1)).await;
    let error = error.expect_err("nothing arrives");
    assert_eq!(error.code, ErrorCode::NoResponse);
    assert!(
        error.message.contains("no way to know which one"),
        "{error}"
    );
    assert!((6..12).contains(&start.elapsed().as_secs()));
    assert_eq!(setup.processes(), 0);
    let details = &setup.records()[0]["details"];
    assert_eq!(details["complete"], false);

    // Stopping it while it waits is not a failure of the analyzer.
    let long = triggered(3600);
    let capture = client.logic_capture(BOARD, &long);
    let stop = async {
        until(async || {
            let progress = client.logic_progress(BOARD).await.expect("it answers");
            progress.requested == 101 && setup.processes() > 0
        })
        .await;
        client.logic_stop(BOARD).await.expect("it is its own");
    };
    let (capture, ()) = tokio::join!(capture, stop);
    let capture = capture.expect("it is an answer");
    assert_eq!((capture.samples, capture.file.as_str()), (0, ""));
    assert_eq!(capture.problem, "It was stopped");
    assert_eq!(setup.processes(), 0);
}

#[tokio::test]
async fn a_board_that_ends_without_all_of_it_is_not_a_success() {
    let (_setup, client, _) = board("board-empty").await;
    let error = client.logic_capture(BOARD, &wanted(100)).await;
    let error = error.expect_err("there is nothing");
    assert_eq!(error.code, ErrorCode::NoResponse);
    assert!(error.message.contains("lost samples, or does not answer"));

    let (setup, client, _) = board("board-short").await;
    let capture = client.logic_capture(BOARD, &wanted(400)).await;
    let capture = capture.expect("some arrived");
    assert_eq!(capture.samples, 100);
    assert!(!capture.is_complete() && !capture.problem.is_empty());
    assert_eq!(samples(setup.file(&capture)).1.len(), 200);
}

/// With the real `sigrok-cli` and the signals that it generates without hardware.
#[tokio::test]
#[ignore = "needs sigrok-cli, which the test container has"]
async fn sigrok_captures_and_opens_the_file() {
    for channels in [8, 16] {
        let bus = Bus::start_for_current_user();
        let sysfs = Sysfs::new();
        sysfs.plug_analyzer("1-3", true);
        let driver = format!("demo:logic_channels={channels}:analog_channels=0");
        let adapters = adapters("/usr/bin/sigrok-cli".into(), driver);
        let _service = serve(&bus, &sysfs, "", adapters).await;
        let client = client(&bus).await;
        client.acquire(BUS).await.expect("it is free");
        client.declare_voltage(BUS, 3300).await.expect("valid");
        let device = client.logic_describe(BUS).await.expect("it answers");
        assert_eq!(device.channels.len(), channels);
        assert_eq!(device.highest_hz, 1000 * MHZ);
        let wanted = LogicCaptureRequest {
            samples: 1_234_567,
            channels: Vec::new(),
            ..request(0)
        };
        let capture = client.logic_capture(BUS, &wanted).await.expect("it works");
        assert!(capture.is_complete(), "{capture:?}");

        // sigrok reads the same samples from the file.
        let path = bus.directory().join("sessions");
        let path = path.join(&capture.session).join(&capture.file);
        let ask = |arguments: &[&str]| {
            let mut command = Command::new("/usr/bin/sigrok-cli");
            let output = command.arg("-i").arg(&path).args(arguments).output();
            let output = output.expect("it is installed");
            assert!(output.status.success(), "{output:?}");
            output.stdout
        };
        let data = ask(&["-O", "binary", "-o", "/dev/stdout"]);
        assert!(data == samples(path.clone()).1);
        assert_eq!(data.len() as u64, capture.samples * channels as u64 / 8);
        let shown = String::from_utf8(ask(&["--show"])).expect("it is text");
        assert!(shown.contains("Samplerate: 1000000"), "{shown}");
        assert!(shown.contains(&format!("Channels: {channels}")), "{shown}");
    }
}
