// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Finds sessions without reading all of them again. The files of the sessions are
//! the truth: the index can be deleted at any time.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, OpenOptions},
    io::{self, Write as _},
    os::unix::fs::{MetadataExt as _, OpenOptionsExt as _},
    path::{Path, PathBuf},
};

use interpres_client::{RecordFilter, SessionFilter, SessionInfo, SessionState, SessionSummary};
use jiff::{Timestamp, civil::Date};
use serde::{Deserialize, Serialize};

use super::{
    directories, directory,
    format::{self, METADATA, Record, Status, TRANSACTIONS},
    info,
};

const FILE: &str = "index.json";
/// Changes when the entries do. Another version is made again.
const VERSION: u32 = 2;
/// Most records in one answer, and about their most bytes.
const MAX_RECORDS: usize = 500;
const MAX_BYTES: usize = 4 * 1024 * 1024;

/// Changes when the files of a session do.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
struct Stamp {
    changed: (i64, i64),
    size: u64,
    records: u64,
}

impl Stamp {
    fn of(directory: &Path) -> Self {
        let details = |name| fs::metadata(directory.join(name)).ok();
        let metadata = details(METADATA);
        Self {
            changed: metadata
                .as_ref()
                .map_or((0, 0), |m| (m.mtime(), m.mtime_nsec())),
            size: metadata.map_or(0, |m| m.len()),
            records: details(TRANSACTIONS).map_or(0, |m| m.len()),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct Entry {
    stamp: Stamp,
    summary: SessionSummary,
}

#[derive(Default, Deserialize, Serialize)]
struct Stored {
    version: u32,
    sessions: BTreeMap<String, Entry>,
}

pub struct Index {
    root: PathBuf,
    sessions: BTreeMap<String, Entry>,
}

impl Index {
    /// Reads the index of the sessions in `root`, or starts an empty one.
    #[must_use]
    pub fn new(root: impl Into<PathBuf>) -> Self {
        let root = root.into();
        let stored = fs::read(root.join(FILE)).ok();
        let stored = stored.and_then(|text| serde_json::from_slice::<Stored>(&text).ok());
        let sessions = stored
            .filter(|stored| stored.version == VERSION)
            .map(|stored| stored.sessions)
            .unwrap_or_default();
        Self { root, sessions }
    }

    /// The sessions that `filter` accepts, from the newest.
    ///
    /// # Errors
    ///
    /// Fails if a day is not valid or the sessions cannot be read.
    pub fn find(&mut self, filter: &SessionFilter) -> io::Result<Vec<SessionSummary>> {
        let filter = Filter::new(filter)?;
        self.refresh()?;
        let all = self.sessions.values().rev().map(|entry| &entry.summary);
        Ok(all.filter(|s| filter.accepts(s)).cloned().collect())
    }

    /// Reads the sessions whose files changed.
    fn refresh(&mut self) -> io::Result<()> {
        let mut old = std::mem::take(&mut self.sessions);
        let before = old.len();
        let mut changed = false;
        for directory in directories(&self.root)? {
            let id = directory.file_name().unwrap_or_default();
            let id = id.to_string_lossy().into_owned();
            // Before reading, so that a change meanwhile is noticed the next time.
            let stamp = Stamp::of(&directory);
            let entry = match old.remove(&id) {
                Some(entry) if entry.stamp == stamp => entry,
                _ => {
                    changed = true;
                    let summary = summarize(&directory, &id);
                    Entry { stamp, summary }
                }
            };
            self.sessions.insert(id, entry);
        }
        if (changed || before != self.sessions.len())
            && let Err(error) = self.store()
        {
            // It only makes the next start slower.
            eprintln!("interpres: the index of sessions was not stored: {error}");
        }
        Ok(())
    }

    fn store(&self) -> io::Result<()> {
        let stored = Stored {
            version: VERSION,
            sessions: self.sessions.clone(),
        };
        let temporary = self.root.join("index.json.new");
        let mut file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o640)
            .open(&temporary)?;
        file.write_all(&serde_json::to_vec(&stored)?)?;
        fs::rename(temporary, self.root.join(FILE))
    }
}

/// What a session has. It is never an error, so that one damaged session does not
/// hide the others.
fn summarize(directory: &Path, id: &str) -> SessionSummary {
    let empty = |info| SessionSummary {
        info,
        notes: Default::default(),
        bridges: Vec::new(),
        buses: Vec::new(),
        writes: 0,
        errors: 0,
        duration_s: 0,
        loss_reasons: Vec::new(),
        discarded_bytes: 0,
        problem: String::new(),
    };
    let metadata = match format::read_metadata(directory) {
        Ok(metadata) => metadata,
        Err(error) => {
            return empty(SessionInfo {
                id: id.into(),
                name: String::new(),
                state: SessionState::Unreadable,
                started: String::new(),
                ended: String::new(),
                operations: 0,
                losses: 0,
            })
            .with_problem(&error);
        }
    };
    let mut summary = empty(info(&metadata));
    summary.notes = metadata.notes.clone().unwrap_or_default();
    summary.discarded_bytes = metadata.discarded_bytes;
    summary.duration_s = duration(&summary.info).unwrap_or_default();
    let (mut bridges, mut buses, mut reasons) =
        <(BTreeSet<_>, BTreeSet<_>, BTreeSet<_>)>::default();
    let (mut operations, mut losses) = (0, 0);
    let read = format::scan(directory, |line| {
        match line.record {
            Record::Operation {
                intent,
                request,
                outcome,
            } => {
                operations += 1;
                // The same count that the metadata and the report have.
                let write = intent.is_some() && !format::is_request(&request.operation);
                summary.writes += u64::from(write);
                summary.errors += u64::from(outcome.result != Status::Ok);
                bridges.insert(request.bridge);
                buses.insert(request.bus);
            }
            Record::Data { bus, .. } | Record::ReceptionErrors { bus, .. } => {
                bridges.insert(bus.split('/').next().unwrap_or_default().into());
                buses.insert(bus);
            }
            Record::Loss { reason, .. } => {
                losses += 1;
                reasons.insert(reason);
            }
            Record::Intent(_) | Record::Overcurrent { .. } => {}
        }
        true
    });
    // The counters of an open session are only stored when it is closed.
    if metadata.state == SessionState::Open {
        (summary.info.operations, summary.info.losses) = (operations, losses);
    }
    let known = |set: BTreeSet<String>| set.into_iter().filter(|text| !text.is_empty()).collect();
    summary.bridges = known(bridges);
    summary.buses = known(buses);
    summary.loss_reasons = known(reasons);
    match read {
        Ok(_) => summary,
        Err(error) => summary.with_problem(&error),
    }
}

trait WithProblem {
    fn with_problem(self, error: &io::Error) -> Self;
}

impl WithProblem for SessionSummary {
    fn with_problem(mut self, error: &io::Error) -> Self {
        self.problem = error.to_string();
        self
    }
}

fn duration(info: &SessionInfo) -> Option<u64> {
    let start: Timestamp = info.started.parse().ok()?;
    let end: Timestamp = info.ended.parse().ok()?;
    u64::try_from((end.as_millisecond() - start.as_millisecond()) / 1000).ok()
}

/// A filter that is valid.
struct Filter {
    text: String,
    bridge: String,
    bus: String,
    from: Option<Date>,
    to: Option<Date>,
}

impl Filter {
    fn new(filter: &SessionFilter) -> io::Result<Self> {
        let day = |text: &str| {
            let text = text.trim();
            if text.is_empty() {
                return Ok(None);
            }
            text.parse().map(Some).map_err(|_| {
                let message = format!("`{text}` is not a day such as 2026-12-23");
                io::Error::new(io::ErrorKind::InvalidInput, message)
            })
        };
        let plain = |text: &str| text.trim().to_lowercase();
        Ok(Self {
            text: plain(&filter.text),
            bridge: plain(&filter.bridge),
            bus: plain(&filter.bus),
            from: day(&filter.from)?,
            to: day(&filter.to)?,
        })
    }

    fn accepts(&self, session: &SessionSummary) -> bool {
        let info = &session.info;
        // The day where it was recorded, which is what the user remembers.
        let day: Option<Date> = info.started.get(..10).and_then(|day| day.parse().ok());
        let after = self
            .from
            .is_none_or(|from| day.is_some_and(|day| day >= from));
        let before = self.to.is_none_or(|to| day.is_some_and(|day| day <= to));
        let has = |wanted: &str, texts: &[&str]| {
            wanted.is_empty() || texts.iter().any(|t| t.to_lowercase().contains(wanted))
        };
        let any = |wanted: &str, texts: &[String]| {
            wanted.is_empty() || texts.iter().any(|t| t.to_lowercase().contains(wanted))
        };
        let texts = [
            &info.id,
            &info.name,
            &session.notes.name,
            &session.notes.text,
        ];
        after
            && before
            && has(&self.text, &texts.map(String::as_str))
            && any(&self.bridge, &session.bridges)
            && any(&self.bus, &session.buses)
    }
}

/// The text of `sesion.toml`, once it is known to be readable.
///
/// # Errors
///
/// Fails if the session does not exist or cannot be read.
pub fn metadata(root: &Path, id: &str) -> io::Result<String> {
    let text = fs::read_to_string(directory(root, id)?.join(METADATA))?;
    format::parse_metadata(&text, METADATA)?;
    Ok(text)
}

/// Records of a session after the number `after`, as they are in its file.
///
/// # Errors
///
/// Fails if the session does not exist or is damaged.
pub fn records(
    root: &Path,
    id: &str,
    after: u64,
    count: u32,
    filter: RecordFilter,
) -> io::Result<Vec<String>> {
    let directory = directory(root, id)?;
    format::read_metadata(&directory)?;
    let count = usize::try_from(count).unwrap_or(MAX_RECORDS);
    let count = count.clamp(1, MAX_RECORDS);
    let (mut found, mut bytes) = (Vec::new(), 0);
    let mut failed = None;
    format::scan(&directory, |line| {
        let wanted = match (&line.record, filter) {
            (_, RecordFilter::All) => true,
            (Record::Operation { intent, .. }, RecordFilter::Writes) => intent.is_some(),
            (Record::Operation { outcome, .. }, RecordFilter::Problems) => {
                outcome.result != Status::Ok
            }
            (
                Record::Loss { .. } | Record::ReceptionErrors { .. } | Record::Overcurrent { .. },
                RecordFilter::Problems,
            ) => true,
            _ => false,
        };
        if line.seq > after && wanted {
            match serde_json::to_string(&line) {
                Ok(text) => {
                    bytes += text.len();
                    found.push(text);
                }
                Err(error) => failed = Some(error),
            }
        }
        found.len() < count && bytes < MAX_BYTES && failed.is_none()
    })?;
    match failed {
        Some(error) => Err(error.into()),
        None => Ok(found),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use interpres_common::session::{Outcome, Request};
    use serde_json::Value;
    use tempfile::TempDir;

    use super::*;
    use crate::sessions::Recorder;

    fn operation(bridge: &str, bus: &str, result: Status) -> (Request, Outcome) {
        let request = Request {
            client: "test".into(),
            bus: format!("{bridge}/{bus}"),
            bridge: bridge.into(),
            operation: "i2c.read".into(),
            ..Request::default()
        };
        let outcome = Outcome {
            result,
            read: String::new(),
            details: Value::Null,
            error: None,
            duration_us: None,
        };
        (request, outcome)
    }

    /// Two closed sessions and an open one.
    fn sessions() -> (TempDir, Recorder, [String; 3]) {
        let root = tempfile::tempdir().expect("a temporary directory");
        let mut recorder = Recorder::new(root.path()).expect("it works");
        let mut ids = Vec::new();
        for (name, bridge, bus) in [
            ("Pump of client A", "cp2112-0001", "i2c"),
            ("Tractor", "candlelight-0001", "can0"),
            ("Pump of client B", "mcp2221-0001", "i2c"),
        ] {
            let _ = recorder.close().expect("it closes");
            ids.push(recorder.open(name, "test").expect("it opens").id);
            let (request, outcome) = operation(bridge, bus, Status::Ok);
            recorder.operation(request, outcome).expect("it records");
        }
        recorder.loss(None, "overrun", Some(3)).expect("it records");
        (root, recorder, ids.try_into().expect("three"))
    }

    fn find(index: &mut Index, filter: &SessionFilter) -> Vec<String> {
        let found = index.find(filter).expect("it is valid");
        found.into_iter().map(|s| s.info.id).collect()
    }

    #[test]
    fn each_filter_works_alone_and_with_the_others() {
        let (root, mut recorder, [a, tractor, b]) = sessions();
        recorder
            .annotate(&tractor, "John's machine", "Did not start")
            .expect("it is stored");
        let mut index = Index::new(root.path());
        let none = SessionFilter::default;
        let mut found = |filter: SessionFilter| find(&mut index, &filter);
        assert_eq!(found(none()), [&b, &tractor, &a].map(Clone::clone));
        let text = |text: &str| SessionFilter {
            text: text.into(),
            ..none()
        };
        assert_eq!(found(text("pump")), [b.clone(), a.clone()]);
        // The first name and the new one, and the notes.
        for wanted in ["TRACTOR", "john's", "not start"] {
            assert_eq!(found(text(wanted)), [tractor.as_str()], "{wanted}");
        }
        let bridge = SessionFilter {
            bridge: "CP2112".into(),
            ..none()
        };
        assert_eq!(found(bridge.clone()), [a.as_str()]);
        let bus = SessionFilter {
            bus: "can".into(),
            ..none()
        };
        assert_eq!(found(bus), [tractor]);
        let today = a[..8].parse::<Date>().expect("its name has the day");
        let day = |days: i8| {
            let days = jiff::Span::new().days(days);
            today.checked_add(days).expect("it is valid").to_string()
        };
        let between = |from: &str, to: &str| SessionFilter {
            from: from.into(),
            to: to.into(),
            ..none()
        };
        assert_eq!(found(between(&day(0), &day(1))).len(), 3);
        assert_eq!(found(between(&day(2), "")), [""; 0]);
        assert_eq!(found(between("", &day(-1))), [""; 0]);
        let all = SessionFilter {
            text: "pump".into(),
            bus: "i2c".into(),
            from: day(0),
            ..bridge
        };
        assert_eq!(found(all.clone()), [a]);
        let nothing = SessionFilter {
            text: "tractor".into(),
            ..all
        };
        assert_eq!(found(nothing), [""; 0]);
        assert!(index.find(&between("yesterday", "")).is_err());
    }

    #[test]
    fn a_damaged_or_missing_index_is_made_again() {
        let (root, _recorder, _) = sessions();
        let all = Index::new(root.path())
            .find(&SessionFilter::default())
            .expect("it works");
        assert_eq!(all[0].info.losses, 1, "also while it is open");
        assert_eq!(all[0].loss_reasons, ["overrun"]);
        let path = root.path().join(FILE);
        for content in [
            &b"{\"version\":1,\"sess"[..],
            b"\xff\x00",
            b"",
            b"{\"version\":99,\"sessions\":{}}",
        ] {
            fs::write(&path, content).expect("it is written");
            let again = Index::new(root.path()).find(&SessionFilter::default());
            assert_eq!(again.expect("it works"), all);
        }
        fs::remove_file(&path).expect("it exists");
        let again = Index::new(root.path()).find(&SessionFilter::default());
        assert_eq!(again.expect("it works"), all);
        assert!(path.exists());
    }

    #[test]
    fn it_notices_what_changed_and_what_is_not_there() {
        let (root, mut recorder, [a, tractor, b]) = sessions();
        let mut index = Index::new(root.path());
        assert_eq!(find(&mut index, &SessionFilter::default()).len(), 3);
        let (request, outcome) = operation("x", "i2c", Status::Unknown);
        recorder.operation(request, outcome).expect("it records");
        let _ = recorder.close().expect("it closes");
        fs::remove_dir_all(root.path().join(&tractor)).expect("it exists");
        let all = index.find(&SessionFilter::default()).expect("it works");
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].info.id, b);
        assert_eq!(all[0].info.state, SessionState::Closed);
        assert_eq!((all[0].info.operations, all[0].errors), (2, 1));
        assert_eq!(all[0].bridges, ["mcp2221-0001", "x"]);
        assert_eq!(all[1].info.id, a);
    }

    #[test]
    fn damaged_sessions_do_not_hide_the_others() {
        let (root, _recorder, [a, tractor, _]) = sessions();
        fs::write(root.path().join(&a).join(METADATA), "format = 99\n").expect("written");
        fs::write(root.path().join(&tractor).join(TRANSACTIONS), "{}\n").expect("written");
        let all = Index::new(root.path())
            .find(&SessionFilter::default())
            .expect("it works");
        assert_eq!(all[2].info.state, SessionState::Unreadable);
        assert!(all[2].problem.contains("format 99"), "{}", all[2].problem);
        assert_eq!(all[1].info.state, SessionState::Closed);
        assert!(all[1].problem.contains("line 1"), "{}", all[1].problem);
        assert_eq!(all[0].problem, "");
    }

    #[test]
    fn a_thousand_sessions_are_found_at_once() {
        let root = tempfile::tempdir().expect("a temporary directory");
        let sample = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/data/sessions/complete/20261223-093000");
        let read = |name: &str| fs::read_to_string(sample.join(name)).expect("it exists");
        let (metadata, records) = (read(METADATA), read(TRANSACTIONS));
        for n in 0..1000 {
            let id = format!("20260101-{n:06}");
            let directory = root.path().join(&id);
            fs::create_dir(&directory).expect("it is new");
            let metadata = metadata.replace("20261223-093000", &id);
            fs::write(directory.join(METADATA), metadata).expect("it is written");
            fs::write(directory.join(TRANSACTIONS), &records).expect("it is written");
        }
        let filter = SessionFilter {
            text: "000777".into(),
            bridge: "mcp2221".into(),
            ..SessionFilter::default()
        };
        let start = Instant::now();
        let first = find(&mut Index::new(root.path()), &filter);
        let built = start.elapsed();
        let start = Instant::now();
        assert_eq!(find(&mut Index::new(root.path()), &filter), first);
        let found = start.elapsed();
        assert_eq!(first, ["20260101-000777"]);
        println!("built in {built:?}, and then found in {found:?}");
        assert!(found.as_secs() < 2, "{found:?}");
    }

    #[test]
    fn records_come_in_parts_and_by_kind() {
        let (root, mut recorder, [_, _, id]) = sessions();
        let (request, outcome) = operation("x", "i2c", Status::Error);
        let intent = recorder.intent(request).expect("it records");
        recorder.result(intent, outcome).expect("it records");
        let read = |after, count, filter| {
            let lines = records(root.path(), &id, after, count, filter).expect("it works");
            let seq = |text: &String| {
                let line: format::Line = serde_json::from_str(text).expect("it is valid");
                line.seq
            };
            lines.iter().map(seq).collect::<Vec<_>>()
        };
        assert_eq!(read(0, 3, RecordFilter::All), [1, 2, 3]);
        assert_eq!(read(3, 3, RecordFilter::All), [4]);
        assert_eq!(read(0, 9, RecordFilter::Writes), [4]);
        assert_eq!(read(0, 9, RecordFilter::Problems), [2, 4]);
        for wrong in ["", "..", "../x", "/etc"] {
            assert!(records(root.path(), wrong, 0, 1, RecordFilter::All).is_err());
        }
    }

    #[test]
    fn notes_change_nothing_that_was_recorded() {
        let (root, mut recorder, [a, _, open]) = sessions();
        let content = |id: &str| {
            let directory = root.path().join(id);
            let metadata = format::read_metadata(&directory).expect("it is valid");
            let records = fs::read(directory.join(TRANSACTIONS)).expect("it exists");
            (metadata, records)
        };
        for id in [&a, &open] {
            let (mut before, records) = content(id);
            let notes = recorder
                .annotate(id, "New", "a\n\"b\"")
                .expect("it is stored");
            assert!(!notes.edited.is_empty());
            before.notes = Some(notes);
            assert_eq!(content(id), (before, records));
        }
        let _ = recorder.close().expect("it closes");
        let notes = content(&open).0.notes.expect("closing keeps them");
        assert_eq!(notes.name, "New");
        assert!(recorder.annotate("../x", "", "").is_err());
    }
}
