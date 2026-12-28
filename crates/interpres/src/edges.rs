// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Edges of GPIO lines, with every loss counted where it happened: in Linux, in the
//! bridge, or on the way to the disk.

use std::{
    collections::BTreeMap,
    fs,
    io::{self, Write},
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use interpres_client::{ApiError, EdgeEvent, EdgeRecord, ErrorCode};
use interpres_common::edges::{self, HEADER, Totals};
use rustix::io::Errno;
use serde_json::json;

use crate::{
    bridges::Bridge,
    devices::Node,
    failures,
    live::{Batch, Feed, Item, Store},
    operations::{Operator, Signal},
    sessions::{self, MARGIN},
    uart::now_ns,
};

/// Edges that Linux keeps for the daemon. It is the most that it accepts.
pub const BUFFER: u32 = 1024;
/// Lines of one request, a limit of Linux.
pub const MAX_LINES: usize = 64;
/// Longest wait for an edge, so that watching can be stopped.
const WAIT: Duration = Duration::from_millis(200);
/// Longest time without asking the bridge for its losses.
const CHECK: Duration = Duration::from_secs(1);
/// What a file can grow without looking at the free space again.
pub const STEP: u64 = 16 * 1024 * 1024;

/// An edge as Linux gives it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Edge {
    pub line: u32,
    pub rising: bool,
    /// When it reached Linux, in nanoseconds since 1970.
    pub time_ns: u64,
    /// Its number among the ones of its line, from 1. One that is missing was dropped.
    pub number: u32,
}

/// Lines that are being watched.
pub trait Source: Send {
    /// The edges that arrived, in their order. It waits up to `limit` for the first one,
    /// and returns nothing if there was none.
    ///
    /// # Errors
    ///
    /// Passes on the kernel's error.
    fn read(&mut self, limit: Duration) -> io::Result<Vec<Edge>>;
}

/// The file where the driver of a bridge counts how many times it lost edges.
#[derive(Clone, Debug)]
pub struct Counter(PathBuf);

impl Counter {
    /// Nothing if the bridge does not count them, or its driver is too old to do it.
    #[must_use]
    pub fn of(node: &Node) -> Option<Self> {
        let file = node.bridge().edges.counter()?;
        let path = node.sysfs().parent()?.join(file);
        path.is_file().then_some(Self(path))
    }

    /// Times since the bridge was connected.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be read, as after a disconnection.
    pub fn read(&self) -> io::Result<u64> {
        // The driver takes the file away with the bridge.
        let text = fs::read_to_string(&self.0).map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => Errno::NODEV.into(),
            _ => error,
        })?;
        text.trim().parse().map_err(io::Error::other)
    }
}

/// What the recorder needs to know from the lines.
#[derive(Default)]
struct Ending {
    /// Why it ended, if it was not a request.
    problem: Option<io::Error>,
    bridge_lost: u64,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Numbers the losses of some lines.
pub struct Watching {
    source: Box<dyn Source>,
    counter: Counter,
    /// Last value of the counter.
    counted: u64,
    checked: Instant,
    /// Number of the last edge of each line.
    last: BTreeMap<u32, u32>,
    ending: Arc<Mutex<Ending>>,
}

impl Watching {
    /// `counted` must be from before the lines were asked for, so that no loss is missed.
    #[must_use]
    pub fn new(source: Box<dyn Source>, counter: Counter, counted: u64) -> Self {
        Self {
            source,
            counter,
            counted,
            checked: Instant::now(),
            last: BTreeMap::new(),
            ending: Arc::default(),
        }
    }

    fn edges(&mut self, wait: Duration) -> io::Result<Batch> {
        let mut batch = Batch::default();
        for edge in self.source.read(wait)? {
            let last = self.last.insert(edge.line, edge.number).unwrap_or(0);
            let lost = u64::from(edge.number.wrapping_sub(last).wrapping_sub(1));
            batch.lost += lost;
            let record = EdgeRecord {
                event: if edge.rising {
                    EdgeEvent::Rising
                } else {
                    EdgeEvent::Falling
                },
                line: edge.line,
                lost,
            };
            batch.items.push(Item {
                time_ns: edge.time_ns,
                data: record.encode(),
            });
        }
        Ok(batch)
    }

    /// Asks the bridge for its losses, and puts the new ones after what arrived.
    fn check(&mut self, batch: &mut Batch) -> io::Result<()> {
        self.checked = Instant::now();
        let total = self.counter.read()?;
        // One that went back started again.
        let new = total.checked_sub(self.counted).unwrap_or(total);
        self.counted = total;
        if new == 0 {
            return Ok(());
        }
        lock(&self.ending).bridge_lost += new;
        batch.lost_unknown = true;
        let record = EdgeRecord {
            event: EdgeEvent::BridgeLost,
            line: 0,
            lost: new,
        };
        batch.items.push(Item {
            time_ns: now_ns(),
            data: record.encode(),
        });
        Ok(())
    }

