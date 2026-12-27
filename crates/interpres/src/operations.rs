// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The only way to operate a bus: everything that passes here is recorded.

use std::{
    fs::File,
    io,
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

use interpres_client::{ApiError, ErrorCode};
use serde_json::Value;

#[cfg(feature = "ble")]
use crate::authorization::SubscriptionPermit;
use crate::{
    authorization::WritePermit,
    bridges::Bridge,
    failures,
    sessions::{
        Intent, Recorder,
        format::{ErrorRecord, Outcome, Request, Status, hex},
    },
    worker::Worker,
};

/// What an operation obtained, in the form that is recorded.
pub trait Recorded {
    fn read(&self) -> &[u8] {
        &[]
    }

    fn details(&self) -> Value {
        Value::Null
    }
}

impl Recorded for () {}

impl Recorded for Vec<u8> {
    fn read(&self) -> &[u8] {
        self
    }
}

/// Runs and records operations.
#[derive(Clone)]
pub struct Operator {
    recorder: Arc<Mutex<Recorder>>,
}

impl Operator {
    #[must_use]
    pub fn new(recorder: Recorder) -> Self {
        Self {
            recorder: Arc::new(Mutex::new(recorder)),
        }
    }

    /// Uses the recorder without stopping the rest of the daemon, since the disk
    /// can be slow.
    ///
    /// # Errors
    ///
    /// Passes on the error of `action`.
    pub async fn recorder<T: Send + 'static>(
        &self,
        action: impl FnOnce(&mut Recorder) -> io::Result<T> + Send + 'static,
    ) -> io::Result<T> {
        let operator = self.clone();
        tokio::task::spawn_blocking(move || operator.recorder_now(action))
            .await
            .map_err(io::Error::other)?
    }

    /// The same, for the threads that can wait for the disk.
    ///
    /// # Errors
    ///
    /// Passes on the error of `action`.
    pub fn recorder_now<T>(
        &self,
        action: impl FnOnce(&mut Recorder) -> io::Result<T>,
    ) -> io::Result<T> {
        action(&mut self.recorder.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// Leaves a bus in its safe state. It runs even if it cannot be recorded, and
    /// needs no permission because it only undoes what was permitted.
    ///
    /// # Errors
    ///
    /// Fails if the bus could not be left in its safe state.
    pub async fn make_safe<D: 'static, T: Recorded + Send + 'static>(
        &self,
        worker: &Worker<D>,
        bridge: &Bridge,
        limit: Duration,
        request: Request,
        operation: impl FnOnce(&mut D) -> io::Result<T> + Send + 'static,
    ) -> Result<T, ApiError> {
        let bus = request.bus.clone();
        let started = Instant::now();
        let result = worker.run(limit, operation).await;
        let result = result.map_err(|failure| failures::explain(&bus, bridge, limit, &failure));
        let outcome = outcome(&result, started);
        let record = move |recorder: &mut Recorder| recorder.operation(request, outcome);
        if let Err(error) = self.recorder(record).await {
            eprintln!("interpres: the release of {bus} was not recorded: {error}");
        }
        result
    }

    /// Runs an operation that does not change the circuit.
    ///
    /// # Errors
    ///
    /// Fails if nothing can be recorded, in which case the bus is not touched, or
    /// if the operation fails.
    pub async fn read<D: 'static, T: Recorded + Send + 'static>(
        &self,
        worker: &Worker<D>,
        bridge: &Bridge,
        limit: Duration,
        request: Request,
        operation: impl FnOnce(&mut D) -> io::Result<T> + Send + 'static,
    ) -> Result<T, ApiError> {
        let bus = request.bus.clone();
        self.recorder(|recorder| recorder.prepare().map(|_| ()))
            .await
            .map_err(|error| not_recorded(&bus, &error, "Nothing was sent"))?;
        let started = Instant::now();
        let result = worker.run(limit, operation).await;
        let result = result.map_err(|failure| failures::explain(&bus, bridge, limit, &failure));
        let outcome = outcome(&result, started);
        self.recorder(move |recorder| recorder.operation(request, outcome))
            .await
            .map_err(|error| not_recorded(&bus, &error, "The result was discarded"))?;
        result
    }

    /// The session where the next operation will be recorded.
    ///
    /// # Errors
    ///
    /// Fails if there is none and it cannot be created.
    pub async fn session(&self, bus: &str) -> Result<String, ApiError> {
        self.recorder(|recorder| recorder.prepare().map(str::to_owned))
            .await
            .map_err(|error| not_recorded(bus, &error, "Nothing was sent"))
    }

    /// Runs an operation that changes the circuit, once its intent is on the disk.
    /// The permit is used up, and the operation receives it as proof.
    ///
    /// # Errors
    ///
    /// Fails if the intent cannot be recorded, in which case the bus is not
    /// touched, if the operation fails, or if its result cannot be recorded.
    pub async fn write<D: 'static, T: Recorded + Send + 'static>(
        &self,
        permit: WritePermit,
        worker: &Worker<D>,
        bridge: &Bridge,
        limit: Duration,
        request: Request,
        operation: impl FnOnce(&mut D, &WritePermit) -> io::Result<T> + Send + 'static,
    ) -> Result<T, ApiError> {
        let bus = request.bus.clone();
        let intent = self.intend(&permit, request, Recorder::intent).await?;
        let operation = move |device: &mut D| operation(device, &permit);
        let started = Instant::now();
        let result = worker.run(limit, operation).await;
        let result = result.map_err(|failure| failures::explain(&bus, bridge, limit, &failure));
        let outcome = outcome(&result, started);
        self.recorder(move |recorder| recorder.result(intent, outcome))
            .await
            .map_err(|error| {
                not_recorded(
                    &bus,
                    &error,
                    "The write was sent, but its result was not stored",
                )
            })?;
        result
    }
}

impl Operator {
    /// Does something that only reads and has no thread of its own, such as asking
    /// another service.
    ///
    /// # Errors
    ///
    /// Fails if nothing can be recorded, in which case nothing is asked, or if the
    /// operation fails.
    pub async fn ask<T: Recorded>(
        &self,
        request: Request,
        action: impl Future<Output = Result<T, ApiError>>,
    ) -> Result<T, ApiError> {
        let bus = request.bus.clone();
        self.session(&bus).await?;
        let started = Instant::now();
        let result = action.await;
        let outcome = outcome(&result, started);
        self.recorder(move |recorder| recorder.operation(request, outcome))
            .await
            .map_err(|error| not_recorded(&bus, &error, "The result was discarded"))?;
        result
    }

    /// Subscribes to a characteristic, once its intent is on the disk. `action`
    /// receives the permit as proof.
    ///
    /// # Errors
    ///
    /// The same as [`Operator::change`].
    #[cfg(feature = "ble")]
    pub async fn subscribe<T: Recorded, F: Future<Output = Result<T, ApiError>>>(
        &self,
        permit: SubscriptionPermit,
        request: Request,
        action: impl FnOnce(SubscriptionPermit) -> F,
    ) -> Result<T, ApiError> {
        let intent = self.intend(permit.permit(), request.clone(), Recorder::intent);
        let intent = intent.await?;
        self.finish(intent, &request.bus, action(permit)).await
    }

    /// Changes something that has no thread of its own, once its intent is on the
    /// disk. `action` receives the permit as proof.
    ///
    /// # Errors
    ///
    /// Fails if the intent cannot be recorded, in which case nothing is sent, if the
    /// action fails, or if its result cannot be recorded.
    pub async fn change<T: Recorded, F: Future<Output = Result<T, ApiError>>>(
        &self,
        permit: WritePermit,
        request: Request,
        action: impl FnOnce(WritePermit) -> F,
    ) -> Result<T, ApiError> {
        let intent = self.intend(&permit, request.clone(), Recorder::intent);
        let intent = intent.await?;
        self.finish(intent, &request.bus, action(permit)).await
    }

    async fn finish<T: Recorded>(
        &self,
        intent: Intent,
        bus: &str,
        action: impl Future<Output = Result<T, ApiError>>,
    ) -> Result<T, ApiError> {
        let started = Instant::now();
        let result = action.await;
        let outcome = outcome(&result, started);
        self.recorder(move |recorder| recorder.result(intent, outcome))
            .await
            .map_err(|error| {
                let consequence = "It was sent, but its result was not stored";
                not_recorded(bus, &error, consequence)
            })?;
        result
    }
}

/// A copy of a memory that is in progress.
#[derive(Debug)]
#[must_use = "its result must be recorded"]
pub struct Copy {
    pub session: String,
    /// Name of its file in the session.
    pub name: String,
    pub permit: Arc<WritePermit>,
    bus: String,
    intent: Intent,
    started: Instant,
}

impl Operator {
    /// Stores the intent of something that needs a permit, with `store`.
    async fn intend<T: Send + 'static>(
        &self,
        permit: &WritePermit,
        mut request: Request,
        store: impl FnOnce(&mut Recorder, Request) -> io::Result<T> + Send + 'static,
    ) -> Result<T, ApiError> {
        let bus = request.bus.clone();
        let valid = permit.bus() == bus;
        request.voltage_mv = permit.voltage_mv();
        let session = permit.session().to_owned();
        let stored = self
            .recorder(move |recorder| {
                if !valid || recorder.current() != Some(&session) {
                    return Ok(None);
                }
                store(recorder, request).map(Some)
            })
            .await
            .map_err(|error| not_recorded(&bus, &error, "Nothing was sent"))?;
        stored.ok_or_else(|| {
            ApiError::new(
                ErrorCode::PermissionDenied,
                "The permission to write ended with its session, so nothing was sent",
                "Try again and confirm it.",
            )
            .on_bus(bus)
        })
    }

    /// Starts a copy of a memory, once its intent and its empty file are on the disk.
    /// It is one operation, although it takes many transfers.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be recorded or does not fit. Then the bus must not be touched.
    pub async fn start_copy(
        &self,
        permit: WritePermit,
        request: Request,
        size: u64,
    ) -> Result<(Copy, File), ApiError> {
        let bus = request.bus.clone();
        let store = move |recorder: &mut Recorder, request| recorder.copy(request, size);
        let (intent, name, file) = self.intend(&permit, request, store).await?;
        let copy = Copy {
            session: permit.session().to_owned(),
            name,
            permit: Arc::new(permit),
            bus,
            intent,
            started: Instant::now(),
        };
        Ok((copy, file))
    }

    /// Records how a copy ended.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be stored.
    pub async fn end_copy(
        &self,
        copy: Copy,
        details: Value,
        error: Option<&ApiError>,
    ) -> Result<(), ApiError> {
        let mut outcome = match error {
            None => outcome(&Ok(()), copy.started),
            Some(error) => outcome::<()>(&Err(error.clone()), copy.started),
        };
        outcome.details = details;
        let intent = copy.intent;
        self.recorder(move |recorder| recorder.copied(intent, outcome))
            .await
            .map_err(|error| {
                let consequence = "The memory was read, but the result was not stored";
                not_recorded(&copy.bus, &error, consequence)
            })
    }
}

/// A capture of signals that is in progress.
#[derive(Debug)]
#[must_use = "its result must be recorded"]
pub struct Signal {
    pub session: String,
    /// Name of its file in the session.
    pub name: String,
    request: Request,
    started: Instant,
}

impl Signal {
    #[must_use]
    pub fn bus(&self) -> &str {
        &self.request.bus
    }

    #[must_use]
    pub fn not_stored(&self, error: &io::Error) -> ApiError {
        not_recorded(&self.request.bus, error, "The capture was not stored")
    }
}

impl Operator {
    /// Starts a capture of at most `size` bytes, with its empty file. The kind is the
    /// start of its name and its extension. It sends nothing
    /// to the circuit, so it needs no permit.
    ///
    /// # Errors
    ///
    /// Fails if the file cannot be created or does not fit.
    pub async fn start_capture(
        &self,
        mut request: Request,
        kind: (&'static str, &'static str),
        size: u64,
    ) -> Result<(Signal, File), ApiError> {
        let bus = request.bus.clone();
        let started = self
            .recorder(move |recorder| recorder.capture(kind, size))
            .await;
        let (session, name, file) =
            started.map_err(|error| not_recorded(&bus, &error, "Nothing was captured"))?;
        request.parameters["file"] = name.as_str().into();
        let signal = Signal {
            session,
            name,
            request,
            started: Instant::now(),
        };
        Ok((signal, file))
    }

    /// Records how a capture ended, and deletes its file if it is `empty`.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be stored.
    pub async fn end_capture(
        &self,
        signal: Signal,
        details: Value,
        error: Option<&ApiError>,
        empty: bool,
    ) -> Result<(), ApiError> {
        let (operator, error) = (self.clone(), error.cloned());
        let bus = signal.request.bus.clone();
        let end = move || operator.end_capture_now(signal, details, error.as_ref(), empty);
        let ended = tokio::task::spawn_blocking(end).await;
        ended.unwrap_or_else(|error| {
            let error = io::Error::other(error);
            Err(not_recorded(&bus, &error, "The result was not stored"))
        })
    }

    /// The same, for the threads that can wait for the disk.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be stored.
    pub fn end_capture_now(
        &self,
        signal: Signal,
        details: Value,
        error: Option<&ApiError>,
        empty: bool,
    ) -> Result<(), ApiError> {
        let mut outcome = match error {
            None => outcome(&Ok(()), signal.started),
            Some(error) => outcome::<()>(&Err(error.clone()), signal.started),
        };
        outcome.details = details;
        let bus = signal.request.bus.clone();
        let (name, request) = (signal.name, signal.request);
        let discard = empty.then_some(name);
        self.recorder_now(|recorder| recorder.captured(request, outcome, discard))
            .map_err(|error| not_recorded(&bus, &error, "The result was not stored"))
    }
}

fn outcome<T: Recorded>(result: &Result<T, ApiError>, started: Instant) -> Outcome {
    let duration_us = u64::try_from(started.elapsed().as_micros()).ok();
    match result {
        Ok(value) => Outcome {
            result: Status::Ok,
            read: hex(value.read()),
            details: value.details(),
            error: None,
            duration_us,
        },
        Err(error) => Outcome {
            result: match error.code {
                ErrorCode::Timeout | ErrorCode::Disconnected | ErrorCode::Internal => {
                    Status::Unknown
                }
                _ => Status::Error,
            },
            read: String::new(),
            details: Value::Null,
            error: Some(ErrorRecord::from(error)),
            duration_us,
        },
    }
}

fn not_recorded(bus: &str, error: &io::Error, consequence: &str) -> ApiError {
    let mut result = ApiError::new(
        ErrorCode::NotRecorded,
        format!("The session could not be written: {error}. {consequence}"),
        "Free some disk space and check the sessions directory.",
    )
    .on_bus(bus);
    result.errno = error.raw_os_error();
    result
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;
    use crate::{
        bridges,
        sessions::format::{Line, Record, read_transactions},
    };

    const LIMIT: Duration = Duration::from_secs(10);

    /// Stands for a bus, and counts what reaches it.
    struct FakeBus(Arc<AtomicU32>);

    struct Setup {
        root: tempfile::TempDir,
        operator: Operator,
        worker: Worker<FakeBus>,
        sent: Arc<AtomicU32>,
    }

    fn setup_in(root: tempfile::TempDir) -> Setup {
        let sent = Arc::new(AtomicU32::new(0));
        let counter = Arc::clone(&sent);
        Setup {
            operator: Operator::new(Recorder::new(root.path()).expect("it works")),
            root,
            worker: Worker::start("test", move || Ok(FakeBus(Arc::clone(&counter))))
                .expect("the thread starts"),
            sent,
        }
    }

    fn setup() -> Setup {
        setup_in(tempfile::tempdir().expect("a temporary directory"))
    }

    fn bridge() -> &'static Bridge {
        bridges::find(0x04d8, 0x00dd).expect("it is in the table")
    }

    fn request() -> Request {
        Request {
            bus: "x/i2c".into(),
            operation: "test".into(),
            ..Request::default()
        }
    }

    impl Setup {
        async fn permit(&self, bus: &str) -> Result<WritePermit, ApiError> {
            let session = self.operator.session(bus).await?;
            Ok(WritePermit::for_tests(bus, &session))
        }

        async fn write(&self) -> Result<(), ApiError> {
            let permit = self.permit("x/i2c").await?;
            let send = |bus: &mut FakeBus, _: &WritePermit| {
                bus.0.fetch_add(1, Ordering::SeqCst);
                Ok(())
            };
            self.operator
                .write(permit, &self.worker, bridge(), LIMIT, request(), send)
                .await
        }

        async fn lines(&self) -> Vec<Line> {
            let id = self
                .operator
                .recorder(|recorder| Ok(recorder.current().map(str::to_owned)))
                .await
                .expect("it answers")
                .expect("there is a session");
            read_transactions(&self.root.path().join(id))
                .expect("it is valid")
                .0
        }
    }

    #[tokio::test]
    async fn the_intent_is_on_the_disk_before_the_write_happens() {
        let setup = setup();
        let root = setup.root.path().to_owned();
        let seen = setup.operator.write(
            setup.permit("x/i2c").await.expect("it is recorded"),
            &setup.worker,
            bridge(),
            LIMIT,
            request(),
            move |_: &mut FakeBus, _: &WritePermit| {
                // From inside the operation, the file already has its intent.
                let session = std::fs::read_dir(root)?.next().expect("a session")?;
                let (lines, _) = read_transactions(&session.path())?;
                Ok(vec![u8::try_from(lines.len()).expect("a small number")])
            },
        );
        assert_eq!(seen.await.expect("it works"), [1]);
        let lines = setup.lines().await;
        assert!(matches!(lines[0].record, Record::Intent(_)));
        assert!(matches!(
            &lines[1].record,
            Record::Operation { intent: Some(1), outcome, .. } if outcome.read == "01"
        ));
    }

    #[tokio::test]
    async fn a_failed_read_records_the_error_and_no_bytes() {
        let setup = setup();
        let result = setup.operator.read(
            &setup.worker,
            bridge(),
            LIMIT,
            request(),
            |_: &mut FakeBus| -> io::Result<Vec<u8>> { Err(io::Error::from_raw_os_error(6)) },
        );
        let error = result.await.expect_err("nobody answers");
        assert_eq!(error.code, ErrorCode::NoResponse);
        let lines = setup.lines().await;
        let Record::Operation { outcome, .. } = &lines[0].record else {
            panic!("it is an operation");
        };
        assert_eq!(outcome.result, Status::Error);
        assert_eq!(outcome.read, "");
        assert_eq!(outcome.error.as_ref().and_then(|e| e.errno), Some(6));
    }

    #[tokio::test]
    async fn a_write_that_times_out_is_recorded_as_unknown_and_not_repeated() {
        let setup = setup();
        let sent = Arc::clone(&setup.sent);
        let limit = Duration::from_millis(20);
        let result = setup.operator.write(
            setup.permit("x/i2c").await.expect("it is recorded"),
            &setup.worker,
            bridge(),
            limit,
            request(),
            move |_: &mut FakeBus, _: &WritePermit| {
                sent.fetch_add(1, Ordering::SeqCst);
                std::thread::sleep(limit * 10);
                Ok(())
            },
        );
        assert_eq!(result.await.expect_err("late").code, ErrorCode::Timeout);
        tokio::time::sleep(limit * 15).await;
        assert_eq!(setup.sent.load(Ordering::SeqCst), 1);
        let lines = setup.lines().await;
        assert_eq!(lines.len(), 2);
        assert!(matches!(
            &lines[1].record,
            Record::Operation { outcome, .. } if outcome.result == Status::Unknown
        ));
    }

    #[tokio::test]
    async fn without_a_session_directory_nothing_reaches_the_bus() {
        let setup = setup();
        std::fs::remove_dir_all(setup.root.path()).expect("it is removed");
        let error = setup.write().await.expect_err("it cannot be recorded");
        assert_eq!(error.code, ErrorCode::NotRecorded);
        assert_eq!(setup.sent.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn a_permit_is_only_valid_for_its_bus_and_session() {
        let setup = setup();
        let send = |bus: &mut FakeBus, _: &WritePermit| {
            bus.0.fetch_add(1, Ordering::SeqCst);
            Ok(())
        };
        let other_bus = setup.permit("y/i2c").await.expect("it is recorded");
        let old = setup.permit("x/i2c").await.expect("it is recorded");
        let closed = setup.operator.recorder(Recorder::close).await;
        closed.expect("it closes");
        setup.operator.session("x/i2c").await.expect("a new one");
        for permit in [other_bus, old] {
            let result = setup
                .operator
                .write(permit, &setup.worker, bridge(), LIMIT, request(), send)
                .await;
            let error = result.expect_err("it is not valid");
            assert_eq!(error.code, ErrorCode::PermissionDenied);
        }
        assert_eq!(setup.sent.load(Ordering::SeqCst), 0);
        assert!(setup.lines().await.is_empty());
    }

    /// `tests/docker/run` provides a small file system for this.
    #[tokio::test]
    #[ignore = "needs the small disk of the test container"]
    async fn a_full_disk_stops_writes_before_the_bus() {
        let root = tempfile::tempdir_in("/small").expect("the container has it");
        let setup = setup_in(root);
        setup.write().await.expect("there is space");
        assert_eq!(setup.sent.load(Ordering::SeqCst), 1);

        let filler = std::path::Path::new("/small/filler");
        let error = std::fs::write(filler, vec![0; 64 * 1024 * 1024]);
        assert_eq!(
            error.expect_err("it does not fit").kind(),
            io::ErrorKind::StorageFull
        );
        let result = setup.write().await;
        let lines = setup.lines().await;
        std::fs::remove_file(filler).expect("it is removed");

        assert_eq!(result.expect_err("no space").code, ErrorCode::NotRecorded);
        assert_eq!(setup.sent.load(Ordering::SeqCst), 1);
        assert_eq!(lines.len(), 2, "the file is still valid");
        setup.write().await.expect("there is space again");
    }
}
