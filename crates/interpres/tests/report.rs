// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The report for the client, from sessions as the daemon records them.
//!
//! `REPORTS=directory` keeps them, to see how they look.

use std::{fs::File, path::PathBuf};

use interpres::sessions::{Recorder, export::export};
use interpres_client::RS485_MV;
use interpres_common::{
    package,
    report::{Language, Options, Section, generate},
    session::{ErrorRecord, Outcome, Request, Status},
};
use interpres_decoders::modbus::crc;
use serde_json::{Value, json};
use tempfile::TempDir;

const BUS: &str = "mcp2221-0001/i2c";

fn setup(name: &str) -> (TempDir, Recorder) {
    let root = tempfile::tempdir().expect("a temporary directory");
    let mut recorder = Recorder::new(root.path().join("sessions")).expect("it works");
    recorder.open(name, "test").expect("it opens");
    (root, recorder)
}

fn finish(root: &TempDir, recorder: &mut Recorder) -> PathBuf {
    let session = recorder.close().expect("it closes").expect("it was open");
    let directory = recorder.finished(&session.id).expect("it is closed");
    let path = root.path().join("package.tar.zst");
    export(&directory, &File::create(&path).expect("created")).expect("exported");
    path
}

fn request(operation: &str, address: Option<u16>, written: &str) -> Request {
    Request {
        client: "test".into(),
        bus: BUS.into(),
        bridge: "mcp2221-0001".into(),
        operation: operation.into(),
        address,
        written: written.into(),
        ..Request::default()
    }
}

fn ok(read: &str) -> Outcome {
    Outcome {
        result: Status::Ok,
        read: read.into(),
        details: Value::Null,
        error: None,
        duration_us: Some(100),
    }
}

fn hex(bytes: &[u8]) -> String {
    interpres_common::session::hex(bytes)
}

/// Reads a BME280 with the example of its datasheet: records `first` to `first + 3`.
fn read_chip(recorder: &mut Recorder) {
    for (register, bytes) in [
        ("d0", "60"),
        ("88", "706b436718fc7d8e43d6d00b270b8c00f9ff8c3cf8c67017004b"),
        ("e1", "7201001329031e"),
        ("f7", "655ac07eed006d60"),
    ] {
        let request = request("i2c.read", Some(0x76), register);
        recorder.operation(request, ok(bytes)).expect("it records");
    }
}

fn keep(name: &str, html: &str) {
    if let Some(directory) = std::env::var_os("REPORTS") {
        let path = PathBuf::from(directory).join(format!("{name}.html"));
        std::fs::write(path, html).expect("it is written");
    }
}

/// Everything at once: values, a refusal, a write, a write without a result, a
/// loss, serial text and Modbus.
fn whole() -> (TempDir, PathBuf) {
    let (root, mut recorder) = setup("Pump of client A");
    read_chip(&mut recorder);
    let level = Outcome {
        details: json!({ "line": 2, "high": true }),
        ..ok("")
    };
    let mut line = request("gpio.get", None, "");
    line.parameters = json!({ "line": 2 });
    recorder.operation(line, level).expect("it records");
    let mut write = request("i2c.write", Some(0x50), "00ff");
    write.voltage_mv = Some(3300);
    let intent = recorder.intent(write.clone()).expect("it records");
    recorder.result(intent, ok("")).expect("it records");
    let intent = recorder.intent(write).expect("it records");
    let unknown = Outcome {
        result: Status::Unknown,
        ..ok("")
    };
    recorder.result(intent, unknown).expect("it records");
    let error = ErrorRecord {
        code: "no_response".into(),
        message: "No response observed".into(),
        errno: Some(6),
    };
    let failed = Outcome {
        result: Status::Error,
        error: Some(error),
        ..ok("")
    };
    let missing = request("i2c.read", Some(0x42), "00");
    recorder.operation(missing, failed).expect("it records");
    recorder
        .loss(Some("mcp2221-0001"), "disk_too_slow", Some(9))
        .expect("it records");
    recorder
        .overcurrent("1-2", 1, &["mcp2221-0001".into()])
        .expect("it records");
    let monitor = Request {
        bus: "ftdi-1/uart0".into(),
        bridge: "ftdi-1".into(),
        parameters: json!({ "baud": 9600, "format": "8N1" }),
        ..request("uart.monitor", None, "")
    };
    recorder.operation(monitor, ok("")).expect("it records");
    recorder
        .data(
            "ftdi-1/uart0",
            1_766_492_994_000_000_000,
            b"boot ok\r\nready\xff",
        )
        .expect("it records");
    let answer = [1, 3, 4, 0x08, 0xfc, 0xff, 0x9c];
    let answer = [&answer[..], &crc(&answer)].concat();
    let modbus = Request {
        bus: "ftdi-1/uart0".into(),
        bridge: "ftdi-1".into(),
        voltage_mv: Some(RS485_MV),
        parameters: json!({ "function": 3, "start": 100, "count": 2 }),
        ..request("modbus.read", Some(1), "010300640002")
    };
    let intent = recorder.intent(modbus.clone()).expect("it records");
    recorder
        .result(intent, ok(&hex(&answer)))
        .expect("it records");
    let copy = Request {
        bus: "ch341a-1/spi".into(),
        bridge: "ch341a-1".into(),
        parameters: json!({ "file": "memoria-1.bin" }),
        ..request("flash.dump", None, "")
    };
    let details = json!({
        "complete": true, "comparison": "different", "valid_bytes": 65536, "sha256": "ab12",
    });
    let outcome = Outcome { details, ..ok("") };
    recorder.operation(copy, outcome).expect("it records");
    let capture = Request {
        bus: "fx2-1/logic".into(),
        bridge: "fx2-1".into(),
        parameters: json!({
            "file": "captura-1.sr", "rate_hz": 1, "samples": 9, "channels": ["D0"],
        }),
        ..request("logic.capture", None, "")
    };
    let details = json!({ "complete": false, "samples": 5, "sha256": "cd34" });
    let outcome = Outcome { details, ..ok("") };
    recorder.operation(capture, outcome).expect("it records");
    let traffic = Request {
        bus: "bluetooth-hci0/ble".into(),
        bridge: "bluetooth-hci0".into(),
        parameters: json!({
            "file": "trafico-1.btsnoop", "device": "C4:11:22:33:44:55", "seconds": 60,
        }),
        ..request("ble.capture", None, "")
    };
    let details = json!({ "packets": 12, "lost": 1, "sha256": "ef56" });
    let outcome = Outcome { details, ..ok("") };
    recorder.operation(traffic, outcome).expect("it records");
    // A corrupt answer gives no value.
    let mut corrupt = answer;
    corrupt[3] ^= 1;
    recorder
        .operation(modbus, ok(&hex(&corrupt)))
        .expect("it records");
    let path = finish(&root, &mut recorder);
    (root, path)
}

