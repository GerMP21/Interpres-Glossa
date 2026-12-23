// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: GPL-3.0-or-later

//! Faithful record of every operation.

pub mod export;
pub mod index;

pub use interpres_api::session as format;

use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, DirBuilder, File, OpenOptions},
    io::{self, Read as _, Seek as _, SeekFrom, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use format::{Line, METADATA, Metadata, Outcome, Record, Request, Status, TRANSACTIONS, WRITES};
use interpres_api::{ReceptionErrors, SessionInfo, SessionNotes, SessionState};
use interpres_proto::can::{Frame, candump_line};
use jiff::{Timestamp, ZonedDateTime, tz::TimeZone};
use serde_json::Value;

/// Space that must be free before a write, so that its result fits too.
const MARGIN: u64 = 1024 * 1024;
/// More than any line of a `candump` log.
const LONGEST_LINE: u64 = 4096;
/// An automatic session without activity for this long is not continued.
const IDLE: Duration = Duration::from_secs(30 * 60);

struct Session {
    directory: PathBuf,
    metadata: Metadata,
    transactions: File,
    /// Logs of `candump`, by interface.
    can_logs: BTreeMap<String, File>,
    clock: Instant,
    last_activity: Instant,
    next: u64,
    /// Whether there is something that is not on the disk yet.
    dirty: bool,
}

/// Writes the current session. There is at most one.
pub struct Recorder {
    root: PathBuf,
    current: Option<Session>,
}

impl Recorder {
    /// Uses `root` for the sessions and repairs the ones a crash left open.
    ///
    /// # Errors
    ///
    /// Fails if the directory cannot be used.
    pub fn new(root: impl Into<PathBuf>) -> io::Result<Self> {
        let root = root.into();
        DirBuilder::new()
            .recursive(true)
            .mode(0o750)
            .create(&root)?;
        for directory in directories(&root)? {
            if let Err(error) = recover(&directory) {
                // Kept as it is, and listed as unreadable.
                eprintln!(
                    "interpres: {} was left as it is: {error}",
                    directory.display()
                );
            }
        }
        Ok(Self {
            root,
            current: None,
        })
    }

    /// Opens a session with a name. An automatic one is closed first.
    ///
    /// # Errors
    ///
    /// Fails if a session with a name is already open, or on a storage error.
    pub fn open(&mut self, name: &str) -> io::Result<SessionInfo> {
        if let Some(session) = &self.current
            && !session.metadata.automatic
        {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!("the session {} is open", session.metadata.id),
            ));
        }
        self.close()?;
        let session = self
            .current
            .insert(Session::create(&self.root, name, false)?);
        Ok(info(&session.metadata))
    }

    /// Closes the current session, if any.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be completed on the disk. It can be tried again.
    pub fn close(&mut self) -> io::Result<Option<SessionInfo>> {
        let Some(session) = &mut self.current else {
            return Ok(None);
        };
        session.sync()?;
        session.metadata.state = SessionState::Closed;
        session.metadata.ended = Some(format::timestamp(&ZonedDateTime::now()));
        write_metadata(&session.directory, &session.metadata)?;
        let info = info(&session.metadata);
        self.current = None;
        Ok(Some(info))
    }

    /// Identifier of the current session.
    #[must_use]
    pub fn current(&self) -> Option<&str> {
        self.current.as_ref().map(|s| s.metadata.id.as_str())
    }

    /// Every session, from the newest.
    ///
    /// # Errors
    ///
    /// Fails if the directory cannot be read.
    pub fn list(&self) -> io::Result<Vec<SessionInfo>> {
        let mut sessions: Vec<_> = directories(&self.root)?
            .iter()
            .map(|directory| {
                if let Some(session) = &self.current
                    && session.directory == *directory
                {
                    return info(&session.metadata);
                }
                format::read_metadata(directory).map_or_else(
                    |error| SessionInfo {
                        id: directory
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned(),
                        name: error.to_string(),
                        state: SessionState::Unreadable,
                        started: String::new(),
                        ended: String::new(),
                        operations: 0,
                        losses: 0,
                    },
                    |metadata| info(&metadata),
                )
            })
            .collect();
        sessions.sort_by(|a, b| b.id.cmp(&a.id));
        Ok(sessions)
    }

    /// Directory of a session that does not change any more.
    ///
    /// # Errors
    ///
    /// Fails if it does not exist, is open or cannot be read.
    pub fn finished(&self, id: &str) -> io::Result<PathBuf> {
        let directory = directory(&self.root, id)?;
        let open = self.current() == Some(id)
            || format::read_metadata(&directory)?.state == SessionState::Open;
        if open {
            let message = "the session is still open";
            return Err(io::Error::new(io::ErrorKind::ResourceBusy, message));
        }
        Ok(directory)
    }

    /// Where the sessions are.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Replaces what the user added to a session. Nothing that was recorded changes.
    ///
    /// # Errors
    ///
    /// Fails if it does not exist, cannot be read or cannot be stored.
    pub fn annotate(&mut self, id: &str, name: &str, text: &str) -> io::Result<SessionNotes> {
        let notes = SessionNotes {
            name: name.into(),
            text: text.into(),
            edited: format::timestamp(&ZonedDateTime::now()),
        };
        let directory = directory(&self.root, id)?;
        let mut metadata = format::read_metadata(&directory)?;
        metadata.notes = Some(notes.clone());
        write_metadata(&directory, &metadata)?;
        if let Some(session) = &mut self.current
            && session.metadata.id == id
        {
            session.metadata.notes = Some(notes.clone());
        }
        Ok(notes)
    }

    /// The current session, or an automatic one. An operation must call this
    /// before touching a bus, so that it fails early if nothing can be stored.
    ///
    /// # Errors
    ///
    /// Fails if a session cannot be created.
    pub fn prepare(&mut self) -> io::Result<&str> {
        Ok(self.session()?.metadata.id.as_str())
    }

    fn session(&mut self) -> io::Result<&mut Session> {
        let stale = self.current.as_ref().is_some_and(|session| {
            session.metadata.automatic && session.last_activity.elapsed() > IDLE
        });
        if stale {
            self.close()?;
        }
        if self.current.is_none() {
            self.current = Some(Session::create(&self.root, "", true)?);
        }
        let session = self.current.as_mut();
        session.ok_or_else(|| io::Error::other("there is no session"))
    }

    /// Records something that does not change a circuit. It reaches the disk at
    /// the next [`Recorder::sync`].
    ///
    /// # Errors
    ///
    /// Fails if it cannot be stored.
    pub fn operation(&mut self, request: Request, outcome: Outcome) -> io::Result<()> {
        self.session()?.append(Record::Operation {
            intent: None,
            request,
            outcome,
        })?;
        Ok(())
    }

    /// Records a write before it happens. When this returns it is on the disk.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be stored. In that case the write must not happen.
    pub fn intent(&mut self, request: Request) -> io::Result<Intent> {
        let session = self.session()?;
        let space = rustix::fs::statvfs(&session.directory)?;
        if space.f_bavail.saturating_mul(space.f_frsize) < MARGIN {
            return Err(io::Error::new(
                io::ErrorKind::StorageFull,
                "there is almost no space left for sessions",
            ));
        }
        let line = session.append(Record::Intent(request.clone()))?.seq;
        session.sync()?;
        Ok(Intent {
            session: session.metadata.id.clone(),
            line,
            request,
        })
    }

    /// Records how a write ended. When this returns it is on the disk.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be stored. The write was already done.
    pub fn result(&mut self, intent: Intent, outcome: Outcome) -> io::Result<()> {
        let session = self
            .current
            .as_mut()
            .filter(|session| session.metadata.id == intent.session)
            .ok_or_else(|| io::Error::other("the session was closed during the write"))?;
        let line = session.append(Record::Operation {
            intent: Some(intent.line),
            request: intent.request,
            outcome,
        })?;
        session.sync()?;
        log_writes(&session.directory, &[line])
    }

    /// Records bytes that arrived at `time_ns`, nanoseconds since 1970.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be stored.
    pub fn data(&mut self, bus: &str, time_ns: u64, bytes: &[u8]) -> io::Result<()> {
        let time = Timestamp::from_nanosecond(time_ns.into()).map_err(io::Error::other)?;
        let received = format::timestamp(&time.to_zoned_datetime(TimeZone::system()));
        self.session()?.append(Record::Data {
            bus: bus.into(),
            received,
            read: format::hex(bytes),
        })?;
        Ok(())
    }

    /// Adds frames to the `candump` log of a CAN interface.
    ///
    /// # Errors
    ///
    /// Fails if they cannot be stored.
    pub fn can_frames(
        &mut self,
        interface: &str,
        frames: impl Iterator<Item = (u64, Frame)>,
    ) -> io::Result<()> {
        let text: String = frames
            .map(|(time_ns, frame)| candump_line(time_ns, interface, &frame))
            .collect();
        if text.is_empty() {
            return Ok(());
        }
        let session = self.session()?;
        if !session.can_logs.contains_key(interface) {
            let path = session.directory.join(format!("{interface}.log"));
            let file = OpenOptions::new()
                .append(true)
                .create(true)
                .mode(0o640)
                .open(path)?;
            sync_directory(&session.directory)?;
            session.can_logs.insert(interface.into(), file);
        }
        if let Some(file) = session.can_logs.get_mut(interface) {
            append_whole(file, text.as_bytes())?;
        }
        session.last_activity = Instant::now();
        session.dirty = true;
        Ok(())
    }

    /// Records the errors of a serial port since it was opened.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be stored.
    pub fn reception_errors(&mut self, bus: &str, totals: ReceptionErrors) -> io::Result<()> {
        self.session()?.append(Record::ReceptionErrors {
            bus: bus.into(),
            totals,
        })?;
        Ok(())
    }

    /// Records missing data in the current session. Without one there is nothing
    /// to complete.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be stored.
    pub fn loss(
        &mut self,
        source: Option<&str>,
        reason: &str,
        amount: Option<u64>,
    ) -> io::Result<()> {
        if let Some(session) = &mut self.current {
            session.append(Record::Loss {
                source: source.map(Into::into),
                reason: reason.into(),
                amount,
            })?;
        }
        Ok(())
    }

    /// Sends what is pending to the disk.
    ///
    /// # Errors
    ///
    /// Fails if the disk does.
    pub fn sync(&mut self) -> io::Result<()> {
        self.current.as_mut().map_or(Ok(()), Session::sync)
    }
}

