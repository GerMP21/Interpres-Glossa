// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Finding, reading, annotating and exporting sessions through the API.

mod common;

use std::{
    collections::BTreeMap,
    fs::{self, File},
    path::Path,
};

use common::{client, serve_with_polkit};
use interpres::{
    sessions::{
        Recorder,
        export::export,
        index::{self, Index},
        specification::check_line,
    },
    sim::I2cBus,
};
use interpres_client::{ErrorCode, RecordFilter, SessionFilter, SessionState};
use interpres_common::{
    edges::{self, Stored},
    package, report,
    session::{Line, parse_metadata},
    spectrum,
};
use interpres_testing::{Bus, Sysfs};
use serde_json::Value;

#[tokio::test]
async fn a_session_is_found_annotated_and_exported() {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    let (_service, _polkit) = serve_with_polkit(&bus, &sysfs, "", I2cBus::new().adapters()).await;
    let client = client(&bus).await;
    let id = client.open_session("Pump").await.expect("it opens").id;
    let notes = client.annotate_session(&id, "Pump 2", "Cable").await;
    assert_eq!(notes.expect("it is stored").name, "Pump 2");
    let filter = |text: &str| SessionFilter {
        text: text.into(),
        ..SessionFilter::default()
    };
    let found = client.find_sessions(&filter("pump 2")).await.expect("ok");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].info.state, SessionState::Open);
    assert_eq!(
        (&*found[0].info.name, &*found[0].notes.text),
        ("Pump", "Cable")
    );
    assert!(
        client
            .find_sessions(&filter("other"))
            .await
            .expect("ok")
            .is_empty()
    );
    let wrong = SessionFilter {
        from: "23/12".into(),
        ..SessionFilter::default()
    };
    let error = client.find_sessions(&wrong).await.expect_err("not a day");
    assert_eq!(error.code, ErrorCode::Unsupported);
    let records = client
        .session_records::<Line>(&id, 0, 10, RecordFilter::All)
        .await;
    assert_eq!(records.expect("it is empty"), []);
    let records = client.session_records::<Line>("../x", 0, 10, RecordFilter::All);
    assert!(records.await.is_err());
    let long = "x".repeat(201);
    let error = client.annotate_session(&id, &long, "").await;
    assert_eq!(error.expect_err("too long").code, ErrorCode::Unsupported);

    client.close_session().await.expect("it closes");
    let path = bus.directory().join("package.tar.zst");
    let file = File::create_new(&path).expect("it is new");
    let exported = client.export_session(&id, file.into()).await.expect("ok");
    let checked = package::verify(&path).expect("it can be read");
    assert_eq!((checked.session, checked.hash), (id, exported.hash));
    assert_eq!(checked.problems, [""; 0]);
}

const SAMPLES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/data/sessions");

/// Copies a sample to a directory of sessions, and returns its identifier.
fn sample(kind: &str, root: &Path) -> String {
    let mut directories = fs::read_dir(Path::new(SAMPLES).join(kind)).expect("it exists");
    let from = directories.next().expect("one session").expect("readable");
    let id = from.file_name().into_string().expect("it is text");
    let to = root.join(&id);
    fs::create_dir_all(&to).expect("it is created");
    for file in fs::read_dir(from.path()).expect("it exists") {
        let file = file.expect("readable");
        fs::copy(file.path(), to.join(file.file_name())).expect("it is copied");
    }
    id
}

