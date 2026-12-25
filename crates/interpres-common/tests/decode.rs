// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Decodes captures with known messages. The ones of `tests/data/captures` are drawn
//! here: `UPDATE_CAPTURES=1` writes them again.

use std::{fmt::Write as _, fs::File, path::Path, process::Command};

use interpres_common::{
    capture::{Capture, Description, Writer},
    decode::{Decoded, Settings, decode},
};
use interpres_decoders::logic::{Problem, What};
use interpres_testing::Signals;

const MHZ: u64 = 1_000_000;
const CHANNELS: [&str; 4] = ["D0", "D1", "D2", "D3"];

/// The identity of a BME280, and a device that does not answer.
fn i2c() -> Signals {
    let mut signals = Signals::new(0b11, 50);
    signals.i2c_start(20);
    for byte in [0xec, 0xd0] {
        signals.i2c_byte(byte, true, 20);
    }
    signals.i2c_start(20);
    signals.i2c_byte(0xed, true, 20);
    signals.i2c_byte(0x60, false, 20);
    signals.i2c_stop(20);
    signals.wait(100);
    signals.i2c_start(20);
    signals.i2c_byte(0x84, false, 20);
    signals.i2c_stop(20);
    signals
}

/// The identity of a flash memory.
fn spi() -> Signals {
    let mut signals = Signals::new(0b1000, 50);
    signals.spi(&[(0x9f, 0xff), (0, 0xef), (0, 0x40), (0, 0x18)], 10);
    signals
}

fn uart() -> Signals {
    let mut signals = Signals::new(1, 2000);
    signals.uart(b"boot ok\r\n", 100);
    signals.wait(500);
    signals
}

fn write(path: &Path, rate_hz: u64, names: &[&str], samples: &[u8]) {
    let names = names.iter().map(|name| (*name).into());
    let description = Description {
        rate_hz,
        unit: 1,
        channels: names.enumerate().collect(),
    };
    let file = File::create(path).expect("it is created");
    let mut writer = Writer::new(file, &description).expect("it is written");
    writer.add(samples).expect("it is written");
    writer.finish().expect("it is written");
}

fn open(path: &Path) -> Capture {
    Capture::open(File::open(path).expect("it exists")).expect("it is valid")
}

/// Decodes samples through a file, which must not change.
fn through_file(rate_hz: u64, samples: &[u8], settings: &Settings) -> Decoded {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let path = directory.path().join("x.sr");
    write(&path, rate_hz, &CHANNELS, samples);
    let before = std::fs::read(&path).expect("it exists");
    let decoded = decode(&mut open(&path), settings).expect("it is valid");
    let again = decode(&mut open(&path), settings).expect("it is valid");
    assert_eq!(decoded, again);
    assert!(before == std::fs::read(&path).expect("it exists"));
    decoded
}

fn i2c_settings(scl: &str, sda: &str) -> Settings {
    Settings::I2c {
        scl: scl.into(),
        sda: sda.into(),
    }
}

fn spi_settings() -> Settings {
    Settings::Spi {
        clock: "D0".into(),
        mosi: Some("D1".into()),
        miso: Some("D2".into()),
        cs: Some("D3".into()),
        cs_high: false,
        mode: 0,
        bits: 8,
        lowest_first: false,
    }
}

fn uart_settings(line: &str, baud: u32) -> Settings {
    Settings::Uart {
        line: line.into(),
        baud,
        bits: 8,
        parity: "none",
        stop_bits: 1,
        inverted: false,
    }
}

fn values(decoded: &Decoded) -> Vec<u16> {
    let annotations = decoded.annotations.iter();
    let value = |what| match what {
        What::Data { value } => Some(value),
        _ => None,
    };
    annotations.filter_map(|a| value(a.what)).collect()
}

#[test]
fn the_captures_of_the_repository_are_the_ones_of_the_tests() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/data/captures");
    for (name, rate, names, signals) in [
        ("i2c.sr", 2 * MHZ, &["SCL", "SDA"][..], i2c()),
        ("spi.sr", 10 * MHZ, &["CLK", "MOSI", "MISO", "CS"], spi()),
        ("uart.sr", 960_000, &["TX"], uart()),
    ] {
        let path = root.join(name);
        if std::env::var_os("UPDATE_CAPTURES").is_some() {
            std::fs::create_dir_all(&root).expect("it is created");
            write(&path, rate, names, &signals.samples);
        }
        let mut capture = open(&path);
        assert_eq!(capture.description().rate_hz, rate);
        let mut data = Vec::<u8>::new();
        let read = capture.read(|piece| {
            data.extend(piece);
            true
        });
        read.expect("it is not damaged");
        assert!(data == signals.samples, "{name}: use UPDATE_CAPTURES=1");
    }
}

#[test]
fn known_messages_are_found() {
    let decoded = through_file(2 * MHZ, &i2c().samples, &i2c_settings("D0", "D1"));
    assert!(decoded.warnings.is_empty(), "{decoded:?}");
    let read = What::Address {
        address: 0x76,
        ten_bits: false,
        read: true,
    };
    assert!(decoded.annotations.iter().any(|a| a.what == read));
    assert_eq!(values(&decoded), [0xd0, 0x60]);
    let mut problems = decoded.annotations.iter().filter(|a| a.problem.is_some());
    let missing = problems.next().expect("nobody has 0x42");
    assert_eq!(missing.problem, Some(Problem::NotAcknowledged));
    // The high half of the ninth cycle.
    assert_eq!(missing.end - missing.start, 9);
    assert_eq!(problems.next(), None);

    let decoded = through_file(10 * MHZ, &spi().samples, &spi_settings());
    let (mosi, miso) = (Some(0), Some(0x18));
    let last = decoded.annotations.last().expect("there are 4").what;
    assert_eq!(last, What::Transfer { mosi, miso });
    assert_eq!(decoded.annotations.len(), 4);

    let decoded = through_file(960_000, &uart().samples, &uart_settings("D0", 9600));
    let text: Vec<_> = b"boot ok\r\n".iter().map(|b| u16::from(*b)).collect();
    assert_eq!(values(&decoded), text);
}

