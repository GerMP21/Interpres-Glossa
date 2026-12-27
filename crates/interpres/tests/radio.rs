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
    Client, ErrorCode, LiveStream, RadioMessage, SensorKey, SensorsRequest, SpectrumCapture,
    SpectrumRequest, SpectrumStarted, SpectrumSweep, StreamRecord,
};
use interpres_common::{sensors, spectrum};
use interpres_testing::{Bus, RTL_SDR, Sysfs};
use serde_json::Value;
use tokio::sync::mpsc::Sender;

const BUS: &str = "rtlsdr-00000001/radio";
const ON: &str = "radio_spectrum = true";
const SENSORS_ON: &str = "radio_sensors = true";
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
    for name in ["rtl_test", "rtl_power", "rtl_433"] {
        symlink(RTL_SDR, programs.join(name)).expect("it is linked");
    }
    fs::write(programs.join("behavior"), behavior).expect("it is written");
    let sysfs = Sysfs::new();
    sysfs.plug_receiver("1-3", "00000001", driver);
    let adapters = Adapters {
        radio: Arc::new(move |node| Source {
            test: programs.join("rtl_test"),
            power: programs.join("rtl_power"),
            sensors: programs.join("rtl_433"),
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

async fn sensors_setup(behavior: &str) -> Setup {
    setup_with(behavior, SENSORS_ON, None).await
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
        if result.sweeps == 0 {
            // All of them arrived with the failure, so there is nothing to keep.
            assert_eq!((&*result.file, sweeps.len()), ("", 0), "{behavior}");
        } else {
            assert_eq!(setup.sweeps(&result.file), sweeps, "{behavior}");
        }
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

fn key(model: &str, id: &str, channel: &str) -> SensorKey {
    SensorKey {
        model: model.into(),
        id: id.into(),
        channel: channel.into(),
    }
}

fn thermometer() -> SensorKey {
    key("Nexus-TH", "92", "1")
}

fn sensors(seconds: u32, saved: Vec<SensorKey>) -> SensorsRequest {
    SensorsRequest {
        frequency_hz: 433_920_000,
        gain_tenths: 197,
        seconds,
        saved,
        ..SensorsRequest::default()
    }
}

/// Everything of a stream until its end, or until something is seen.
async fn heard(
    stream: &mut LiveStream,
    until: impl Fn(&RadioMessage) -> bool,
) -> Vec<RadioMessage> {
    let mut messages = Vec::new();
    loop {
        match stream.next().await.expect("it works") {
            Some(StreamRecord::Data { data, .. }) => {
                messages.push(RadioMessage::decode(&data).expect("it is valid"));
                if messages.last().is_some_and(&until) {
                    return messages;
                }
            }
            Some(StreamRecord::End { .. }) | None => return messages,
            Some(_) => {}
        }
    }
}

impl Setup {
    fn stored(&self, file: &str) -> Vec<sensors::Stored> {
        let file = fs::File::open(self.session().join(file)).expect("it exists");
        let mut stored = Vec::new();
        sensors::read(BufReader::new(file), |own| stored.push(own)).expect("it is valid");
        stored
    }

    fn operations(&self, name: &str) -> Vec<Value> {
        let text = fs::read_to_string(self.session().join("transacciones.jsonl"));
        let text = text.expect("it exists");
        let lines = text.lines().map(serde_json::from_str::<Value>);
        let lines = lines.map(|line| line.expect("it is valid"));
        lines.filter(|line| line["operation"] == name).collect()
    }

    /// Everything that the sessions have on the disk.
    fn everything(&self) -> String {
        let files = fs::read_dir(self.session()).expect("it exists").flatten();
        let texts = files.map(|file| fs::read(file.path()).expect("it is read"));
        texts
            .map(|text| String::from_utf8_lossy(&text).into_owned())
            .collect()
    }
}

#[tokio::test]
async fn only_the_chosen_sensors_are_saved() {
    let setup = sensors_setup("good").await;
    let client = setup.ready().await;
    let other = common::client(&setup.bus).await;
    let started = client.radio_receive(BUS, sensors(60, Vec::new())).await;
    let (started, mut stream) = started.expect("it starts");
    assert_eq!(started.receiver.program, "rtl_433");
    // Nothing is saved until it is chosen.
    let seen = heard(&mut stream, |m| m.sensor.is_none()).await;
    let tire = seen[1].sensor.as_ref().expect("it measures");
    assert_eq!(tire.key, key("Acme-Tire", "5ec7e7", ""));
    assert_eq!((tire.check.as_deref(), tire.saved), (Some("CRC"), false));
    assert_eq!(tire.battery, None);
    assert_eq!(seen[1].level_db, Some(-3.5));

    client
        .radio_choose(BUS, thermometer(), true)
        .await
        .expect("it is its own");
    // Somebody else only sees what is being saved.
    let mut shared = other.subscribe(BUS).await.expect("it is captured");
    let first = heard(&mut shared, |_| true).await;
    assert_eq!(
        first[0].sensor.as_ref().expect("a sensor").key,
        thermometer()
    );
    assert!(
        other
            .radio_choose(BUS, key("Acme-Tire", "5ec7e7", ""), true)
            .await
            .is_err()
    );
    heard(&mut stream, RadioMessage::is_saved).await;
    heard(&mut stream, RadioMessage::is_saved).await;
    client.radio_stop(BUS).await.expect("it is its own");
    assert!(
        heard(&mut shared, |_| false)
            .await
            .iter()
            .all(RadioMessage::is_saved)
    );

    let result = client.radio_sensors(BUS).await.expect("it ended");
    assert!(!result.complete && result.problem == "It was stopped");
    assert_eq!(result.request.saved, [thermometer()]);
    assert!(result.not_chosen > 0 && result.others > 0 && result.saved >= 2);
    assert_eq!((result.not_understood, result.not_stored), (0, 0));
    assert_eq!(result.sensors.len(), 1);
    assert_eq!(result.sensors[0].unverified, result.sensors[0].messages);
    assert!(result.sensors[0].lowest[0].value >= 20.5);
    let stored = setup.stored(&result.file);
    assert_eq!(stored.len(), result.saved as usize);
    assert!(
        stored
            .iter()
            .all(|own| own.model == "Nexus-TH" && own.check.is_none())
    );

    // Nobody else is anywhere, not even what is not a sensor.
    let everything = setup.everything();
    for text in ["Acme", "5ec7e7", "987654", "987655", "c0dec0de", "1234567"] {
        assert!(!everything.contains(text), "{text}");
    }
    let record = &setup.operations("radio.sensors")[0];
    assert_eq!(record["details"]["sha256"], result.sha256.as_str());
    assert_eq!(record["details"]["sensors"][0]["model"], "Nexus-TH");
    assert_eq!(record["details"]["sensors"][0]["channel"], "1");
    let choice = &setup.operations("radio.choose")[0];
    assert_eq!(choice["parameters"]["saved"], true);
    assert_eq!(setup.processes(), 0);
    let asked = setup.arguments();
    assert!(
        asked.contains(
            "rtl_433 -c /dev/null -d 0 -f 433920000 -s 250000 -g 19.7 -F json -F log \
             -M level -C si\n"
        ),
        "{asked}"
    );
    // Without a reception, nothing can be chosen.
    let late = client.radio_choose(BUS, thermometer(), false).await;
    assert!(late.expect_err("it ended").message.contains("No sensors"));
}

#[tokio::test]
async fn a_whole_reception_can_save_from_the_start() {
    let setup = sensors_setup("invalid").await;
    let client = setup.ready().await;
    let started = client
        .radio_receive(BUS, sensors(1, vec![thermometer()]))
        .await;
    let (_, mut stream) = started.expect("it starts");
    let seen = heard(&mut stream, |_| false).await;
    let result = client.radio_sensors(BUS).await.expect("it ended");
    assert!(result.complete, "{}", result.problem);
    let saved = seen.iter().filter(|m| m.is_saved()).count();
    assert_eq!(saved, result.saved as usize);
    // The cut one, and the one whose temperature is a word.
    assert_eq!(result.not_understood, 2);
    let details = &setup.operations("radio.sensors")[0];
    assert_eq!(details["parameters"]["chosen"][0]["id"], "92");
    assert_eq!(details["result"], "ok");
}

#[tokio::test]
async fn silence_and_failures_of_sensors_are_told_apart() {
    let setup = sensors_setup("silent").await;
    let client = setup.ready().await;
    let started = client
        .radio_receive(BUS, sensors(1, vec![thermometer()]))
        .await;
    let (started, mut stream) = started.expect("it starts");
    assert!(heard(&mut stream, |_| false).await.is_empty());
    let result = client.radio_sensors(BUS).await.expect("it ended");
    assert!(result.complete && result.file.is_empty() && result.saved == 0);
    assert!(!setup.session().join(started.file).exists());

    let setup = sensors_setup("ends").await;
    let client = setup.ready().await;
    let started = client
        .radio_receive(BUS, sensors(60, vec![thermometer()]))
        .await;
    let (_, mut stream) = started.expect("it starts");
    heard(&mut stream, |_| false).await;
    let result = client.radio_sensors(BUS).await.expect("it ended");
    // What arrived before the failure stays, and nobody tries again.
    assert_eq!((result.complete, result.saved), (false, 3));
    assert!(
        result.problem.contains("async read stalled"),
        "{}",
        result.problem
    );
    assert_eq!(setup.arguments().matches("rtl_433").count(), 1);
    assert_eq!(setup.processes(), 0);

    let setup = sensors_setup("good").await;
    let client = setup.ready().await;
    let started = client
        .radio_receive(BUS, sensors(60, vec![thermometer()]))
        .await;
    let (_, mut stream) = started.expect("it starts");
    heard(&mut stream, RadioMessage::is_saved).await;
    setup.sysfs.unplug("1-3");
    setup.service.send(()).await.expect("it runs");
    heard(&mut stream, |_| false).await;
    until(|| setup.processes() == 0 && !setup.operations("radio.sensors").is_empty()).await;
    let record = &setup.operations("radio.sensors")[0];
    assert_eq!(record["error"]["code"], "disconnected", "{record}");
}

#[tokio::test]
async fn sensors_and_spectrum_are_apart() {
    // Each one has its flag.
    let setup = setup_with("good", ON, None).await;
    let client = setup.ready().await;
    let error = client.radio_receive(BUS, sensors(1, Vec::new())).await;
    let error = error.map(|_| ()).expect_err("it is off");
    assert!(error.action.contains("radio_sensors = true"), "{error}");
    assert_eq!(setup.arguments(), "");
    let setup = sensors_setup("good").await;
    let client = setup.ready().await;
    client.radio_describe(BUS).await.expect("either is enough");
    let error = client.radio_capture(BUS, request(433, 435, 1)).await;
    assert!(
        error
            .map(|_| ())
            .expect_err("it is off")
            .action
            .contains("radio_spectrum")
    );

    // And only one of them has the receiver.
    let both = format!("{ON}\n{SENSORS_ON}");
    let setup = setup_with("stubborn", &both, None).await;
    let client = setup.ready().await;
    let capture = client.radio_capture(BUS, request(433, 435, 60)).await;
    let (_, mut sweeps) = capture.expect("it starts");
    while !matches!(sweeps.next().await, Ok(Some(StreamRecord::Data { .. }))) {}
    let error = client.radio_receive(BUS, sensors(1, Vec::new())).await;
    assert_eq!(error.map(|_| ()).expect_err("busy").code, ErrorCode::Busy);
    assert!(matches!(
        sweeps.next().await,
        Ok(Some(StreamRecord::Data { .. }))
    ));
    client.radio_stop(BUS).await.expect("it is its own");
    let received = client.radio_receive(BUS, sensors(60, Vec::new())).await;
    let (_, mut stream) = received.expect("it is free");
    heard(&mut stream, |_| true).await;
    let start = Instant::now();
    client.radio_stop(BUS).await.expect("it is its own");
    assert!(start.elapsed() < Duration::from_secs(3));
    assert_eq!(setup.processes(), 0);
    // The spectrum of before is not the last thing any more.
    assert!(client.radio_result(BUS).await.is_err());
    let error = client.radio_receive(
        BUS,
        SensorsRequest {
            frequency_hz: 2_000 * MHZ,
            ..sensors(1, Vec::new())
        },
    );
    let error = error.await.map(|_| ()).expect_err("too high");
    assert!(error.message.contains("does not usually reach"), "{error}");
}

#[tokio::test]
async fn sensors_cut_by_a_crash_are_kept() {
    let setup = sensors_setup("good").await;
    let client = setup.ready().await;
    let started = client
        .radio_receive(BUS, sensors(1, vec![thermometer()]))
        .await;
    heard(&mut started.expect("it starts").1, |_| false).await;
    let result = client.radio_sensors(BUS).await.expect("it ended");
    let session = setup.session();
    let whole = fs::read(session.join(&result.file)).expect("it exists");
    let copy = setup.bus.directory().join("copy");
    let copied = copy.join(session.file_name().expect("it has a name"));
    fs::create_dir_all(&copied).expect("it is created");
    for entry in fs::read_dir(&session).expect("it exists").flatten() {
        fs::copy(entry.path(), copied.join(entry.file_name())).expect("it is copied");
    }
    let cut = copied.join("sensores-radio-2.jsonl");
    fs::write(&cut, &whole[..whole.len() - 10]).expect("it is written");
    drop(interpres::sessions::Recorder::new(&copy).expect("it is repaired"));
    let kept = fs::read_to_string(cut).expect("it exists");
    assert_eq!(kept.lines().count(), result.saved as usize - 1);
    assert!(kept.ends_with("}\n"));
    assert_eq!(
        fs::read(copied.join(&result.file)).expect("it exists"),
        whole
    );
}

/// The output of the program itself, from a code that we made. It uses no receiver.
#[test]
#[ignore = "needs rtl_433"]
fn the_real_program_is_understood() {
    let run = |options: &[&str]| {
        let mut command = std::process::Command::new("rtl_433");
        command.args([
            "-c",
            "/dev/null",
            "-F",
            "json",
            "-F",
            "log",
            "-M",
            "level",
            "-C",
            "si",
        ]);
        let output = command.args(options).output().expect("it is installed");
        String::from_utf8(output.stdout).expect("it is text")
    };
    // 21.2 °C and 40 %, in channel 1.
    let code = ["{36}5c80d4f28"; 4].join("/");
    let output = run(&["-R", "19", "-y", &code]);
    let line = output.lines().find(|line| line.starts_with('{'));
    let message = sensors::parse(line.expect("it decodes it")).expect("it is understood");
    let sensor = message.sensor.expect("it measures");
    assert_eq!(sensor.key, thermometer());
    let values: Vec<_> = sensor.values.iter().map(sensors::value_text).collect();
    assert_eq!(values, ["21.2 °C", "40 %"]);
    assert_eq!((sensor.battery, sensor.check), (Some(1.0), None));

    // It still uses our names for what it measures.
    let mut command = std::process::Command::new("rtl_433");
    command.args(["-c", "/dev/null", "-F", "csv", "-C", "si", "-y", &code]);
    let output = command.output().expect("it is installed").stdout;
    let output = String::from_utf8_lossy(&output).into_owned();
    let fields: Vec<_> = output
        .lines()
        .next()
        .expect("its fields")
        .split(',')
        .collect();
    for (field, _, _) in sensors::MEASUREMENTS {
        assert!(fields.contains(&field), "{field}");
    }
}

/// With a real receiver, which nothing else may be using. Its levels are not published.
#[tokio::test]
#[ignore = "needs an RTL-SDR"]
async fn a_real_receiver_measures() {
    if std::env::var_os("INTERPRES_TEST_CONTAINER").is_some() {
        eprintln!("a container has no receiver, so nothing was checked");
        return;
    }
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

/// The same for sensors. Only how many were heard is shown, since they can belong to
/// anybody.
#[tokio::test]
#[ignore = "needs an RTL-SDR"]
async fn a_real_receiver_hears_sensors() {
    if std::env::var_os("INTERPRES_TEST_CONTAINER").is_some() {
        eprintln!("a container has no receiver, so nothing was checked");
        return;
    }
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_receiver("1-3", "00000001", None);
    let _service = serve(&bus, &sysfs, SENSORS_ON, Adapters::kernel()).await;
    let client = client(&bus).await;
    client.acquire(BUS).await.expect("it is free");
    for frequency_hz in [433_920_000, 915 * MHZ] {
        let request = SensorsRequest {
            frequency_hz,
            automatic_gain: true,
            ..sensors(5, Vec::new())
        };
        let started = client.radio_receive(BUS, request).await;
        heard(&mut started.expect("it starts").1, |_| false).await;
        let result = client.radio_sensors(BUS).await.expect("it ended");
        assert!(result.complete, "{}", result.problem);
        assert_eq!((result.saved, result.not_understood), (0, 0));
        println!("{} sensors and {} others", result.not_chosen, result.others);
    }
}