    fn arrived(&mut self) -> io::Result<Batch> {
        let mut batch = self.edges(WAIT)?;
        if !batch.items.is_empty() || self.checked.elapsed() >= CHECK {
            self.check(&mut batch)?;
        }
        Ok(batch)
    }
}

impl Feed for Watching {
    fn read(&mut self) -> io::Result<Batch> {
        self.arrived().inspect_err(|error| {
            let copy = error.raw_os_error().map_or_else(
                || io::Error::new(error.kind(), error.to_string()),
                io::Error::from_raw_os_error,
            );
            lock(&self.ending).problem = Some(copy);
        })
    }

    /// What Linux still had, and the last losses that the bridge knows.
    fn rest(&mut self) -> Batch {
        let mut all = Batch::default();
        // A line that never stops would never leave it empty.
        for _ in 0..BUFFER {
            let Ok(batch) = self.edges(Duration::ZERO) else {
                break;
            };
            if batch.items.is_empty() {
                break;
            }
            all.lost += batch.lost;
            all.items.extend(batch.items);
            if all.items.len() >= BUFFER as usize {
                break;
            }
        }
        // Without the bridge there is nothing to ask.
        let _ = self.check(&mut all);
        all
    }
}

/// Writes the file of some edges, and records it whatever happens.
pub struct Recording {
    operator: Operator,
    bridge: &'static Bridge,
    file: fs::File,
    /// Bytes of its whole lines.
    length: u64,
    /// Length at which to look at the free space again.
    next_look: u64,
    /// Missing once it was recorded.
    signal: Option<Signal>,
    totals: Totals,
    not_stored: u64,
    /// Why it could not be written.
    failure: Option<ApiError>,
    ending: Arc<Mutex<Ending>>,
}

impl Recording {
    /// # Errors
    ///
    /// Fails if the file cannot be written. That is recorded too.
    pub fn new(
        operator: Operator,
        bridge: &'static Bridge,
        (signal, file): (Signal, fs::File),
        lines: &[u32],
        watching: &Watching,
    ) -> io::Result<Self> {
        let mut recording = Self {
            operator,
            bridge,
            file,
            length: 0,
            next_look: STEP,
            signal: Some(signal),
            totals: Totals::of(lines),
            not_stored: 0,
            failure: None,
            ending: Arc::clone(&watching.ending),
        };
        recording.write(format!("{HEADER}\n").as_bytes())?;
        Ok(recording)
    }

    fn write(&mut self, text: &[u8]) -> io::Result<()> {
        if self.length + text.len() as u64 > self.next_look {
            let space = rustix::fs::fstatvfs(&self.file)?;
            if space.f_bavail.saturating_mul(space.f_frsize) < STEP + MARGIN {
                let message = "there is not enough space for more edges";
                return Err(io::Error::new(io::ErrorKind::StorageFull, message));
            }
            self.next_look = self.length + STEP;
        }
        self.file.write_all(text)?;
        self.length += text.len() as u64;
        Ok(())
    }

    fn add(&mut self, batch: &Batch, dropped: u64) -> io::Result<()> {
        let mut text = Vec::new();
        if dropped > 0 {
            self.not_stored += dropped;
            let time_ns = batch.items.first().map_or_else(now_ns, |item| item.time_ns);
            edges::write_not_stored(&mut text, time_ns, dropped)?;
        }
        for item in &batch.items {
            let record = EdgeRecord::decode(&item.data)
                .ok_or_else(|| io::Error::other("an edge was not understood"))?;
            self.totals.add(&record);
            edges::write(&mut text, item.time_ns, &record)?;
        }
        self.write(&text)
    }

