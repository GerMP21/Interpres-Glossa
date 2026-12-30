// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: GPL-3.0-only

//! The whole program with a fake board at the other side of a pseudoterminal.

use std::{
    fs::{File, OpenOptions},
    io::{BufRead, BufReader, Read, Write},
    process::{Child, ChildStdout, Command, Stdio},
    thread::sleep,
    time::{Duration, Instant},
};

use interpres_lora_reader::frames::frame;
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt},
    termios::{OptionalActions, tcgetattr, tcsetattr},
};
use serde_json::{Value, json};

const LIMIT: Duration = Duration::from_secs(10);

// How to write each type, only for these tests.
fn number(field: u8, mut value: u64) -> Vec<u8> {
    let mut bytes = key(field, 0);
    while value > 0x7f {
        bytes.push(value as u8 | 0x80);
        value >>= 7;
    }
    bytes.push(value as u8);
    bytes
}

fn key(field: u8, kind: u8) -> Vec<u8> {
    if field < 16 {
        vec![field << 3 | kind]
    } else {
        vec![(field << 3 | kind) | 0x80, field >> 4]
    }
}

fn fixed(field: u8, value: u32) -> Vec<u8> {
    [key(field, 5), value.to_le_bytes().to_vec()].concat()
}

fn float(field: u8, value: f32) -> Vec<u8> {
    fixed(field, value.to_bits())
}

fn bytes(field: u8, content: impl AsRef<[u8]>) -> Vec<u8> {
    let content = content.as_ref();
    let length = number(1, content.len() as u64);
    [&key(field, 2), &length[1..], content].concat()
}

struct Fake {
    board: File,
    program: Child,
    lines: BufReader<ChildStdout>,
}

impl Fake {
    fn start() -> Self {
        let flags = OpenptFlags::RDWR | OpenptFlags::NOCTTY | OpenptFlags::CLOEXEC;
        let board = openpt(flags).expect("a pseudoterminal");
        grantpt(&board).expect("it is ours");
        unlockpt(&board).expect("it is unlocked");
        let path = ptsname(&board, Vec::new()).expect("it has a name");
        let path = path.into_string().expect("it is text");
        let port = OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
            .expect("it opens");
        let mut modes = tcgetattr(&port).expect("it is a terminal");
        modes.make_raw();
        tcsetattr(&port, OptionalActions::Now, &modes).expect("it changes");
        let mut program = Command::new(env!("CARGO_BIN_EXE_interpres-lora-reader"))
            .env_clear()
            .stdin(Stdio::from(port))
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("it starts");
        let lines = BufReader::new(program.stdout.take().expect("it has an output"));
        Self {
            board: board.into(),
            program,
            lines,
        }
    }

    /// Reads an order for the state, and returns its number.
    fn asked(&mut self) -> u64 {
        let mut header = [0; 4];
        self.board.read_exact(&mut header).expect("an order");
        assert_eq!(header[..3], [0x94, 0xc3, 0]);
        let mut content = vec![0; header[3].into()];
        self.board.read_exact(&mut content).expect("an order");
        assert_eq!(content[0], 0x18);
        let parts = content[1..].iter().rev();
        parts.fold(0, |all, part| all << 7 | u64::from(part & 0x7f))
    }

    fn say(&mut self, content: impl AsRef<[u8]>) {
        self.board
            .write_all(&frame(content.as_ref()))
            .expect("it is sent");
    }

    fn line(&mut self) -> Value {
        let mut line = String::new();
        self.lines.read_line(&mut line).expect("a line");
        serde_json::from_str(&line).expect("it is JSON")
    }

    /// Whether the program sent something more.
    fn is_silent(&self) -> bool {
        let wait = Timespec {
            tv_sec: 0,
            tv_nsec: 200_000_000,
        };
        poll(&mut [PollFd::new(&self.board, PollFlags::IN)], Some(&wait)).expect("it works") == 0
    }

    /// What it says when it ends by itself.
    fn ended(mut self) -> String {
        let start = Instant::now();
        while self.program.try_wait().expect("it is ours").is_none() {
            assert!(start.elapsed() < LIMIT, "it goes on");
            sleep(Duration::from_millis(10));
        }
        let mut said = String::new();
        let errors = self.program.stderr.as_mut().expect("it has it");
        errors.read_to_string(&mut said).expect("it is text");
        assert_eq!(
            self.line(),
            json!({ "event": "end", "reason": said.trim_end() })
        );
        said
    }
}

impl Drop for Fake {
    fn drop(&mut self) {
        let _ = self.program.kill();
        let _ = self.program.wait();
    }
}

const OWN: u32 = 0x1111_1111;
const SENSOR: u32 = 0xa1b2_c3d4;

fn user(name: &str) -> Vec<u8> {
    [
        bytes(1, "!SECRETID"),
        bytes(2, name),
        bytes(8, "SECRETPUBLIC"),
    ]
    .concat()
}