/// A write that is on the disk and has no result yet.
#[derive(Debug)]
#[must_use = "its result must be recorded"]
pub struct Intent {
    session: String,
    line: u64,
    request: Request,
}

impl Session {
    fn create(root: &Path, name: &str, automatic: bool) -> io::Result<Self> {
        let now = ZonedDateTime::now();
        let base = now.strftime("%Y%m%d-%H%M%S").to_string();
        let mut id = base.clone();
        let mut attempt = 1;
        let directory = loop {
            let directory = root.join(&id);
            match DirBuilder::new().mode(0o750).create(&directory) {
                Ok(()) => break directory,
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                    attempt += 1;
                    id = format!("{base}-{attempt:02}");
                }
                Err(error) => return Err(error),
            }
        };
        let metadata = Metadata {
            format: format::FORMAT,
            id,
            name: name.into(),
            automatic,
            state: SessionState::Open,
            started: format::timestamp(&now),
            ended: None,
            time_zone: now.time_zone().iana_name().unwrap_or("unknown").into(),
            program_version: env!("CARGO_PKG_VERSION").into(),
            operations: 0,
            losses: 0,
            discarded_bytes: 0,
            notes: None,
            files: BTreeMap::new(),
        };
        let created = write_metadata(&directory, &metadata).and_then(|()| {
            let file = append_to(&directory, true)?;
            sync_directory(&directory)?;
            sync_directory(root)?;
            Ok(file)
        });
        let transactions = match created {
            Ok(file) => file,
            Err(error) => {
                // Nothing was recorded in it, so an empty shell helps nobody.
                let _ = fs::remove_dir_all(&directory);
                return Err(error);
            }
        };
        Ok(Self {
            directory,
            metadata,
            transactions,
            can_logs: BTreeMap::new(),
            clock: Instant::now(),
            last_activity: Instant::now(),
            next: 1,
            dirty: false,
        })
    }

    fn append(&mut self, record: Record) -> io::Result<Line> {
        let (operations, losses) = match &record {
            Record::Intent(_) | Record::Data { .. } | Record::ReceptionErrors { .. } => (0, 0),
            Record::Operation { .. } => (1, 0),
            Record::Loss { .. } => (0, 1),
        };
        let seq = self.next;
        let line = Line {
            seq,
            time: format::timestamp(&ZonedDateTime::now()),
            elapsed_us: u64::try_from(self.clock.elapsed().as_micros()).unwrap_or(u64::MAX),
            record,
        };
        let mut text = serde_json::to_vec(&line)?;
        text.push(b'\n');
        append_whole(&mut self.transactions, &text)?;
        self.next += 1;
        self.metadata.operations += operations;
        self.metadata.losses += losses;
        self.last_activity = Instant::now();
        self.dirty = true;
        Ok(line)
    }

    fn sync(&mut self) -> io::Result<()> {
        if self.dirty {
            self.transactions.sync_data()?;
            for log in self.can_logs.values() {
                log.sync_data()?;
            }
            self.dirty = false;
        }
        Ok(())
    }
}

