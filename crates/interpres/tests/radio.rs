// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Spectra of a radio receiver, through the API and down to the files.

mod common;

use std::{
    fs,
    io::BufReader,
    os::unix::fs::symlink,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

use common::{client, serve};
use interpres::{hardware::Adapters, radio::Source};
use interpres_client::{
    Client, ErrorCode, LiveStream, SpectrumCapture, SpectrumRequest, SpectrumStarted,
    SpectrumSweep, StreamRecord,
};
use interpres_common::spectrum;
use interpres_testing::{Bus, RTL_SDR, Sysfs};
use serde_json::Value;
use tokio::sync::mpsc::Sender;

const BUS: &str = "rtlsdr-00000001/radio";
const ON: &str = "radio_spectrum = true";
const MHZ: u64 = 1_000_000;

struct Setup {
    bus: Bus,
    sysfs: Sysfs,
    service: Sender<()>,
}

/// A receiver that behaves in a way that `crates/testing/programs/rtl-sdr` knows.
async fn setup_with(behavior: &str, flags: &str, driver: Option<&str>) -> Setup {
    let bus = Bus::start_for_current_user();
    let programs = bus.directory().join("programs");
    fs::create_dir(&programs).expect("it is created");
    for name in ["rtl_test", "rtl_power"] {
        symlink(RTL_SDR, programs.join(name)).expect("it is linked");
    }
    fs::write(programs.join("behavior"), behavior).expect("it is written");
    let sysfs = Sysfs::new();
    sysfs.plug_receiver("1-3", "00000001", driver);
    let adapters = Adapters {
        radio: Arc::new(move |node| Source {
            test: programs.join("rtl_test"),
            power: programs.join("rtl_power"),
            ..Source::usb(node)
        }),
        ..Adapters::kernel()
    };
    let service = serve(&bus, &sysfs, flags, adapters).await;
    Setup {
        bus,
        sysfs,
        service,
    }
}

async fn setup(behavior: &str) -> Setup {
    setup_with(behavior, ON, None).await
}

impl Setup {
    async fn ready(&self) -> Client {
        let client = client(&self.bus).await;
        client.acquire(BUS).await.expect("it is free");
        client
    }

    /// What the programs were asked for.
    fn arguments(&self) -> String {
        let path = self.bus.directory().join("programs/arguments");
        fs::read_to_string(path).unwrap_or_default()
    }

    /// Processes that still measure. Each test has its own directory.
    fn processes(&self) -> usize {
        let directory = self.bus.directory().display().to_string();
        let entries = fs::read_dir("/proc").expect("it exists").flatten();
        entries
            .filter_map(|entry| fs::read(entry.path().join("cmdline")).ok())
            .map(|line| String::from_utf8_lossy(&line).into_owned())
            .filter(|line| line.contains(&directory) && line.contains("programs"))
            .count()
    }

    fn session(&self) -> PathBuf {
        let sessions = fs::read_dir(self.bus.directory().join("sessions")).expect("it exists");
        sessions.flatten().next().expect("a session").path()
    }

    fn records(&self) -> Vec<Value> {
        let text = fs::read_to_string(self.session().join("transacciones.jsonl"));
        let text = text.expect("it exists");
        let lines = text.lines().map(serde_json::from_str::<Value>);
        let lines = lines.map(|line| line.expect("it is valid"));
        lines
            .filter(|line| line["operation"] == "radio.spectrum")
            .collect()
    }

    fn sweeps(&self, file: &str) -> Vec<SpectrumSweep> {
        let file = fs::File::open(self.session().join(file)).expect("it exists");
        let length = file.metadata().expect("it exists").len();
        let mut sweeps = Vec::new();
        let whole = spectrum::read(BufReader::new(file), |_, sweep| sweeps.push(sweep));
        assert_eq!(whole.expect("it is valid"), length);
        sweeps
    }
}

fn request(low_mhz: u64, high_mhz: u64, seconds: u32) -> SpectrumRequest {
    SpectrumRequest {
        low_hz: low_mhz * MHZ,
        high_hz: high_mhz * MHZ,
        step_hz: 50_000,
        automatic_gain: false,
        gain_tenths: 197,
        seconds,
    }
}

/// Reads a stream to its end. Returns the sweeps and why it ended.
async fn read(mut stream: LiveStream) -> (Vec<SpectrumSweep>, String) {
    let mut sweeps = Vec::new();
    loop {
        match stream.next().await.expect("it works") {
            Some(StreamRecord::Data { data, .. }) => {
                sweeps.push(SpectrumSweep::decode(&data).expect("it is whole"));
            }
            Some(StreamRecord::End { reason }) => return (sweeps, reason),
            Some(_) => {}
            None => panic!("the end has a reason"),
        }
    }
}

async fn measure(
    client: &Client,
    request: SpectrumRequest,
) -> (SpectrumStarted, Vec<SpectrumSweep>, SpectrumCapture) {
    let capture = client.radio_capture(BUS, request).await;
    let (started, stream) = capture.expect("it starts");
    let (sweeps, _) = read(stream).await;
    let result = client.radio_result(BUS).await.expect("it ended");
    (started, sweeps, result)
}

async fn until(condition: impl Fn() -> bool) {
    for _ in 0..300 {
        if condition() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("it did not happen in time");
}

#[tokio::test]
async fn a_known_signal_is_measured() {
    let setup = setup("good").await;
    let client = setup.ready().await;
    let receiver = client.radio_describe(BUS).await.expect("it answers");
    assert_eq!(receiver.tuner, "Fitipower FC0013");
    assert_eq!(receiver.ranges_hz, [(22 * MHZ, 1100 * MHZ)]);
    assert_eq!(receiver.gains_tenths, [-99, 0, 71, 197]);
    assert_eq!(receiver.program, "rtl_power");
    assert_eq!(receiver.program_sha256.len(), 64);

    let (started, sweeps, result) = measure(&client, request(431, 437, 1)).await;
    assert_eq!((started.interval_s, started.receiver), (1, receiver));
    assert!(result.complete && result.problem.is_empty(), "{result:?}");
    assert_eq!(result.file, "espectro-1.csv");
    assert!(result.sweeps > 3 && result.cut == 0, "{result:?}");
    assert_eq!(sweeps.len(), result.sweeps as usize);
    assert_eq!(sweeps[0].parts.len(), 3);
    // The file has the same levels as the live data.
    assert_eq!(setup.sweeps(&result.file), sweeps);

    // The signal, and the center of each tuning, which the receiver produces.
    let peaks: Vec<_> = result.peaks.iter().map(|p| (p.hz, p.doubtful)).collect();
    assert_eq!(peaks[0], (433_906_250, false));
    let mut centers: Vec<_> = peaks[1..].to_vec();
    centers.sort_unstable();
    assert_eq!(centers, [432, 434, 436].map(|mhz| (mhz * MHZ, true)));
    // The first sweep is 30 dB higher, and does not count.
    assert!((-21.0..-19.0).contains(&result.floor_db), "{result:?}");

    let record = &setup.records()[0];
    assert_eq!(record["result"], "ok");
    assert_eq!(record["parameters"]["gain_db"], 19.7);
    assert_eq!(record["parameters"]["file"], "espectro-1.csv");
    assert_eq!(record["details"]["complete"], true);
    assert_eq!(record["details"]["tuner"], "Fitipower FC0013");
    assert_eq!(record["details"]["sha256"], result.sha256.as_str());
    assert_eq!(record["details"]["peaks"][0]["hz"], 433_906_250);
    assert_eq!(setup.processes(), 0);
    let asked = setup.arguments();
    assert!(
        asked.contains(
            "rtl_power -d 0 -f 431000000:437000000:50000 -i 1 -c 25% -w hamming -g 19.7 -\n"
        ),
        "{asked}"
    );
    // Listening is not a write.
    assert!(!setup.session().join("escrituras.log").exists());
}

#[tokio::test]
async fn the_flag_is_needed_and_nothing_is_opened_without_it() {
    let setup = setup_with("good", "", None).await;
    let client = setup.ready().await;
    for error in [
        client.radio_describe(BUS).await.expect_err("it is off"),
        client
            .radio_capture(BUS, request(433, 435, 1))
            .await
            .map(|_| ())
            .expect_err("it is off"),
    ] {
        assert_eq!(error.code, ErrorCode::Unsupported);
        assert!(error.action.contains("radio_spectrum = true"), "{error}");
    }
    assert_eq!(setup.arguments(), "");
}

#[tokio::test]
async fn what_cannot_be_measured_is_rejected_before_it_starts() {
    let setup = setup("good").await;
    let other = client(&setup.bus).await;
    let error = other.radio_describe(BUS).await.expect_err("not its own");
    assert_eq!(error.code, ErrorCode::NotAcquired);
    let client = setup.ready().await;
    let error = client.radio_result(BUS).await.expect_err("nothing yet");
    assert!(error.message.contains("Nothing was measured"), "{error}");
    let result = client.radio_capture(BUS, request(1500, 1502, 1)).await;
    let error = result.map(|_| ()).expect_err("the tuner does not reach it");
    assert!(error.message.contains("from 22 MHz to 1100 MHz"), "{error}");
    assert!(!setup.arguments().contains("rtl_power"));
    let sessions = setup.bus.directory().join("sessions");
    assert_eq!(fs::read_dir(sessions).expect("it exists").count(), 0);
    // Another receiver, with the serial number that many of them share.
    setup.sysfs.plug_receiver("1-4", "00000001", None);
    setup.service.send(()).await.expect("it runs");
    let mut error = client.radio_describe(BUS).await;
    for _ in 0..100 {
        if error.is_err() {
            break;
        }
        error = client.radio_describe(BUS).await;
    }
    let error = error.expect_err("it can be any of them");
    assert!(error.action.contains("Leave only one"), "{error}");
}

#[tokio::test]
async fn who_has_the_receiver_is_explained() {
    for (behavior, driver, code, text) in [
        ("busy", None, ErrorCode::Busy, "Another program"),
        ("missing", None, ErrorCode::NoResponse, "did not find"),
        (
            "good",
            Some("dvb_usb_rtl28xxu"),
            ErrorCode::Busy,
            "`dvb_usb_rtl28xxu`",
        ),
    ] {
        let setup = setup_with(behavior, ON, driver).await;
        let client = setup.ready().await;
        let error = client.radio_describe(BUS).await.expect_err(behavior);
        assert_eq!(error.code, code, "{error}");
        assert!(error.message.contains(text), "{error}");
        assert_eq!(setup.arguments().is_empty(), driver.is_some());
    }
    // The one that lends it to programs does not have it.
    let setup = setup_with("good", ON, Some("usbfs")).await;
    let client = setup.ready().await;
    client.radio_describe(BUS).await.expect("it is free");
}

#[tokio::test]
async fn an_unknown_tuner_is_used_and_said() {
    let setup = setup("unknown").await;
    let client = setup.ready().await;
    let (started, _, result) = measure(&client, request(1500, 1502, 1)).await;
    assert_eq!(started.receiver.tuner, "Acme X1");
    assert!(!started.receiver.is_range_known());
    assert!(result.complete);
    assert_eq!(setup.records()[0]["details"]["range_checked"], false);
}

#[tokio::test]
async fn a_tuner_that_tests_itself_is_not_waited_for() {
    let setup = setup("benchmark").await;
    let client = setup.ready().await;
    let start = Instant::now();
    client.radio_describe(BUS).await.expect("it answers");
    assert!(start.elapsed() < Duration::from_secs(5));
    assert_eq!(setup.processes(), 0);
}

#[tokio::test]
async fn what_arrived_before_a_failure_is_kept() {
    for (behavior, text, code) in [
        ("pulled", "sync read failed", "disconnected"),
        ("ends", "ended", "internal"),
        ("invalid", "unexpected", "internal"),
        ("elsewhere", "unexpected", "internal"),
    ] {
        let setup = setup(behavior).await;
        let client = setup.ready().await;
        let (_, sweeps, result) = measure(&client, request(431, 437, 30)).await;
        assert!(!result.complete, "{behavior}");
        assert!(result.problem.contains(text), "{behavior}: {result:?}");
        // On a slow computer some can arrive with the failure, and those are counted.
        let all = result.sweeps + result.cut;
        assert!((2..=4).contains(&all), "{behavior}: {result:?}");
        if behavior == "ends" {
            assert_eq!((result.sweeps, result.cut), (3, 0));
        }
        assert_eq!(setup.sweeps(&result.file), sweeps, "{behavior}");
        let record = &setup.records()[0];
        assert_eq!(record["details"]["complete"], false);
        assert_eq!(record["error"]["code"], code, "{record}");
        assert_eq!(setup.processes(), 0, "{behavior}");
        // Another attempt only starts if somebody asks for it.
        assert_eq!(setup.arguments().matches("rtl_power").count(), 1);
    }
}

#[tokio::test]
async fn a_sweep_without_all_its_parts_is_counted() {
    let setup = setup("cut").await;
    let client = setup.ready().await;
    let (_, sweeps, result) = measure(&client, request(431, 437, 1)).await;
    assert_eq!(result.cut, 1, "{result:?}");
    assert!(sweeps.iter().all(|sweep| sweep.parts.len() == 3));
    assert_eq!(setup.records()[0]["details"]["cut"], 1);
}

#[tokio::test]
async fn a_disconnected_receiver_ends_the_capture() {
    let setup = setup("good").await;
    let client = setup.ready().await;
    let capture = client.radio_capture(BUS, request(433, 435, 60)).await;
    let (_, mut stream) = capture.expect("it starts");
    let mut seen = 0;
    while seen < 3 {
        let record = stream.next().await.expect("it works");
        seen += usize::from(matches!(record, Some(StreamRecord::Data { .. })));
    }
    setup.sysfs.unplug("1-3");
    setup.service.send(()).await.expect("it runs");
    read(stream).await;
    until(|| setup.processes() == 0 && setup.records().len() == 1).await;
    let record = &setup.records()[0];
    assert_eq!(record["error"]["code"], "disconnected", "{record}");
    assert_eq!(record["details"]["stopped"], false);
    assert!(record["details"]["sweeps"].as_u64() >= Some(3));
}

#[tokio::test]
async fn a_stopped_capture_ends_soon_and_leaves_no_process() {
    for (behavior, reason) in [
        ("good", "stop"),
        ("stubborn", "stop"),
        ("good", "release"),
        ("good", "leave"),
    ] {
        let setup = setup(behavior).await;
        let owner = setup.ready().await;
        let other = client(&setup.bus).await;
        let capture = owner.radio_capture(BUS, request(433, 435, 3600)).await;
        let (started, mut stream) = capture.expect("it starts");
        while !matches!(stream.next().await, Ok(Some(StreamRecord::Data { .. }))) {}
        assert!(setup.processes() > 0);
        let busy = owner.radio_describe(BUS).await.expect_err("it measures");
        assert_eq!(busy.code, ErrorCode::Busy);
        assert_eq!(
            owner.radio_result(BUS).await.expect_err("not yet").code,
            ErrorCode::Busy
        );
        let error = other.close_session().await.expect_err("it has a capture");
        assert_eq!(error.code, ErrorCode::Busy);
        assert!(other.radio_stop(BUS).await.is_err());
        let start = Instant::now();
        match reason {
            "stop" => owner.radio_stop(BUS).await.expect("it is its own"),
            "release" => owner.release(BUS).await.expect("it is its own"),
            _ => drop(owner),
        }
        until(|| setup.processes() == 0 && setup.records().len() == 1).await;
        let elapsed = start.elapsed();
        assert!(elapsed < Duration::from_secs(3), "{behavior}: {elapsed:?}");
        let details = &setup.records()[0]["details"];
        assert_eq!(details["stopped"], true, "{reason}");
        assert!(!setup.sweeps(&started.file).is_empty());
        other.close_session().await.expect("nothing is in progress");
    }
}

/// It takes the time that a receiver has to start and to give three sweeps.
#[tokio::test]
async fn a_silent_receiver_is_not_waited_for_forever() {
    let setup = setup("silent").await;
    setup.sysfs.plug_mcp2221("1-5", None, 8);
    setup.service.send(()).await.expect("it runs");
    let client = setup.ready().await;
    let capture = client.radio_capture(BUS, request(433, 435, 10)).await;
    let (started, stream) = capture.expect("it starts");
    // Another bus continues meanwhile.
    let start = Instant::now();
    client.bus_status().await.expect("it answers");
    assert!(start.elapsed() < Duration::from_secs(1));
    let (sweeps, reason) = read(stream).await;
    assert!(sweeps.is_empty());
    assert!(reason.contains("stopped giving levels"), "{reason}");
    let result = client.radio_result(BUS).await.expect("it ended");
    assert_eq!((result.file.as_str(), result.sweeps), ("", 0));
    assert_eq!(setup.records()[0]["error"]["code"], "timeout");
    assert!(!setup.session().join(started.file).exists());
    assert_eq!(setup.processes(), 0);
}

#[tokio::test]
async fn a_capture_cut_by_a_crash_keeps_its_sweeps() {
    let setup = setup("good").await;
    let client = setup.ready().await;
    let (_, _, result) = measure(&client, request(431, 437, 1)).await;
    // What a crash leaves: an open session and a file with half a sweep.
    let session = setup.session();
    let whole = fs::read(session.join(&result.file)).expect("it exists");
    let copy = setup.bus.directory().join("copy");
    let copied = copy.join(session.file_name().expect("it has a name"));
    fs::create_dir_all(&copied).expect("it is created");
    for entry in fs::read_dir(&session).expect("it exists").flatten() {
        fs::copy(entry.path(), copied.join(entry.file_name())).expect("it is copied");
    }
    let cut = &whole[..whole.len() - 100];
    fs::write(copied.join("espectro-2.csv"), cut).expect("it is written");
    drop(interpres::sessions::Recorder::new(&copy).expect("it is repaired"));

    let file = fs::File::open(copied.join("espectro-2.csv")).expect("it exists");
    let length = file.metadata().expect("it exists").len();
    let mut sweeps = 0;
    let read = spectrum::read(BufReader::new(file), |_, _| sweeps += 1);
    assert_eq!(read.expect("it is valid"), length);
    assert_eq!(sweeps, result.sweeps - 1);
    assert_eq!(
        fs::read(copied.join(&result.file)).expect("it exists"),
        whole
    );
    let text = fs::read_to_string(copied.join("transacciones.jsonl")).expect("it exists");
    assert!(
        text.contains("capture_cut") && text.contains("espectro-2.csv"),
        "{text}"
    );
    assert!(!text.contains(r#""source":"espectro-1.csv""#));
}

/// With a real receiver, which nothing else may be using. Its levels are not published.
#[tokio::test]
#[ignore = "needs an RTL-SDR"]
async fn a_real_receiver_measures() {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_receiver("1-3", "00000001", None);
    let _service = serve(&bus, &sysfs, ON, Adapters::kernel()).await;
    let client = client(&bus).await;
    client.acquire(BUS).await.expect("it is free");
    let receiver = client.radio_describe(BUS).await.expect("it answers");
    assert!(!receiver.gains_tenths.is_empty());
    let gain = *receiver.gains_tenths.last().expect("it has some");
    for (low, high) in [(433, 435), (902, 928)] {
        let request = SpectrumRequest {
            gain_tenths: gain,
            ..request(low, high, 5)
        };
        let (_, sweeps, result) = measure(&client, request).await;
        assert!(result.complete, "{}", result.problem);
        assert_eq!((result.cut, result.not_stored), (0, 0));
        assert!(sweeps.len() >= 4, "{}", sweeps.len());
    }
}