/// A board of South America, with everything that a real one also gives.
fn state(fake: &mut Fake, asked: u64) {
    let device = [number(1, 1)].concat();
    let lora = [
        number(1, 1),
        number(7, 6),
        number(8, 3),
        number(9, 1),
        number(11, 20),
    ]
    .concat();
    let position = [fixed(1, 0x5EC1_E701), fixed(2, 0x5EC1_E702)].concat();
    let sensor = [
        number(1, SENSOR.into()),
        bytes(2, user("Roof")),
        bytes(3, position),
    ]
    .concat();
    let silent = [number(1, 0x5EC1_E703), bytes(2, user("SECRETNODE"))].concat();
    for content in [
        bytes(3, number(1, OWN.into())),
        bytes(
            13,
            [bytes(1, "2.7.15.abcdef"), bytes(17, "SECRETADDRESS")].concat(),
        ),
        bytes(4, sensor),
        bytes(4, silent),
        bytes(5, bytes(1, device)),
        bytes(5, bytes(4, bytes(3, "SECRETWIFI"))),
        bytes(5, bytes(6, lora)),
        bytes(
            5,
            bytes(
                8,
                [bytes(1, "SECRETPUBLIC"), bytes(2, "SECRETPRIVATE")].concat(),
            ),
        ),
        bytes(10, bytes(2, bytes(2, "SECRETCHANNEL"))),
        number(7, asked),
    ] {
        fake.board
            .write_all(b"DEBUG | SECRETLOG\r\n")
            .expect("it is sent");
        fake.say(content);
    }
}

/// A packet with the content of an application.
fn packet(from: u32, application: u64, payload: impl AsRef<[u8]>, rest: Vec<u8>) -> Vec<u8> {
    let data = [number(1, application), bytes(2, payload)].concat();
    bytes(
        2,
        [fixed(1, from), fixed(2, u32::MAX), bytes(4, data), rest].concat(),
    )
}

fn heard(limit: u64, start: u64) -> Vec<u8> {
    let level = i64::from(-97).cast_unsigned();
    [
        fixed(7, 1_798_327_458),
        float(8, 6.25),
        number(9, limit),
        number(12, level),
        number(15, start),
    ]
    .concat()
}

#[test]
fn a_node_with_a_bme280() {
    let mut fake = Fake::start();
    let asked = fake.asked();
    state(&mut fake, asked);
    let board = json!({
        "event": "board", "node": "!11111111", "firmware": "2.7.15.abcdef", "role": "CLIENT_MUTE",
        "region": "ANZ", "preset": "LONG_FAST", "bandwidth_khz": null, "spread_factor": null,
        "coding_rate": null, "slot": 20, "frequency_mhz": null, "transmits": true,
    });
    assert_eq!(fake.line(), board);
    let climate = [
        float(1, 21.2),
        float(2, 40.0),
        float(3, 1013.25),
        float(4, f32::NAN),
    ]
    .concat();
    fake.say(packet(
        SENSOR,
        67,
        [fixed(1, 9), bytes(3, climate)].concat(),
        heard(3, 3),
    ));
    let mut expected = json!({
        "event": "telemetry", "node": "!a1b2c3d4", "name": "Roof", "own": false,
        "values": [
            { "name": "temperature", "value": 21.2, "unit": "°C" },
            { "name": "humidity", "value": 40.0, "unit": "%" },
            { "name": "pressure", "value": 1013.25, "unit": "hPa" },
        ],
        "level_dbm": -97, "over_noise_db": 6.25, "hops": 0, "through_internet": false,
        "board_time": 1_798_327_458,
    });
    assert_eq!(fake.line(), expected);
    // Its battery, repeated by two nodes. The board says it of itself without a signal.
    let device = [number(1, 87), float(2, 3.95), float(3, 1.0), number(5, 60)].concat();
    fake.say(packet(SENSOR, 67, bytes(2, &device), heard(1, 3)));
    expected["values"] = json!([
        { "name": "battery", "value": 87.0, "unit": "%" },
        { "name": "supply voltage", "value": 3.95, "unit": "V" },
    ]);
    expected["hops"] = 2.into();
    assert_eq!(fake.line(), expected);
    fake.say(packet(OWN, 67, bytes(2, device), vec![]));
    let own = fake.line();
    assert_eq!(
        (&own["own"], &own["level_dbm"]),
        (&json!(true), &Value::Null)
    );
    assert_eq!(
        (&own["hops"], &own["board_time"]),
        (&Value::Null, &Value::Null)
    );
    let power = [float(1, 12.5), float(2, 250.0), float(7, 1.0)].concat();
    fake.say(packet(SENSOR, 67, bytes(5, power), number(14, 1)));
    let power = fake.line();
    assert_eq!(
        power["values"][1],
        json!({ "name": "current 1", "value": 250.0, "unit": "mA" })
    );
    assert_eq!(power["values"].as_array().expect("a list").len(), 2);
    assert_eq!(power["through_internet"], true);
    // With an external supply there is no level, and a sensor that fails gives no value.
    for nothing in [
        bytes(2, number(1, 101)),
        bytes(3, float(1, f32::NAN)),
        bytes(6, number(1, 5)),
    ] {
        fake.say(packet(SENSOR, 67, nothing, heard(3, 3)));
        assert_eq!(fake.line(), json!({ "event": "other" }));
    }
    // It only asked for the state.
    assert!(fake.is_silent());
}

