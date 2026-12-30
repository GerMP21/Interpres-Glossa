// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The report for the client, from sessions as the daemon records them.
//!
//! `REPORTS=directory` keeps them, to see how they look.

use std::{
    fs::File,
    path::{Path, PathBuf},
};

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
fn a_port_that_does_not_count_errors_is_said() {
    for (state, said) in [("unavailable", true), ("available", false)] {
        let (root, mut recorder) = setup(state);
        let mut outcome = ok("");
        outcome.details = serde_json::json!({ "reception_errors": state });
        recorder
            .operation(request("modbus.monitor", None, ""), outcome)
            .expect("it records");
        let path = finish(&root, &mut recorder);
        let html = generate(&path, &options()).expect("it is generated");
        assert_eq!(
            html.contains("does not report reception errors"),
            said,
            "{state}"
        );
    }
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

/// A session of `tests/data`, exported.
fn sample(name: &str) -> (TempDir, PathBuf) {
    let samples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/data/sessions");
    let session = std::fs::read_dir(samples.join(name))
        .expect("it exists")
        .flatten()
        .next();
    let directory = session.expect("one session").path();
    let root = tempfile::tempdir().expect("a temporary directory");
    let package = root.path().join("package.tar.zst");
    export(&directory, &File::create(&package).expect("created")).expect("exported");
    (root, package)
}

#[test]
fn registers_of_the_network_are_shown_as_those_of_a_line() {
    let (_root, package) = sample("modbus-tcp");
    let html = generate(&package, &Options::default()).expect("it is made");
    for text in [
        "Modbus 255 · holding register 100",
        "2300",
        "65436",
        "holding register 200",
        "4660",
        "exception 2",
        "network/modbus/192.0.2.50:502",
    ] {
        assert!(html.contains(text), "missing: {text}");
    }
    // The one that was refused has no value.
    assert!(!html.contains("holding register 900"));
}

#[test]
fn radio_sensors_are_shown_with_their_limits() {
    let (_root, package) = sample("sensors");
    for (language, expected) in [
        (
            Language::English,
            [
                "433.92 MHz · 300 s · Fitipower FC0013 · complete · messages saved: 4 · of sensors \
                 that nobody chose: 7 · not of a sensor: 2",
                "Nexus-TH/92:1 · messages: 3 · temperature: first 21.2 °C, last 20.9 °C, lowest \
                 20.9 °C, highest 21.6 °C",
                "UNVERIFIED, since its messages have no check: 3",
                "A sensor that was not heard can be working",
            ],
        ),
        (
            Language::Spanish,
            [
                "completo · mensajes guardados: 4 · de sensores que nadie eligió: 7",
                "temperatura: primero 21.2 °C, último 20.9 °C, mínimo 20.9 °C, máximo 21.6 °C",
                "SIN VERIFICAR, porque sus mensajes no tienen comprobación: 3",
                "Un sensor que no se escuchó puede estar funcionando",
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
        // The one with a check is not marked.
        assert_eq!(
            html.matches("UNVERIFIED").count() + html.matches("SIN VERIFICAR").count(),
            1
        );
    }
}

#[test]
fn lora_nodes_are_shown_with_the_transmission_of_the_board() {
    let (_root, package) = sample("lora");
    for (language, expected) in [
        (
            Language::English,
            [
                "300 s · complete · messages saved: 4 · of nodes that nobody chose: 3 · other \
                 traffic of the mesh: 9 · sensores-lora-1.jsonl",
                "!11111111 · firmware 2.7.15 · region: ANZ · LONG_FAST, slot 20 · THE BOARD \
                 TRANSMITS BY ITSELF",
                "Roof (!a1b2c3d4) · messages: 3 · temperature: first 21.2 °C, last 20.9 °C, \
                 lowest 20.9 °C, highest 21.6 °C",
                "highest 350 mA · repeated by other nodes: 1",
                "A node that was not heard can be working",
            ],
        ),
        (
            Language::Spanish,
            [
                "300 s · completo · mensajes guardados: 4 · de nodos que nadie eligió: 3",
                "LA PLACA TRANSMITE POR SU CUENTA, como parte de su malla. Interpres no se lo \
                 pidió",
                "Roof (!a1b2c3d4) · mensajes: 3 · temperatura: primero 21.2 °C",
                "repetidos por otros nodos: 1",
                "Un nodo que no se escuchó puede estar funcionando",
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
    }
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

#[test]
fn bytes_that_are_not_of_the_chosen_chip_are_said() {
    let (root, mut recorder) = setup("Another chip");
    let mut chosen = request("i2c.chip", Some(0x68), "");
    chosen.parameters = json!({ "chip": "ds3231", "settings": {} });
    recorder.operation(chosen, ok("")).expect("it is recorded");
    let read = request("i2c.read", Some(0x68), "00");
    let bytes = "ff".repeat(19);
    recorder
        .operation(read, ok(&bytes))
        .expect("it is recorded");
    let package = finish(&root, &mut recorder);
    let html = generate(&package, &Options::default()).expect("it is made");
    assert!(html.contains("no value: the bytes are damaged, or are not of this chip"));
    assert!(html.contains("#2") && !html.contains("Date and time"));
}

/// The chips have no identifier, so the report knows them only if somebody said it.
#[test]
fn chosen_chips_are_shown_with_what_is_not_certain() {
    let (_root, package) = sample("chips");
    let html = |language| {
        let options = Options {
            language,
            ..Options::default()
        };
        generate(&package, &options).expect("it is made")
    };
    let english = html(Language::English);
    keep("chips", &english);
    for text in [
        "INA219 · Current",
        "100.00 mA",
        "Shunt resistor 0.1 Ω",
        "because it has no identifier",
        "ADS1115 · Voltage",
        "4.0959 V",
        "use a wider range",
        "SHT31 · Humidity",
        "DS3231 · Date and time",
        "2026-12-26 22:10:05",
        "The clock stopped at some moment",
    ] {
        assert!(english.contains(text), "{text}");
    }
    // They were read twice, and the first time nobody had said which chip it is.
    assert_eq!(english.matches("INA219 · Current").count(), 1);
    let spanish = html(Language::Spanish);
    keep("chips-es", &spanish);
    for text in [
        "INA219 · Corriente",
        "Resistencia shunt 0.1 Ω",
        "no tiene identificador",
        "usá un rango mayor",
        "El reloj se detuvo en algún momento",
    ] {
        assert!(spanish.contains(text), "{text}");
    }
    assert!(!spanish.contains("because it has"));
}

#[test]
fn loops_are_calculated_again_and_corrections_are_visible() {
    let (_root, package) = sample("loops");
    let html = |language| {
        let options = Options {
            language,
            ..Options::default()
        };
        generate(&package, &options).expect("it is made")
    };
    let english = html(Language::English);
    keep("loops", &english);
    for text in [
        "<h3>Tank pressure</h3>",
        "4 mA = 0 bar, 20 mA = 10 bar",
        // 1.2 V over the corrected 96 Ω are 12.5 mA.
        "12.50 ± 0.15 mA · 5.31 ± 0.10 bar",
        "The technician corrected what was declared",
        "100 Ω ± 1 % (#1) → 96 Ω ± 1 % (#6)",
        "failed, without a value: 1",
        "Possible fault signal",
        "The sensor may be signalling a fault",
        "<h3>Loop of 4 to 20 mA</h3>",
        "mcp2221-0001/i2c 0x48:1",
        "8.00 mA · 25.0 %",
        "The uncertainty is not known",
        "was not compared with an instrument",
        // The voltages are the same as always.
        "ADC 0",
        "1.200 V",
    ] {
        assert!(english.contains(text), "missing: {text}");
    }
    let spanish = html(Language::Spanish);
    keep("loops-es", &spanish);
    for text in [
        "<h3>Lazo de 4 a 20 mA</h3>",
        "El técnico corrigió lo que se había declarado",
        "Posible señal de falla",
        "No se conoce la incertidumbre",
    ] {
        assert!(spanish.contains(text), "missing: {text}");
    }
    assert!(!spanish.contains("Possible fault"));
}

#[test]
fn temperatures_are_shown_and_a_doubtful_one_is_said() {
    let (root, mut recorder) = setup("Cold room");
    let number = "28-0403020164ff";
    for (celsius, doubtful) in [(-10.125, false), (85.0, true)] {
        let mut measure = request("onewire.measure", None, "5528ff6401020304b244");
        measure.bus = "pico-e660/onewire".into();
        measure.voltage_mv = Some(3300);
        measure.parameters = json!({ "number": number });
        let intent = recorder.intent(measure).expect("it records");
        let details = json!({
            "celsius": celsius,
            "resolution_bits": 12,
            "may_be_initial": doubtful,
        });
        let outcome = Outcome {
            details,
            ..ok("5eff4b467fff0c106a")
        };
        recorder.result(intent, outcome).expect("it records");
    }
    let path = finish(&root, &mut recorder);
    for (language, doubt) in [
        (
            Language::English,
            "also has this value when it did not measure",
        ),
        (
            Language::Spanish,
            "también tiene este valor cuando no midió",
        ),
    ] {
        let options = Options {
            language,
            ..options()
        };
        let html = generate(&path, &options).expect("it is generated");
        keep(&format!("temperatures-{language:?}"), &html);
        assert!(html.contains(&format!("DS18B20 {number}")), "{html}");
        assert!(html.contains("-10.1250 °C</td>"), "{html}");
        assert_eq!(html.matches("85.0000 °C (").count(), 1, "{html}");
        assert_eq!(html.matches(doubt).count(), 1, "{html}");
    }
}

#[test]
fn edges_are_shown_with_what_was_lost_and_without_any_frequency() {
    let (_root, package) = sample("edges");
    for (language, expected) in [
        (
            Language::English,
            [
                "line 7: 3 rising, 2 falling, 20 LOST BY LINUX · line 12: 1 rising, 1 falling",
                "LOST BY THE BRIDGE: 2 times, and how many edges is not known",
                "LOST BY THE DISK: 3",
                "the last ones may be missing without notice",
                "the bridge had no room for some edges",
            ],
        ),
        (
            Language::Spanish,
            [
                "línea 7: 3 de subida, 2 de bajada, 20 PERDIDOS POR LINUX",
                "PERDIDOS POR EL PUENTE: 2 veces, y no se sabe cuántos flancos",
                "PERDIDOS POR EL DISCO: 3",
                "los últimos pueden faltar sin aviso",
                "el puente no tuvo lugar para algunos flancos",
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
        assert!(!html.contains(" Hz") && !html.contains("kHz"));
    }
}

#[test]
fn signals_are_requested_and_announced_but_never_measured() {
    let (root, mut recorder) = setup("Servo");
    let mut set = request("pwm.set", None, "");
    set.bus = "pico-e660/pwm".into();
    set.voltage_mv = Some(3300);
    set.parameters = json!({
        "channel": 0, "period_ns": 20_000_000, "pulse_ns": 1_500_000,
        "real_period_ns": 19_999_960, "real_pulse_ns": 1_499_780,
    });
    let intent = recorder.intent(set).expect("it records");
    let outcome = Outcome {
        details: json!({ "channel": 0, "period_ns": 19_999_960, "pulse_ns": 1_499_780 }),
        ..ok("")
    };
    recorder.result(intent, outcome).expect("it records");
    let path = finish(&root, &mut recorder);
    for (language, asked, answered) in [
        (
            Language::English,
            "channel 0 · requested 1.5 ms every 20 ms (50 Hz, 7.5 %)",
            "Announced by the driver: 1.49978 ms every 19.99996 ms",
        ),
        (
            Language::Spanish,
            "canal 0 · pedido: 1.5 ms cada 20 ms (50 Hz, 7.5 %)",
            "Anunciado por el controlador: 1.49978 ms cada 19.99996 ms",
        ),
    ] {
        let options = Options {
            language,
            ..options()
        };
        let html = generate(&path, &options).expect("it is generated");
        keep(&format!("signals-{language:?}"), &html);
        // In the summary and in the list.
        assert_eq!(html.matches(asked).count(), 2, "{html}");
        assert_eq!(html.matches(answered).count(), 2, "{html}");
        for wrong in ["Measured: ", "easured by", "edido por"] {
            assert!(!html.contains(wrong), "{html}");
        }
    }
}