#[test]
fn the_samples_have_what_the_specification_says() {
    let expected = fs::read_to_string(Path::new(SAMPLES).join("expected.json")).expect("exists");
    let expected: Value = serde_json::from_str(&expected).expect("it is valid");
    for (kind, expected) in expected.as_object().expect("an object") {
        let root = tempfile::tempdir().expect("a temporary directory");
        let id = sample(kind, root.path());
        let directory = root.path().join(&id);
        let metadata = fs::read_to_string(directory.join("sesion.toml")).expect("it exists");
        let recorder = Recorder::new(root.path()).expect("it works");
        assert_eq!(recorder.list().expect("it lists").len(), 1);
        let mut index = Index::new(root.path());
        let found = index.find(&SessionFilter::default()).expect("it finds");
        let summary = &found[0];
        assert_eq!(summary.writes, expected["writes"], "{kind}");
        if expected["problem"].is_null() {
            assert_eq!(summary.problem, "", "{kind}");
            assert_eq!(summary.info.operations, expected["operations"], "{kind}");
            assert_eq!(summary.info.losses, expected["losses"], "{kind}");
        } else {
            let place = expected["problem"].as_str().expect("a text");
            assert!(summary.problem.contains(place), "{}", summary.problem);
        }
        // What this version writes is what the sample has, to the last byte.
        let parsed = parse_metadata(&metadata, kind).expect("it is valid");
        let written = toml::to_string(&parsed).expect("it serializes");
        assert_eq!(written, metadata, "{kind}");
        let lines = fs::read_to_string(directory.join("transacciones.jsonl")).expect("exists");
        for line in lines.lines() {
            let line: Value = serde_json::from_str(line).expect("it is valid");
            assert_eq!(check_line(&line), Ok(()), "{kind}");
        }
        let after = fs::read_to_string(directory.join("sesion.toml")).expect("it exists");
        assert_eq!(after, metadata, "{kind} was changed");
    }
}

/// The sample was not written by this program, so its numbers were found by another one.
#[test]
fn the_sample_of_a_spectrum_has_what_its_record_says() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let directory = root.path().join(sample("spectrum", root.path()));
    let file = File::open(directory.join("espectro-1.csv")).expect("it exists");
    let mut summary = spectrum::Summary::default();
    let mut sweeps = 0;
    let whole = spectrum::read(std::io::BufReader::new(&file), |_, sweep| {
        sweeps += 1;
        summary.add(&sweep).expect("it has the same frequencies");
    });
    let length = file.metadata().expect("it exists").len();
    assert_eq!(whole.expect("it is valid"), length);
    let record = fs::read_to_string(directory.join("transacciones.jsonl")).expect("it exists");
    let record: Value = serde_json::from_str(&record).expect("it is valid");
    let details = &record["details"];
    assert_eq!(details["sweeps"], sweeps);
    let floor = summary.floor().map(spectrum::rounded);
    assert_eq!(details["floor_db"].as_f64(), floor);
    let peaks = serde_json::to_value(summary.peaks()).expect("it serializes");
    assert_eq!(details["peaks"], peaks);
}

/// Neither was this one.
#[test]
fn the_sample_of_edges_has_what_its_record_says() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let directory = root.path().join(sample("edges", root.path()));
    let content = fs::read(directory.join("flancos-1.csv")).expect("it exists");
    let mut lines = BTreeMap::<u32, [u64; 3]>::new();
    let (mut bridge_lost, mut not_stored) = (0, 0);
    let whole = edges::read(&*content, |stored| match stored {
        Stored::Edge {
            line, rising, lost, ..
        } => {
            let own = lines.entry(line).or_default();
            own[usize::from(!rising)] += 1;
            own[2] += lost;
        }
        Stored::BridgeLost { times, .. } => bridge_lost += times,
        Stored::NotStored { edges, .. } => not_stored += edges,
    });
    assert_eq!(whole.expect("it is valid"), content.len() as u64);
    let records = fs::read_to_string(directory.join("transacciones.jsonl")).expect("it exists");
    let last = records.lines().last().expect("it has records");
    let last: Value = serde_json::from_str(last).expect("it is valid");
    let details = &last["details"];
    for own in details["lines"].as_array().expect("a list") {
        let found = ["rising", "falling", "lost"].map(|name| own[name].as_u64().expect("a number"));
        let line = own["line"].as_u64().expect("a number");
        assert_eq!(
            lines.remove(&u32::try_from(line).expect("small")),
            Some(found)
        );
    }
    assert!(lines.is_empty());
    assert_eq!(
        (&details["bridge_lost"], &details["not_stored"]),
        (&bridge_lost.into(), &not_stored.into())
    );
}

