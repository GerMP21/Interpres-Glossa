// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! A thread that owns an open device. Kernel calls on a bus can block and cannot
//! be cancelled, so a stuck bus costs one thread and nothing else.

use std::{
    io,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

use tokio::{
    sync::{Mutex, oneshot},
    time::timeout,
};

type Job<D> = Box<dyn FnOnce(&mut Slot<D>) + Send>;

/// Why an operation has no result.
#[derive(Debug)]
pub enum Failure {
    /// The kernel failed when opening the device or in the operation.
    Kernel(io::Error),
    /// It did not finish in time. It may still have an effect.
    TimedOut,
    /// An earlier operation has not finished, so this one was not started.
    Degraded,
    /// The thread ended by an internal error.
    Crashed,
}

struct Slot<D> {
    device: Option<D>,
    open: Box<dyn FnMut() -> io::Result<D> + Send>,
}

impl<D> Slot<D> {
    fn device(&mut self) -> io::Result<&mut D> {
        if self.device.is_none() {
            self.device = Some((self.open)()?);
        }
        self.device
            .as_mut()
            .ok_or_else(|| io::Error::other("the device is not open"))
    }
}

/// Runs operations on one device, one at a time and in order. Dropping it closes
/// the device once the current operation ends.
pub struct Worker<D> {
    jobs: Mutex<mpsc::Sender<Job<D>>>,
    /// Whether the thread is inside an operation.
    active: Arc<AtomicBool>,
    /// Whether nobody waits for the current operation any more.
    abandoned: AtomicBool,
}

impl<D: 'static> Worker<D> {
    /// Starts the thread. The device is opened by the first operation.
    ///
    /// # Errors
    ///
    /// Fails if the system cannot create a thread.
    pub fn start(
        name: &str,
        open: impl FnMut() -> io::Result<D> + Send + 'static,
    ) -> io::Result<Self> {
        let (jobs, queue) = mpsc::channel::<Job<D>>();
        let open = Box::new(open);
        thread::Builder::new().name(name.into()).spawn(move || {
            let mut slot = Slot { device: None, open };
            while let Ok(job) = queue.recv() {
                job(&mut slot);
            }
        })?;
        Ok(Self {
            jobs: Mutex::new(jobs),
            active: Arc::new(AtomicBool::new(false)),
            abandoned: AtomicBool::new(false),
        })
    }

    /// Whether an operation that timed out is still running.
    #[must_use]
    pub fn is_degraded(&self) -> bool {
        self.abandoned.load(Ordering::Acquire) && self.active.load(Ordering::Acquire)
    }

    /// Runs an operation and waits for it at most `limit`.
    ///
    /// # Errors
    ///
    /// See [`Failure`]. A late result is discarded, never delivered.
    pub async fn run<T: Send + 'static>(
        &self,
        limit: Duration,
        operation: impl FnOnce(&mut D) -> io::Result<T> + Send + 'static,
    ) -> Result<T, Failure> {
        // Held until the end: an operation waiting in the queue of the thread
        // could time out first and still run later.
        let jobs = self.jobs.lock().await;
        if self.active.load(Ordering::Acquire) {
            return Err(Failure::Degraded);
        }
        let (sender, receiver) = oneshot::channel();
        let active = Arc::clone(&self.active);
        self.active.store(true, Ordering::Release);
        self.abandoned.store(false, Ordering::Release);
        let job: Job<D> = Box::new(move |slot| {
            // Also cleared if the operation panics.
            let _finished = Finished(active);
            let result = slot.device().and_then(operation);
            drop(_finished);
            if sender.send(result).is_err() {
                eprintln!("interpres: a late result was discarded");
            }
        });
        if jobs.send(job).is_err() {
            self.active.store(false, Ordering::Release);
            return Err(Failure::Crashed);
        }
        match timeout(limit, receiver).await {
            Ok(Ok(result)) => result.map_err(Failure::Kernel),
            Ok(Err(_)) => Err(Failure::Crashed),
            Err(_) => {
                self.abandoned.store(true, Ordering::Release);
                Err(Failure::TimedOut)
            }
        }
    }
}

struct Finished(Arc<AtomicBool>);

impl Drop for Finished {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    const LIMIT: Duration = Duration::from_secs(10);
    const SHORT: Duration = Duration::from_millis(50);

    fn counter() -> Worker<u32> {
        Worker::start("test", || Ok(0)).expect("the thread starts")
    }

    #[tokio::test]
    async fn operations_share_the_open_device() {
        let worker = counter();
        for expected in 1..=3 {
            let value = worker.run(LIMIT, |count| {
                *count += 1;
                Ok(*count)
            });
            assert_eq!(value.await.expect("it works"), expected);
        }
    }

    #[tokio::test]
    async fn a_stuck_bus_does_not_affect_another() {
        let (stuck, healthy) = (counter(), counter());
        let (unblock, blocked) = mpsc::channel::<()>();
        let started = Instant::now();
        let result = stuck.run(SHORT, move |count| {
            let _ = blocked.recv();
            *count = 100;
            Ok(())
        });
        assert!(matches!(result.await, Err(Failure::TimedOut)));
        assert!(started.elapsed() < LIMIT);
        assert!(stuck.is_degraded());

        // Nothing else is sent to it, and the other one keeps working.
        let result = stuck.run(LIMIT, |_| Ok(())).await;
        assert!(matches!(result, Err(Failure::Degraded)));
        assert_eq!(healthy.run(LIMIT, |_| Ok(7)).await.expect("it works"), 7);

        // It recovers by itself when the kernel returns.
        unblock.send(()).expect("it is waiting");
        while stuck.is_degraded() {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        let value = stuck.run(LIMIT, |count| Ok(*count)).await;
        assert_eq!(value.expect("it works"), 100);
        assert!(!stuck.is_degraded());
    }

    #[tokio::test]
    async fn an_operation_that_waited_behind_a_stuck_one_never_runs() {
        let worker = Arc::new(counter());
        let (unblock, blocked) = mpsc::channel::<()>();
        let first = worker.run(SHORT, move |_| {
            let _ = blocked.recv();
            Ok(())
        });
        let second = worker.run(LIMIT, |count| {
            *count = 1;
            Ok(())
        });
        let (first, second) = tokio::join!(first, second);
        assert!(matches!(first, Err(Failure::TimedOut)));
        assert!(matches!(second, Err(Failure::Degraded)));
        unblock.send(()).expect("it is waiting");
        while worker.is_degraded() {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        let value = worker.run(LIMIT, |count| Ok(*count)).await;
        assert_eq!(value.expect("it works"), 0);
    }

    #[tokio::test]
    async fn opening_is_tried_again_after_a_failure() {
        let mut attempts = 0;
        let worker = Worker::start("test", move || {
            attempts += 1;
            if attempts == 1 {
                return Err(io::Error::from_raw_os_error(13));
            }
            Ok(attempts)
        })
        .expect("the thread starts");
        let error = worker.run(LIMIT, |_| Ok(())).await;
        assert!(matches!(error, Err(Failure::Kernel(error)) if error.raw_os_error() == Some(13)));
        assert_eq!(worker.run(LIMIT, |n| Ok(*n)).await.expect("it opens"), 2);
    }

    #[tokio::test]
    async fn a_panic_is_an_error_and_not_a_hang() {
        let worker = counter();
        let result = worker.run(LIMIT, |_| -> io::Result<()> { panic!("on purpose") });
        assert!(matches!(result.await, Err(Failure::Crashed)));
        let result = worker.run(LIMIT, |_| Ok(())).await;
        assert!(matches!(result, Err(Failure::Crashed)));
    }
}