    fn finish(&mut self, reason: &str) -> io::Result<()> {
        let Some(signal) = self.signal.take() else {
            return Ok(());
        };
        let bus = signal.bus().to_owned();
        let (problem, bridge_lost) = {
            let mut ending = lock(&self.ending);
            (ending.problem.take(), ending.bridge_lost)
        };
        // The first thing that failed explains the others.
        let failed = self.failure.is_some();
        let mut problem = self
            .failure
            .take()
            .or_else(|| problem.map(|error| failures::from_kernel(&bus, self.bridge, &error)));
        let empty = self.length <= HEADER.len() as u64 + 1;
        let mut sha256 = String::new();
        match sessions::seal(&mut self.file, self.length) {
            Ok(hash) if !empty => sha256 = hash,
            Ok(_) => {}
            Err(_) if failed => {}
            Err(error) => problem = Some(signal.not_stored(&error)),
        }
        if problem.is_none() && reason != "stopped" {
            let action = "Watch the lines again.";
            problem = Some(ApiError::new(ErrorCode::Internal, reason, action).on_bus(&bus));
        }
        let lines: Vec<_> = self
            .totals
            .lines
            .iter()
            .map(|(line, own)| {
                json!({
                    "line": line,
                    "rising": own.rising,
                    "falling": own.falling,
                    "lost": own.lost,
                })
            })
            .collect();
        let details = json!({
            "lines": lines,
            "bridge_lost": bridge_lost,
            "not_stored": self.not_stored,
            // The bridge only says it with the next edge.
            "last_unknown": true,
            "sha256": sha256,
        });
        let lost = self.totals.lost();
        let losses = self.operator.recorder_now(|recorder| {
            if lost > 0 {
                recorder.loss(Some(&bus), "kernel_queue_full", Some(lost))?;
            }
            if bridge_lost > 0 {
                recorder.loss(Some(&bus), "bridge_queue_full", None)?;
            }
            if self.not_stored > 0 {
                recorder.loss(Some(&bus), "disk_too_slow", Some(self.not_stored))?;
            }
            Ok(())
        });
        let ended = self
            .operator
            .end_capture_now(signal, details, problem.as_ref(), empty);
        losses?;
        ended.map_err(|error| io::Error::other(error.message))
    }
}

impl Store for Recording {
    fn store(&mut self, batch: &Batch, dropped: u64) -> io::Result<()> {
        self.add(batch, dropped).inspect_err(|error| {
            self.failure = self.signal.as_ref().map(|signal| signal.not_stored(error));
        })
    }

