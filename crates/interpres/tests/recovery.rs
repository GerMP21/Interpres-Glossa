// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Kills a process while it records, one hundred times.

use std::{
    env,
    io::{BufRead, BufReader, Write},
    process::{Command, Stdio},
    thread,
    time::Duration,
};

use interpres::sessions::{
    Recorder,
    format::{Outcome, Record, Request, Status, WRITES, read_transactions, write_entry},
};
use interpres_client::SessionState;
use serde_json::Value;

const DIRECTORY: &str = "INTERPRES_TEST_WRITER";

fn outcome() -> Outcome {
    Outcome {
        result: Status::Ok,
        read: "00".repeat(200),
        details: Value::Null,
        error: None,
        duration_us: None,
    }
}

/// Runs only in the process that the other test starts and kills. It prints the
/// number of each write once the recorder says that it is on the disk.
#[test]
fn writer() {
    let Ok(directory) = env::var(DIRECTORY) else {
        return;
    };
    let mut recorder = Recorder::new(directory).expect("it starts");
    let mut output = std::io::stderr();
    let mut number = 0;
    loop {
        number += 1;
        let intent = recorder.intent(Request::default()).expect("it records");
        recorder.result(intent, outcome()).expect("it records");
        writeln!(output, "stored {number}").expect("it is read");
        recorder
            .operation(Request::default(), outcome())
            .expect("it records");
    }
}

#[test]
fn a_killed_daemon_keeps_every_confirmed_record() {
    let mut confirmed_total = 0;
    for repetition in 0..100 {
        let root = tempfile::tempdir().expect("a temporary directory");
        let mut child = Command::new(env::current_exe().expect("this program"))
            .args(["--exact", "writer", "--nocapture"])
            .env(DIRECTORY, root.path())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .expect("it starts");
        let mut lines = BufReader::new(child.stderr.take().expect("captured")).lines();
        let first = lines.next().expect("it writes").expect("it is text");
        assert_eq!(first, "stored 1");
        // A different moment every time.
        thread::sleep(Duration::from_micros(repetition * 97));
        child.kill().expect("it is killed");
        child.wait().expect("it ended");
        let confirmed = lines
            .map_while(Result::ok)
            .filter_map(|line| line.strip_prefix("stored ")?.parse::<usize>().ok())
            .last()
            .unwrap_or(1);
        confirmed_total += confirmed;

        let recorder = Recorder::new(root.path()).expect("it recovers");
        let sessions = recorder.list().expect("it lists");
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].state, SessionState::Interrupted);
        let (lines, rest) =
            read_transactions(&root.path().join(&sessions[0].id)).expect("it is valid");
        assert_eq!(rest, 0);

        let intents = lines
            .iter()
            .filter(|line| matches!(line.record, Record::Intent(_)))
            .count();
        let results = lines
            .iter()
            .filter(|line| {
                matches!(
                    line.record,
                    Record::Operation {
                        intent: Some(_),
                        ..
                    }
                )
            })
            .count();
        assert!(intents >= confirmed, "a confirmed write disappeared");
        assert_eq!(intents, results, "every write has an outcome");
        let log = root.path().join(&sessions[0].id).join(WRITES);
        let log = std::fs::read_to_string(log).expect("it exists");
        let expected: Vec<_> = lines.iter().filter_map(write_entry).collect();
        assert_eq!(log, expected.concat(), "every write is logged once");
    }
    assert!(
        confirmed_total > 100,
        "the process was killed while working"
    );
}