fn info(metadata: &Metadata) -> SessionInfo {
    SessionInfo {
        id: metadata.id.clone(),
        name: metadata.name.clone(),
        state: metadata.state,
        started: metadata.started.clone(),
        ended: metadata.ended.clone().unwrap_or_default(),
        operations: metadata.operations,
        losses: metadata.losses,
    }
}

/// Finds a session. The identifier is compared, and never used as a path.
fn directory(root: &Path, id: &str) -> io::Result<PathBuf> {
    let mut all = directories(root)?.into_iter();
    all.find(|directory| directory.file_name().is_some_and(|name| name == id))
        .ok_or_else(|| {
            let message = "there is no session with that name";
            io::Error::new(io::ErrorKind::NotFound, message)
        })
}

fn directories(root: &Path) -> io::Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            found.push(entry.path());
        }
    }
    Ok(found)
}

fn append_to(directory: &Path, new: bool) -> io::Result<File> {
    OpenOptions::new()
        .append(true)
        .create_new(new)
        .mode(0o640)
        .open(directory.join(TRANSACTIONS))
}

/// Adds all the bytes or none.
fn append_whole(file: &mut File, bytes: &[u8]) -> io::Result<()> {
    let before = file.metadata()?.len();
    file.write_all(bytes).or_else(|error| {
        // A full disk can store part of a line, which would damage the next one.
        file.set_len(before)?;
        Err(error)
    })
}