#[test]
fn too_few_samples_are_not_reliable() {
    // A clock of half the rate.
    let mut signals = Signals::new(0b1000, 50);
    signals.spi(&[(0x9f, 0xff), (0, 0xef)], 2);
    let decoded = through_file(10 * MHZ, &signals.samples, &spi_settings());
    let warning = &decoded.warnings[0];
    assert!(warning.contains("only 2 samples"), "{warning}");
    let mut signals = Signals::new(1, 50);
    signals.uart(b"x", 3);
    let decoded = through_file(3000, &signals.samples, &uart_settings("D0", 1000));
    assert!(decoded.warnings[0].starts_with("NOT RELIABLE"));
}

#[test]
fn settings_that_do_not_fit_are_rejected() {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let path = directory.path().join("x.sr");
    write(&path, MHZ, &["A", "B", "B"], &[0; 10]);
    for (settings, reason) in [
        (i2c_settings("A", "C"), "The capture has A, B, B"),
        (i2c_settings("A", "B"), "several channels"),
        (i2c_settings("A", "A"), "twice"),
        (uart_settings("A", 2_000_000), "cannot be read"),
    ] {
        let error = decode(&mut open(&path), &settings).expect_err("it does not fit");
        assert!(error.to_string().contains(reason), "{error}");
    }
}

/// A result in the words of `sigrok-cli`, without what only one of them says.
fn words(decoded: &Decoded) -> String {
    let mut text = String::new();
    for annotation in &decoded.annotations {
        // Writing to a `String` cannot fail.
        let _ = match annotation.what {
            What::Start => writeln!(text, "i2c-1: Start"),
            What::Restart => writeln!(text, "i2c-1: Start repeat"),
            What::Stop => writeln!(text, "i2c-1: Stop"),
            What::Ack => writeln!(text, "i2c-1: ACK"),
            What::Nack => writeln!(text, "i2c-1: NACK"),
            What::Address { address, read, .. } => {
                let way = if read { "read" } else { "write" };
                writeln!(text, "i2c-1: Address {way}: {address:02X}")
            }
            What::Data { value } => writeln!(text, "{value:02X}"),
            What::Transfer { mosi, miso } => {
                let (mosi, miso) = (mosi.unwrap_or_default(), miso.unwrap_or_default());
                writeln!(text, "spi-1: {miso:02X}\nspi-1: {mosi:02X}")
            }
            _ => Ok(()),
        };
    }
    text
}

/// A second opinion. `sigrok-cli` is another program, and nothing of its code is here.
#[test]
#[ignore = "needs sigrok-cli, which the test container has"]
fn sigrok_finds_the_same() {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let path = directory.path().join("x.sr");
    let i2c_classes = "i2c=start:repeat-start:stop:ack:nack:address-read:address-write:\
        data-read:data-write";
    let mut stretched = i2c();
    // The clock stays low for a long time in the middle of a byte.
    let low = (400..)
        .find(|at| stretched.samples[*at] & 1 == 0)
        .expect("it is low");
    let level = stretched.samples[low];
    stretched.samples.splice(low..low, vec![level; 700]);
    // The capture ends in the middle of a byte.
    let mut cut = i2c();
    cut.samples.truncate(cut.samples.len() - 150);
    for (name, signals, rate, settings, decoder, classes) in [
        (
            "i2c",
            i2c(),
            2 * MHZ,
            i2c_settings("D0", "D1"),
            "i2c:scl=D0:sda=D1",
            i2c_classes,
        ),
        (
            "stretched",
            stretched,
            2 * MHZ,
            i2c_settings("D0", "D1"),
            "i2c:scl=D0:sda=D1",
            i2c_classes,
        ),
        (
            "cut",
            cut,
            2 * MHZ,
            i2c_settings("D0", "D1"),
            "i2c:scl=D0:sda=D1",
            i2c_classes,
        ),
        (
            "spi",
            spi(),
            10 * MHZ,
            spi_settings(),
            "spi:clk=D0:mosi=D1:miso=D2:cs=D3",
            "spi=miso-data:mosi-data",
        ),
        (
            "uart",
            uart(),
            960_000,
            uart_settings("D0", 9600),
            "uart:rx=D0:baudrate=9600:format=hex",
            "uart=rx-data",
        ),
    ] {
        write(&path, rate, &CHANNELS, &signals.samples);
        let output = Command::new("/usr/bin/sigrok-cli")
            .arg("-i")
            .arg(&path)
            .args(["-P", decoder, "-A", classes])
            .output()
            .expect("it is installed");
        assert!(output.status.success(), "{output:?}");
        // Data has a longer text in I2C, and only its value matters.
        let said = String::from_utf8(output.stdout).expect("it is text");
        let said = said
            .replace("i2c-1: Data read: ", "")
            .replace("i2c-1: Data write: ", "");
        let said = said.replace("uart-1: ", "");
        // It says the direction twice.
        let said = said
            .replace("i2c-1: Write\n", "")
            .replace("i2c-1: Read\n", "");
        let decoded = decode(&mut open(&path), &settings).expect("it is valid");
        assert_eq!(words(&decoded), said, "{name}");
    }
}