    fn end(&mut self, reason: &str) -> io::Result<()> {
        self.finish(reason)
    }
}

impl Drop for Recording {
    fn drop(&mut self) {
        // Only if watching did not end by itself.
        if let Err(error) = self.finish("Watching was interrupted") {
            eprintln!("interpres: the end of some edges was not recorded: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{collections::VecDeque, path::Path};

    use super::*;
    use crate::{
        bridges::BRIDGES,
        sessions::{Recorder, format::Request},
    };

    /// Gives groups of edges, and writes the counter of the bridge before each one.
    struct Groups {
        groups: VecDeque<(u64, Vec<Edge>)>,
        counter: PathBuf,
    }

    impl Source for Groups {
        fn read(&mut self, _limit: Duration) -> io::Result<Vec<Edge>> {
            let Some((total, group)) = self.groups.pop_front() else {
                return Ok(Vec::new());
            };
            fs::write(&self.counter, format!("{total}\n"))?;
            Ok(group)
        }
    }

    fn edge(line: u32, rising: bool, number: u32) -> Edge {
        Edge {
            line,
            rising,
            time_ns: 5,
            number,
        }
    }

    /// Watches a bridge that had already lost edges 7 times.
    fn watching(directory: &Path, groups: Vec<(u64, Vec<Edge>)>) -> Watching {
        let counter = directory.join("edges_lost");
        fs::write(&counter, "7\n").expect("it is written");
        let source = Groups {
            groups: groups.into(),
            counter: counter.clone(),
        };
        let counter = Counter(counter);
        let counted = counter.read().expect("it is a number");
        Watching::new(Box::new(source), counter, counted)
    }

    fn records(batch: &Batch) -> Vec<(EdgeEvent, u32, u64)> {
        let records = batch
            .items
            .iter()
            .map(|item| EdgeRecord::decode(&item.data));
        let records = records.map(|record| record.expect("it is valid"));
        records.map(|own| (own.event, own.line, own.lost)).collect()
    }

    #[test]
    fn each_line_has_its_own_gaps() {
        let directory = tempfile::tempdir().expect("it is created");
        let first = vec![edge(2, true, 1), edge(3, true, 1), edge(2, false, 2)];
        // Linux dropped 20 of line 2, and 4 of line 3.
        let second = vec![edge(3, false, 6), edge(2, true, 23), edge(2, false, 24)];
        let mut watching = watching(directory.path(), vec![(7, first), (7, second)]);
        let batch = Feed::read(&mut watching).expect("it works");
        assert_eq!(
            records(&batch),
            [
                (EdgeEvent::Rising, 2, 0),
                (EdgeEvent::Rising, 3, 0),
                (EdgeEvent::Falling, 2, 0),
            ]
        );
        assert_eq!((batch.lost, batch.lost_unknown), (0, false));
        let batch = Feed::read(&mut watching).expect("it works");
        assert_eq!(
            records(&batch),
            [
                (EdgeEvent::Falling, 3, 4),
                (EdgeEvent::Rising, 2, 20),
                (EdgeEvent::Falling, 2, 0),
            ]
        );
        assert_eq!((batch.lost, batch.lost_unknown), (24, false));
    }

    #[test]
    fn the_first_edges_can_be_lost_and_the_numbers_start_again() {
        let directory = tempfile::tempdir().expect("it is created");
        let mut watching = watching(directory.path(), vec![(7, vec![edge(2, true, 5)])]);
        let batch = Feed::read(&mut watching).expect("it works");
        assert_eq!(records(&batch), [(EdgeEvent::Rising, 2, 4)]);
        watching.last.insert(2, u32::MAX);
        watching.source = Box::new(Groups {
            groups: [(7, vec![edge(2, false, 0), edge(2, true, 1)])].into(),
            counter: directory.path().join("edges_lost"),
        });
        let batch = Feed::read(&mut watching).expect("it works");
        assert_eq!(batch.lost, 0);
    }

    #[test]
    fn only_new_losses_of_the_bridge_count_and_without_a_number_of_edges() {
        let directory = tempfile::tempdir().expect("it is created");
        let group = |number| vec![edge(2, true, number)];
        let groups = vec![
            (7, group(1)),
            (10, group(2)),
            (10, group(3)),
            (11, Vec::new()),
        ];
        let mut watching = watching(directory.path(), groups);
        let batch = Feed::read(&mut watching).expect("it works");
        assert_eq!((batch.items.len(), batch.lost_unknown), (1, false));
        // What was lost goes after what arrived, since the bridge says it with an edge.
        let batch = Feed::read(&mut watching).expect("it works");
        let expected = [(EdgeEvent::Rising, 2, 0), (EdgeEvent::BridgeLost, 0, 3)];
        assert_eq!(records(&batch), expected);
        assert_eq!((batch.lost, batch.lost_unknown), (0, true));
        let batch = Feed::read(&mut watching).expect("it works");
        assert_eq!(batch.items.len(), 1);
        // Nothing arrives, but it is asked once per second.
        watching.checked = Instant::now()
            .checked_sub(CHECK)
            .expect("the computer started long ago");
        let batch = Feed::read(&mut watching).expect("it works");
        assert_eq!(records(&batch), [(EdgeEvent::BridgeLost, 0, 1)]);
        assert_eq!(lock(&watching.ending).bridge_lost, 4);
    }

    #[test]
    fn what_was_waiting_at_the_end_is_not_lost() {
        let directory = tempfile::tempdir().expect("it is created");
        let groups = vec![(7, vec![edge(2, true, 1)]), (9, vec![edge(2, false, 3)])];
        let mut watching = watching(directory.path(), groups);
        let batch = watching.rest();
        assert_eq!(
            records(&batch),
            [
                (EdgeEvent::Rising, 2, 0),
                (EdgeEvent::Falling, 2, 1),
                (EdgeEvent::BridgeLost, 0, 2),
            ]
        );
        assert_eq!((batch.lost, batch.lost_unknown), (1, true));
    }

    #[test]
    fn a_counter_that_disappears_is_a_disconnection() {
        let directory = tempfile::tempdir().expect("it is created");
        let counter = Counter(directory.path().join("edges_lost"));
        let error = counter.read().expect_err("it is not there");
        assert_eq!(Errno::from_io_error(&error), Some(Errno::NODEV));
    }

    #[tokio::test]
    async fn a_full_disk_ends_it_and_is_recorded() {
        let directory = tempfile::tempdir().expect("it is created");
        let sessions = directory.path().join("sessions");
        let operator = Operator::new(Recorder::new(&sessions).expect("it works"));
        let bridge = BRIDGES.iter().find(|own| own.edges.counter().is_some());
        let bridge = bridge.expect("one has edges");
        let groups = vec![(7, vec![edge(2, true, 1)])];
        let mut watching = watching(directory.path(), groups);
        let request = Request {
            operation: "gpio.edges".into(),
            bus: "pico-1/gpio".into(),
            parameters: json!({}),
            ..Request::default()
        };
        let file = operator.start_capture(request, ("flancos", "csv"), STEP);
        let (signal, file) = file.await.expect("it starts");
        let path = sessions.join(&signal.session).join(&signal.name);
        let recording = Recording::new(operator, bridge, (signal, file), &[2], &watching);
        let mut recording = recording.expect("it starts");
        recording.file = fs::File::create("/dev/full").expect("it opens");
        let batch = Feed::read(&mut watching).expect("it works");
        let error = recording.store(&batch, 0).expect_err("it is full");
        assert_eq!(error.kind(), io::ErrorKind::StorageFull);
        recording.end("no space").expect("it is recorded");
        let records = path.with_file_name("transacciones.jsonl");
        let records = fs::read_to_string(records).expect("it exists");
        assert!(records.contains(r#""result":"error""#), "{records}");
        assert!(records.contains("No space left"), "{records}");
    }
}