/// Adds the writes among `lines` to `escrituras.log`, and waits for the disk.
fn log_writes(directory: &Path, lines: &[Line]) -> io::Result<()> {
    let entries: String = lines.iter().filter_map(format::write_entry).collect();
    if entries.is_empty() {
        return Ok(());
    }
    let mut file = OpenOptions::new()
        .append(true)
        .create(true)
        .mode(0o640)
        .open(directory.join(WRITES))?;
    append_whole(&mut file, entries.as_bytes())?;
    file.sync_data()?;
    sync_directory(directory)
}

/// Removes the incomplete last line of each `candump` log, and returns its size.
fn repair_can_logs(directory: &Path) -> io::Result<u64> {
    let mut discarded = 0;
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let path = entry.path();
        if path.extension().is_none_or(|e| e != "log") || entry.file_name() == WRITES {
            continue;
        }
        // Only the end, since a recording can be larger than the memory.
        let mut file = OpenOptions::new().read(true).write(true).open(&path)?;
        let length = file.metadata()?.len();
        let start = length.saturating_sub(LONGEST_LINE);
        file.seek(SeekFrom::Start(start))?;
        let mut end = Vec::new();
        file.read_to_end(&mut end)?;
        let complete = end
            .iter()
            .rposition(|byte| *byte == b'\n')
            .map_or(0, |at| at + 1);
        let rest = (end.len() - complete) as u64;
        if rest > 0 {
            file.set_len(length - rest)?;
            discarded += rest;
        }
    }
    Ok(discarded)
}