fn options() -> Options {
    Options {
        technician: "Ana Pérez".into(),
        client: "Client A".into(),
        equipment: "Pump 2".into(),
        comments: "The temperature is normal (#4). See #999.".into(),
        ..Options::default()
    }
}

#[test]
fn every_value_leads_to_its_record() {
    let (_root, path) = whole();
    let html = generate(&path, &options()).expect("it is generated");
    keep("whole", &html);
    for text in [
        "<td>BME280 · Temperature</td><td class=\"number\">25.08 °C</td>",
        "<a href=\"#r4\">#4</a>",
        "<tr id=\"r4\"><td class=\"key\">#4</td>",
        "<td>GPIO 2</td><td class=\"number\">1</td>",
        "<th scope=\"row\">Opened by</th><td>test</td>",
        "<th scope=\"row\">Computer</th><td>Not recorded</td>",
        "<td>Modbus 1 · holding register 100</td><td class=\"number\">2300 (raw)</td>",
        "<th scope=\"row\">Failed</th><td>1</td>",
        "<th scope=\"row\">Result unknown</th><td>1</td>",
        "Data is missing: the disk was too slow",
        "The computer reported too much current in its USB port 1-2",
        "May be affected: mcp2221-0001",
        "No response observed",
        "3.3\u{a0}V",
        "<th scope=\"row\">Writes</th><td>2</td>",
        "Read requests sent</th><td>3</td>",
        "<a href=\"#r2\">#2</a> <a href=\"#r3\">#3</a> <a href=\"#r4\">#4</a>",
        "baud = 9600, format = 8N1",
        "memoria-1.bin · UNRELIABLE, two readings were different · 65536 bytes · SHA-256 ab12",
        "captura-1.sr · INCOMPLETE · 5 samples · SHA-256 cd34",
        "trafico-1.btsnoop · C4:11:22:33:44:55 · 12 packets · 1 lost · SHA-256 ef56",
        "boot ok\nready\\xff",
        "Written by Ana Pérez. It is an opinion of that person",
        "See #999.",
    ] {
        assert!(html.contains(text), "{text}\n{html}");
    }
    assert_eq!(
        html.matches("register 100<").count(),
        1,
        "nothing from the corrupt one"
    );
    let hash = package::verify(&path).expect("it is a package").hash;
    assert!(html.contains(&hash));
    // Every link has a destination here.
    for link in html.split("href=\"#").skip(1) {
        let id = link.split('"').next().expect("it ends");
        assert!(html.contains(&format!("id=\"{id}\"")), "{id}");
    }
}

#[test]
fn a_clean_session_says_only_what_was_seen() {
    let (root, mut recorder) = setup("");
    read_chip(&mut recorder);
    let path = finish(&root, &mut recorder);
    let html = generate(&path, &Options::default()).expect("it is generated");
    keep("clean", &html);
    assert!(html.contains("No operation failed and no loss was recorded."));
    assert!(html.contains("Nothing was written to the equipment."));
    assert!(!html.contains("Comments of the technician"));
}