#[test]
fn nothing_private_leaves() {
    let mut fake = Fake::start();
    let asked = fake.asked();
    state(&mut fake, asked);
    let mut all = fake.line().to_string();
    let encrypted = [fixed(1, 0x5EC1_E703), bytes(5, "SECRETBYTES"), heard(3, 3)].concat();
    let messages = [
        packet(0x5EC1_E703, 1, "SECRETTEXT", heard(3, 3)),
        packet(0x5EC1_E703, 3, fixed(1, 0x5EC1_E701), heard(3, 3)),
        packet(0x5EC1_E703, 4, user("SECRETNODE"), heard(3, 3)),
        packet(0x5EC1_E703, 6, "SECRETADMIN", heard(3, 3)),
        bytes(2, encrypted),
    ];
    let count = messages.len();
    for message in messages {
        fake.say(message);
    }
    // These do not even count, because they are not of the mesh.
    fake.say(bytes(6, bytes(1, "SECRETLOG")));
    fake.say(bytes(16, bytes(3, "SECRETNOTICE")));
    fake.say(packet(SENSOR, 67, bytes(3, float(1, 5.0)), heard(3, 3)));
    for _ in 0..count {
        let line = fake.line();
        assert_eq!(line, json!({ "event": "other" }));
        all.push_str(&line.to_string());
    }
    all.push_str(&fake.line().to_string());
    assert!(all.contains("Roof") && !all.contains("SECRET"), "{all}");
    // Neither the number of a node nor its position, written in any usual way.
    for number in [0x5EC1_E701_u32, 0x5EC1_E702, 0x5EC1_E703] {
        assert!(!all.contains(&number.to_string()) && !all.contains(&format!("{number:x}")));
    }
}

#[test]
fn what_is_damaged_is_counted_and_not_shown() {
    let mut fake = Fake::start();
    let asked = fake.asked();
    state(&mut fake, asked);
    fake.line();
    let good = packet(SENSOR, 67, bytes(3, float(1, 5.0)), heard(3, 3));
    // Half of a message, a length that does not exist, and a temperature that is a text.
    let cut = frame(&good);
    fake.board
        .write_all(&cut[..cut.len() / 2])
        .expect("it is sent");
    fake.say(&good);
    fake.board
        .write_all(&[0x94, 0xc3, 0xff, 0xff])
        .expect("it is sent");
    fake.say(packet(SENSOR, 67, bytes(3, bytes(1, "warm")), heard(3, 3)));
    fake.say(&good);
    let events: Vec<_> = (0..5).map(|_| fake.line()["event"].clone()).collect();
    assert_eq!(
        events,
        ["damaged", "telemetry", "damaged", "damaged", "telemetry"]
    );
}

#[test]
fn a_board_that_restarts() {
    let mut fake = Fake::start();
    // Opening the port restarted it, so it did not get the order.
    let first = fake.asked();
    fake.board
        .write_all(b"ESP-ROM:esp32s3\r\n")
        .expect("it is sent");
    fake.say(number(8, 1));
    let asked = fake.asked();
    assert_eq!(first, asked);
    // The end of a state that another program asked for.
    fake.say(number(7, asked + 1));
    state(&mut fake, asked);
    assert_eq!(fake.line()["event"], "board");
    fake.say(number(8, 1));
    assert_eq!(fake.ended(), "restarted\n");
}

#[test]
fn settings_that_change_are_said() {
    let mut fake = Fake::start();
    let asked = fake.asked();
    // Without a region, and with a speed chosen by hand.
    let lora = [
        number(3, 125),
        number(4, 11),
        number(5, 8),
        float(14, 915.5),
    ]
    .concat();
    fake.say(bytes(5, bytes(6, lora)));
    fake.say(number(7, asked));
    let board = fake.line();
    for name in ["region", "preset", "firmware", "role", "slot"] {
        assert_eq!(board[name], Value::Null, "{name}");
    }
    assert_eq!(
        (&board["bandwidth_khz"], &board["transmits"]),
        (&json!(125), &json!(false))
    );
    assert_eq!(board["frequency_mhz"], 915.5);
    fake.say(bytes(5, bytes(6, [number(7, 200), number(9, 1)].concat())));
    let board = fake.line();
    assert_eq!(
        (&board["region"], &board["transmits"]),
        (&json!("number 200"), &json!(true))
    );
}

#[test]
fn a_board_that_leaves() {
    let mut fake = Fake::start();
    fake.asked();
    let (left, _) = std::io::pipe().expect("a pipe");
    fake.board = File::from(std::os::fd::OwnedFd::from(left));
    assert_eq!(fake.ended(), "disconnected\n");
}