/// Adds the writes that a crash kept out of `escrituras.log`.
fn repair_write_log(directory: &Path, mut lines: Vec<Line>) -> io::Result<()> {
    let path = directory.join(WRITES);
    let text = match fs::read(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => Vec::new(),
        Err(error) => return Err(error),
    };
    let complete = text
        .iter()
        .rposition(|b| *b == b'\n')
        .map_or(0, |end| end + 1);
    if complete < text.len() {
        let file = OpenOptions::new().write(true).open(&path)?;
        file.set_len(complete as u64)?;
    }
    let logged: BTreeSet<u64> = String::from_utf8_lossy(&text[..complete])
        .lines()
        .filter_map(|line| line.split(' ').nth(1)?.strip_prefix('#')?.parse().ok())
        .collect();
    lines.retain(|line| {
        matches!(line.record, Record::Operation { intent: Some(intent), .. }
            if !logged.contains(&intent))
    });
    log_writes(directory, &lines)
}

fn sync_directory(path: &Path) -> io::Result<()> {
    File::open(path)?.sync_all()
}

/// Replaces the file in one step, so a crash leaves the old one or the new one.
fn write_metadata(directory: &Path, metadata: &Metadata) -> io::Result<()> {
    let text = toml::to_string(metadata).map_err(io::Error::other)?;
    let temporary = directory.join("sesion.toml.new");
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o640)
        .open(&temporary)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    fs::rename(&temporary, directory.join(METADATA))?;
    sync_directory(directory)
}