#[test]
fn hostile_data_stays_text() {
    let attack = "<script>alert(1)</script><img src=x onerror=alert(1)>\"'&\u{202e}\u{0}\x1b";
    let (root, mut recorder) = setup(attack);
    recorder
        .data("x/uart0", 0, format!("{attack}\u{7f}").as_bytes())
        .expect("it records");
    recorder
        .data("x/uart0", 0, &[0xff, 0xfe, 0xc3])
        .expect("ok");
    let hostile = Request {
        bus: attack.into(),
        bridge: attack.into(),
        client: attack.into(),
        parameters: json!({ attack: attack }),
        ..request(&format!("{attack}.monitor"), None, "zz<b>")
    };
    let failed = Outcome {
        result: Status::Error,
        error: Some(ErrorRecord {
            code: attack.into(),
            message: attack.into(),
            errno: None,
        }),
        ..ok("<script>")
    };
    recorder.operation(hostile, failed).expect("it records");
    recorder
        .loss(Some(attack), attack, None)
        .expect("it records");
    let session = recorder.current().expect("it is open").to_owned();
    recorder.annotate(&session, attack, attack).expect("stored");
    let path = finish(&root, &mut recorder);
    let options = Options {
        technician: attack.into(),
        client: attack.into(),
        equipment: attack.into(),
        comments: format!("{attack} #1 #<b> #99999999999999999999999"),
        ..Options::default()
    };
    let html = generate(&path, &options).expect("it is generated");
    keep("hostile", &html);
    let lower = html.to_lowercase();
    for forbidden in [
        "<script", "<img", "<b>#", "\u{202e}", "\u{0}", "\u{1b}", "\u{7f}",
    ] {
        assert!(!lower.contains(forbidden), "{forbidden:?}");
    }
    assert!(html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
    assert!(html.contains("\\xff\\xfe\\xc3"));
}

#[test]
fn it_needs_nothing_else() {
    let (_root, path) = whole();
    let html = generate(&path, &options()).expect("it is generated");
    for outside in [
        "http://", "https://", "url(", "@import", "src=", "<link", "<script",
    ] {
        assert!(!html.contains(outside), "{outside}");
    }
    assert!(html.contains("default-src 'none'"));
}

#[test]
fn what_is_left_out_is_said_and_failures_always_stay() {
    let (_root, path) = whole();
    let options = Options {
        language: Language::Spanish,
        excluded: Section::ALL.into_iter().collect(),
        ..options()
    };
    let html = generate(&path, &options).expect("it is generated");
    keep("excluded-es", &html);
    let text = "El técnico dejó afuera estas partes: Configuración, Valores medidos, Texto \
                recibido, Escrituras, Registros.";
    assert!(html.contains(text), "{html}");
    for left_out in ["boot ok", "25.08", "baud = 9600", "href="] {
        assert!(!html.contains(left_out), "{left_out}");
    }
    assert!(html.contains("Faltan datos: el disco fue demasiado lento"));
    assert!(html.contains("<th scope=\"row\">Con falla</th><td>1</td>"));
    let html = generate(
        &path,
        &Options {
            excluded: Default::default(),
            ..options
        },
    );
    let html = html.expect("it is generated");
    keep("whole-es", &html);
    assert!(html.contains("BME280 · Temperatura"));
}

#[test]
fn an_altered_package_gives_no_report() {
    let (root, path) = whole();
    let mut bytes = std::fs::read(&path).expect("it exists");
    let middle = bytes.len() / 2;
    bytes[middle] ^= 1;
    let altered = root.path().join("altered.tar.zst");
    std::fs::write(&altered, bytes).expect("it is written");
    assert!(generate(&altered, &Options::default()).is_err());
}

#[test]
fn a_spectrum_is_shown_with_its_limits() {
    let samples = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/data/sessions/spectrum"
    );
    let session = std::fs::read_dir(samples)
        .expect("it exists")
        .flatten()
        .next();
    let directory = session.expect("one session").path();
    let root = tempfile::tempdir().expect("a temporary directory");
    let package = root.path().join("package.tar.zst");
    export(&directory, &File::create(&package).expect("created")).expect("exported");
    for (language, expected) in [
        (
            Language::English,
            [
                "432.5 MHz – 434.5 MHz · gain 19.7 dB · Fitipower FC0013 · complete · 5 sweeps",
                "433.875 MHz (10.2 dB) · 433.5 MHz (-5.0 dB, the receiver itself can have",
                "relative decibels that nothing calibrated",
                "a short or weak signal can be missing",
            ],
        ),
        (
            Language::Spanish,
            [
                "ganancia 19.7 dB · Fitipower FC0013 · completo · 5 barridos",
                "433.875 MHz (10.2 dB) · 433.5 MHz (-5.0 dB, la pudo producir el propio receptor)",
                "decibeles relativos que nada calibró",
                "puede faltar una señal corta",
            ],
        ),
    ] {
        let options = Options {
            language,
            ..Options::default()
        };
        let html = generate(&package, &options).expect("it is made");
        for text in expected {
            assert!(html.contains(text), "missing: {text}");
        }
        assert!(!html.contains("dBm"));
    }
}