#[test]
fn a_crash_leaves_every_whole_edge() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let directory = root.path().join(sample("edges", root.path()));
    let path = directory.join("sesion.toml");
    let metadata = fs::read_to_string(&path).expect("it exists");
    let metadata: Vec<_> = metadata
        .lines()
        .filter(|line| !line.starts_with("ended"))
        .collect();
    let metadata = metadata.join("\n").replace(r#""closed""#, r#""open""#);
    fs::write(&path, metadata + "\n").expect("it is written");
    let path = directory.join("transacciones.jsonl");
    let records = fs::read_to_string(&path).expect("it exists");
    let start = records.split_inclusive('\n').next().expect("it has one");
    fs::write(&path, start).expect("it is written");
    let path = directory.join("flancos-1.csv");
    let content = fs::read(&path).expect("it exists");
    fs::write(&path, &content[..content.len() - 9]).expect("it is written");

    Recorder::new(root.path()).expect("it repairs it");
    let left = fs::read(&path).expect("it is still there");
    assert!(content.starts_with(&left) && left.ends_with(b"\n"));
    assert_eq!(left.split(|byte| *byte == b'\n').count(), 1 + 9);
    let records = fs::read_to_string(directory.join("transacciones.jsonl")).expect("it exists");
    assert!(
        records.contains(r#""source":"flancos-1.csv","reason":"capture_cut""#),
        "{records}"
    );
}

#[test]
fn a_session_of_format_1_is_never_converted() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let id = sample("format-1", root.path());
    let path = root.path().join(&id).join("sesion.toml");
    let before = fs::read(&path).expect("it exists");
    let pack = |name: &str| {
        let path = root.path().join(name);
        let package = File::create(&path).expect("it is created");
        let recorder = Recorder::new(root.path()).expect("it works");
        let directory = recorder.finished(&id).expect("it is closed");
        let hash = export(&directory, &package).expect("it is exported").hash;
        let checked = package::verify(&path).expect("it is a package");
        assert_eq!(checked.problems, Vec::<String>::new());
        (path, hash)
    };
    let (_, first) = pack("first.tar.zst");
    let mut index = Index::new(root.path());
    index.find(&SessionFilter::default()).expect("it finds");
    index::metadata(root.path(), &id).expect("it is readable");
    let (path_of_second, second) = pack("second.tar.zst");
    assert_eq!(first, second);
    assert_eq!(fs::read(&path).expect("it exists"), before);

    let html = report::generate(&path_of_second, &report::Options::default());
    let html = html.expect("it is generated");
    for row in ["Computer", "API version", "Opened by", "Active flags"] {
        let row = format!("<th scope=\"row\">{row}</th><td>Not recorded</td>");
        assert!(html.contains(&row), "{row}\n{html}");
    }
}

#[tokio::test]
async fn the_session_says_with_what_it_was_recorded() {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.write("class/dmi/id", "product_name", "Example Laptop 1");
    sysfs.plug_mcp2221("1-2", None, 8);
    let (_service, _polkit) = serve_with_polkit(&bus, &sysfs, "", I2cBus::new().adapters()).await;
    let client = client(&bus).await;
    let id = client.open_session("Pump").await.expect("it opens").id;
    let name = "mcp2221-usb1-2/i2c";
    client.acquire(name).await.expect("it is free");
    client.i2c_scan(name).await.expect("it works");
    client.close_session().await.expect("it closes");
    let text = client.session_metadata(&id).await.expect("it is there");
    let metadata = parse_metadata(&text, "it").expect("it is valid");
    let computer = metadata.computer.expect("it is known");
    assert_eq!(computer.model.as_deref(), Some("Example Laptop 1"));
    assert!(computer.kernel.is_some() && computer.architecture.is_some());
    assert_eq!(metadata.flags["usb_bridges"], "on");
    assert_eq!(metadata.flags["can_listen"], "off");
    assert!(metadata.client.expect("it is known").contains("(PID "));
    assert_eq!(metadata.writes, Some(0));
    assert_eq!(metadata.bridges[0].serial.as_deref(), Some(""));
    assert_eq!(metadata.buses[0].id, name);
    assert_eq!(metadata.buses[0].settings["clock_hz"], 400_000);
    // The name of the computer is nobody's business.
    let host = rustix::system::uname()
        .nodename()
        .to_string_lossy()
        .into_owned();
    assert!(!text.contains(&format!("{host}\"")), "{text}");
    client
        .session_metadata("../x")
        .await
        .expect_err("no such session");
}