/// Completes a session that a crash left open. It never removes a complete line.
fn recover(directory: &Path) -> io::Result<()> {
    let mut metadata = format::read_metadata(directory)?;
    if metadata.state != SessionState::Open {
        return Ok(());
    }
    let (mut lines, rest) = format::read_transactions(directory)?;
    let transactions = match append_to(directory, false) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => append_to(directory, true)?,
        other => other?,
    };
    if rest > 0 {
        let length = transactions.metadata()?.len();
        transactions.set_len(length - rest)?;
        metadata.discarded_bytes += rest;
    }
    metadata.discarded_bytes += repair_can_logs(directory)?;

    let mut pending: Vec<(u64, Request)> = Vec::new();
    let (mut operations, mut losses) = (0, 0);
    for line in &lines {
        match &line.record {
            Record::Intent(request) => pending.push((line.seq, request.clone())),
            Record::Operation { intent, .. } => {
                operations += 1;
                pending.retain(|(seq, _)| Some(*seq) != *intent);
            }
            Record::Data { .. } | Record::ReceptionErrors { .. } => {}
            Record::Loss { .. } => losses += 1,
        }
    }
    let last = lines.last();
    let ended = last.map_or_else(|| metadata.started.clone(), |line| line.time.clone());
    let elapsed_us = last.map_or(0, |line| line.elapsed_us);
    metadata.operations = operations;
    metadata.losses = losses;
    let mut session = Session {
        directory: directory.into(),
        metadata,
        transactions,
        can_logs: BTreeMap::new(),
        clock: Instant::now()
            .checked_sub(Duration::from_micros(elapsed_us))
            .unwrap_or_else(Instant::now),
        last_activity: Instant::now(),
        next: lines.len() as u64 + 1,
        dirty: true,
    };
    for (seq, request) in pending {
        let line = session.append(Record::Operation {
            intent: Some(seq),
            request,
            outcome: Outcome {
                result: Status::Unknown,
                read: String::new(),
                details: Value::Null,
                error: None,
                duration_us: None,
            },
        })?;
        lines.push(line);
    }
    session.append(Record::Loss {
        source: None,
        reason: "daemon_stopped".into(),
        amount: None,
    })?;
    session.sync()?;
    repair_write_log(directory, lines)?;
    session.metadata.state = SessionState::Interrupted;
    session.metadata.ended = Some(ended);
    write_metadata(directory, &session.metadata)
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;

    fn request() -> Request {
        Request {
            client: "test".into(),
            bus: "x/i2c".into(),
            bridge: "x".into(),
            operation: "i2c.write".into(),
            address: Some(0x76),
            written: "f427".into(),
            ..Request::default()
        }
    }

    fn done() -> Outcome {
        Outcome {
            result: Status::Ok,
            read: String::new(),
            details: Value::Null,
            error: None,
            duration_us: Some(1),
        }
    }

    #[test]
    fn a_crash_leaves_a_can_log_that_other_programs_can_read() {
        let (root, mut recorder) = setup();
        let frame = |id| Frame::new(id, &[1, 2]).expect("it is valid");
        let many = (0..500).map(|id| (1_766_492_994_123_456_789, frame(id)));
        recorder.can_frames("can0", many).expect("they are stored");
        let id = recorder.current().expect("a session opened").to_owned();
        drop(recorder);
        let path = root.path().join(&id).join("can0.log");
        let whole = fs::read_to_string(&path).expect("it exists");
        assert!(
            whole.starts_with("(1766492994.123456) can0 000#0102\n"),
            "{whole}"
        );
        fs::write(&path, format!("{whole}(1766492994.2")).expect("it is written");
        Recorder::new(root.path()).expect("it recovers");
        assert_eq!(fs::read_to_string(&path).expect("it exists"), whole);
        let metadata = format::read_metadata(&root.path().join(id)).expect("it is valid");
        assert_eq!(metadata.state, SessionState::Interrupted);
        assert_eq!(metadata.discarded_bytes, 13);
    }

    fn setup() -> (TempDir, Recorder) {
        let root = tempfile::tempdir().expect("a temporary directory");
        let recorder = Recorder::new(root.path()).expect("the directory works");
        (root, recorder)
    }

    fn lines(root: &TempDir, id: &str) -> Vec<Line> {
        let read = format::read_transactions(&root.path().join(id));
        read.expect("it is valid").0
    }

    #[test]
    fn the_first_operation_opens_an_automatic_session() {
        let (root, mut recorder) = setup();
        assert_eq!(recorder.list().expect("it lists"), []);
        recorder.operation(request(), done()).expect("it records");
        let id = recorder.current().expect("there is a session").to_owned();
        assert_eq!(lines(&root, &id).len(), 1);
        recorder.operation(request(), done()).expect("it records");
        assert_eq!(recorder.list().expect("it lists").len(), 1);
    }

    #[test]
    fn a_named_session_replaces_an_automatic_one_but_not_another() {
        let (root, mut recorder) = setup();
        recorder.operation(request(), done()).expect("it records");
        let named = recorder.open("Client A").expect("it opens");
        recorder.operation(request(), done()).expect("it records");
        assert_eq!(lines(&root, &named.id).len(), 1);
        let error = recorder.open("Client B").expect_err("one is open");
        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);

        let closed = recorder.close().expect("it closes").expect("it was open");
        assert_eq!(closed.state, SessionState::Closed);
        assert_eq!(closed.operations, 1);
        assert!(!closed.ended.is_empty());
        let states: Vec<_> = recorder.list().expect("it lists");
        assert!(states.iter().all(|s| s.state == SessionState::Closed));
        assert_eq!(states.len(), 2);
    }

    #[test]
    fn an_idle_automatic_session_is_not_continued() {
        let (_root, mut recorder) = setup();
        recorder.operation(request(), done()).expect("it records");
        let first = recorder.current().map(str::to_owned);
        let session = recorder.current.as_mut().expect("it is open");
        session.last_activity = Instant::now()
            .checked_sub(IDLE + Duration::from_secs(1))
            .expect("the computer has been on for a while");
        recorder.operation(request(), done()).expect("it records");
        assert_ne!(recorder.current().map(str::to_owned), first);
    }

    #[test]
    fn a_crash_leaves_an_unknown_outcome_and_every_complete_line() {
        let (root, mut recorder) = setup();
        let intent = recorder.intent(request()).expect("it records");
        recorder.result(intent, done()).expect("it records");
        let _never_finished = recorder.intent(request()).expect("it records");
        let id = recorder.current().expect("it is open").to_owned();
        drop(recorder);
        let path = root.path().join(&id).join(TRANSACTIONS);
        let mut file = OpenOptions::new().append(true).open(path).expect("open");
        file.write_all(b"{\"seq\":4,\"ti").expect("half a line");

        let recorder = Recorder::new(root.path()).expect("it recovers");
        let session = &recorder.list().expect("it lists")[0];
        assert_eq!(session.state, SessionState::Interrupted);
        assert_eq!((session.operations, session.losses), (2, 1));
        let lines = lines(&root, &id);
        assert_eq!(lines.len(), 5);
        assert!(matches!(
            &lines[3].record,
            Record::Operation { intent: Some(3), outcome, .. }
                if outcome.result == Status::Unknown
        ));
        let metadata = format::read_metadata(&root.path().join(&id)).expect("it is valid");
        assert_eq!(metadata.discarded_bytes, 12);

        let log = fs::read_to_string(root.path().join(&id).join(WRITES)).expect("it exists");
        let log: Vec<_> = log.lines().collect();
        assert_eq!(log.len(), 2);
        assert!(log[0].contains(" #1 ") && log[0].ends_with("result=ok"));
        assert!(log[1].contains(" #3 ") && log[1].ends_with("result=unknown"));

        // Starting again changes nothing.
        let again = Recorder::new(root.path()).expect("it works");
        assert_eq!(again.list().expect("it lists")[0], *session);
    }

    #[test]
    fn an_unreadable_session_is_listed_and_left_alone() {
        let (root, _) = setup();
        let directory = root.path().join("20300101-000000");
        fs::create_dir(&directory).expect("it is created");
        fs::write(directory.join(METADATA), "format = 99\n").expect("it is written");
        let recorder = Recorder::new(root.path()).expect("it starts anyway");
        let session = &recorder.list().expect("it lists")[0];
        assert_eq!(session.state, SessionState::Unreadable);
        assert!(session.name.contains("format 99"));
        let text = fs::read_to_string(directory.join(METADATA)).expect("it is there");
        assert_eq!(text, "format = 99\n");
    }

    #[test]
    fn missing_data_is_recorded_only_in_an_open_session() {
        let (root, mut recorder) = setup();
        recorder
            .loss(Some("x"), "bridge_disconnected", None)
            .expect("no effect");
        assert_eq!(recorder.current(), None);
        recorder.open("").expect("it opens");
        recorder
            .loss(Some("x"), "bridge_disconnected", None)
            .expect("it records");
        let id = recorder.current().expect("it is open").to_owned();
        assert!(matches!(
            &lines(&root, &id)[0].record,
            Record::Loss { amount: None, .. }
        ));
    }
}
