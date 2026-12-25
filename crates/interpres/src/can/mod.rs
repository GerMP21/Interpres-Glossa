// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Listening to CAN. Two independent barriers keep the bus untouched: the
//! controller is confirmed in listen-only mode, in which it does not even
//! acknowledge frames, and nothing here can send one.

mod kernel;

use std::{
    io,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use interpres_client::{CanActivity, CanPort, CanStatistics, TimeSource};
use interpres_decoders::can::{Frame, Statistics};
use serde_json::{Value, json};

pub use kernel::KernelInterface;

use crate::{
    live::{Batch, Feed, Item, Store},
    operations::{Operator, Recorded},
    sessions::format::{Outcome, Request, Status},
};

/// Longest configuration of an interface.
pub const LIMIT: Duration = Duration::from_secs(5);
/// Speeds of classic CAN, in bits per second.
pub const BITRATES: std::ops::RangeInclusive<u32> = 5_000..=1_000_000;
/// Difference with the requested speed that a receiver still tolerates, in
/// thousandths.
const TOLERANCE: u32 = 5;
/// How often the listen-only mode is confirmed again.
const CONFIRMATION: Duration = Duration::from_millis(500);
/// Longest wait for a frame, so that a capture can be stopped.
const WAIT: Duration = Duration::from_millis(100);
/// Frames of one batch.
const BATCH: usize = 256;

/// What the kernel says about an interface.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct State {
    pub up: bool,
    /// Missing if the driver does not say which modes it has.
    pub announces_listen_only: Option<bool>,
    pub listen_only: bool,
    pub bitrate: Option<u32>,
}

/// A frame with its times.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Received {
    pub frame: Frame,
    /// Clock of the system, in nanoseconds since 1970.
    pub system_ns: u64,
    /// Clock of the adapter, which starts at any moment.
    pub adapter_ns: Option<u64>,
}

/// A CAN interface. There is no operation to send, on purpose.
pub trait Interface: Send + Sync {
    /// # Errors
    ///
    /// Fails if the interface no longer exists.
    fn state(&self) -> io::Result<State>;

    /// Sets the speed and the listen-only mode in a single request. The interface
    /// must be down.
    ///
    /// # Errors
    ///
    /// Fails if the driver does not accept it.
    fn configure(&self, bitrate: u32) -> io::Result<()>;

    /// # Errors
    ///
    /// Fails if the kernel does not allow it.
    fn bring_up(&self) -> io::Result<()>;

    /// # Errors
    ///
    /// Fails if the kernel does not allow it.
    fn bring_down(&self) -> io::Result<()>;

    /// # Errors
    ///
    /// Fails if the interface cannot be listened to.
    fn receiver(&self) -> io::Result<Box<dyn Receiver>>;
}

/// The only access to the frames of an interface.
pub trait Receiver: Send {
    /// Waits for a frame, up to `wait`.
    ///
    /// # Errors
    ///
    /// Fails if the interface goes down or disappears.
    fn receive(&mut self, wait: Duration) -> io::Result<Option<Received>>;

    /// Frames that the kernel discarded since the last call.
    fn lost(&mut self) -> u64;

    fn time_source(&self) -> TimeSource;
}

/// An interface that is confirmed in listen-only mode. It goes down when this is
/// dropped.
pub struct Listening {
    interface: Arc<dyn Interface>,
    receiver: Box<dyn Receiver>,
    pub port: CanPort,
}

impl Drop for Listening {
    fn drop(&mut self) {
        // If the bridge was disconnected there is nothing to bring down.
        let _ = self.interface.bring_down();
    }
}

impl Recorded for Listening {
    fn details(&self) -> Value {
        details(&self.port)
    }
}

/// What the session says about a capture.
#[must_use]
pub fn details(port: &CanPort) -> Value {
    json!({
        "bitrate": port.bitrate,
        "mode": "listen-only",
        "time_source": port.time_source,
        "file": format!("{}.log", port.interface),
    })
}

fn refuse(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::Unsupported, message.into())
}

/// Checks everything that must be true while listening.
fn confirm(state: State, bitrate: u32) -> io::Result<u32> {
    if state.announces_listen_only != Some(true) || !state.listen_only {
        return Err(refuse(
            "The adapter did not confirm the listen-only mode, so it was not used",
        ));
    }
    let actual = state
        .bitrate
        .ok_or_else(|| refuse("The adapter does not say its speed"))?;
    if actual.abs_diff(bitrate) > bitrate / 1000 * TOLERANCE {
        return Err(refuse(format!(
            "The adapter would use {actual} bit/s instead of {bitrate}"
        )));
    }
    Ok(actual)
}

/// Prepares an interface and starts to listen.
///
/// # Errors
///
/// Fails if the adapter does not announce and confirm the listen-only mode, or
/// does not have the speed. In that case the interface stays down.
pub fn open(interface: Arc<dyn Interface>, name: &str, bitrate: u32) -> io::Result<Listening> {
    if !BITRATES.contains(&bitrate) {
        return Err(refuse("CAN works between 5000 and 1000000 bit/s"));
    }
    let state = interface.state()?;
    if state.announces_listen_only != Some(true) {
        return Err(refuse(
            "This adapter does not announce a listen-only mode, so it could disturb the bus. \
             It was not opened",
        ));
    }
    if state.up {
        interface.bring_down()?;
    }
    let result = listen(&*interface, bitrate);
    match result {
        Ok((receiver, bitrate)) => Ok(Listening {
            port: CanPort {
                interface: name.into(),
                bitrate,
                time_source: receiver.time_source(),
                reminder: String::new(),
            },
            interface,
            receiver,
        }),
        Err(error) => {
            let _ = interface.bring_down();
            Err(error)
        }
    }
}

fn listen(interface: &dyn Interface, bitrate: u32) -> io::Result<(Box<dyn Receiver>, u32)> {
    interface.configure(bitrate)?;
    // Accepting a request does not prove that it was applied.
    let state = interface.state()?;
    confirm(state, bitrate)?;
    if state.up {
        return Err(refuse(
            "Another program is using this interface, so it was not opened",
        ));
    }
    interface.bring_up()?;
    let actual = confirm(interface.state()?, bitrate)?;
    Ok((interface.receiver()?, actual))
}

/// What was received since a capture started. It outlives the capture.
#[derive(Clone)]
pub struct Totals(Arc<Mutex<Inner>>);

struct Inner {
    statistics: Statistics,
    lost: u64,
    source: TimeSource,
}

impl Totals {
    #[must_use]
    pub fn new(source: TimeSource) -> Self {
        Self(Arc::new(Mutex::new(Inner {
            statistics: Statistics::default(),
            lost: 0,
            source,
        })))
    }

    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn update(&self, batch: &Batch, frames: &[Frame]) {
        let mut inner = self.inner();
        inner.lost += batch.lost;
        for (item, frame) in batch.items.iter().zip(frames) {
            inner.statistics.add(item.time_ns, frame);
        }
    }

    /// The summary at this moment.
    #[must_use]
    pub fn summary(&self) -> CanStatistics {
        let inner = self.inner();
        let now = now_ns();
        let activity = |activity: &interpres_decoders::can::Activity| CanActivity {
            id: activity.last.id(),
            extended: activity.last.is_extended(),
            count: activity.count,
            period_us: activity.period_ns().unwrap_or_default() / 1000,
            age_us: now.saturating_sub(activity.last_ns) / 1000,
            remote: activity.last.is_remote(),
            data: activity.last.data().into(),
        };
        CanStatistics {
            frames: inner.statistics.frames(),
            errors: inner.statistics.errors(),
            lost: inner.lost,
            unlisted: inner.statistics.unlisted(),
            time_source: inner.source,
            ids: inner.statistics.activities().map(activity).collect(),
        }
    }
}

/// Nanoseconds since 1970.
#[must_use]
pub fn now_ns() -> u64 {
    let elapsed = SystemTime::now().duration_since(UNIX_EPOCH);
    elapsed.map_or(0, |time| u64::try_from(time.as_nanos()).unwrap_or(u64::MAX))
}

/// Delivers frames while the interface stays in listen-only mode.
pub struct Reception {
    listening: Listening,
    totals: Totals,
    confirmed: Instant,
    /// What to add to the adapter's clock to obtain the system's one.
    offset: Option<i128>,
}

impl Reception {
    #[must_use]
    pub fn new(listening: Listening, totals: Totals) -> Self {
        Self {
            listening,
            totals,
            confirmed: Instant::now(),
            offset: None,
        }
    }

    /// Intervals come from the adapter if it has a clock, and the date always
    /// comes from the system.
    fn time(&mut self, received: &Received) -> u64 {
        let Some(adapter) = received
            .adapter_ns
            .filter(|_| self.listening.port.time_source == TimeSource::Adapter)
        else {
            return received.system_ns;
        };
        let adapter = i128::from(adapter);
        let offset = *self
            .offset
            .get_or_insert(i128::from(received.system_ns) - adapter);
        u64::try_from(adapter + offset).unwrap_or(received.system_ns)
    }

    fn confirm(&mut self) -> io::Result<()> {
        if self.confirmed.elapsed() < CONFIRMATION {
            return Ok(());
        }
        let state = self.listening.interface.state()?;
        if !state.listen_only || !state.up {
            return Err(io::Error::other(
                "another program changed the interface, which may no longer be in listen-only \
                 mode; it was brought down",
            ));
        }
        self.confirmed = Instant::now();
        Ok(())
    }
}

impl Feed for Reception {
    fn read(&mut self) -> io::Result<Batch> {
        self.confirm()?;
        let mut batch = Batch::default();
        let mut frames = Vec::new();
        let mut wait = WAIT;
        while frames.len() < BATCH
            && let Some(received) = self.listening.receiver.receive(wait)?
        {
            wait = Duration::ZERO;
            batch.lost_unknown |= received.frame.controller_overflowed();
            batch.items.push(Item {
                time_ns: self.time(&received),
                data: received.frame.encode(),
            });
            frames.push(received.frame);
        }
        batch.lost = self.listening.receiver.lost();
        self.totals.update(&batch, &frames);
        Ok(batch)
    }
}

/// Records a capture in the current session, with the frames in a `candump` log.
pub struct Recording {
    operator: Operator,
    /// Repeated in every session that the capture reaches.
    request: Request,
    port: CanPort,
    session: String,
    totals: Totals,
}

impl Recording {
    #[must_use]
    pub fn new(
        operator: Operator,
        request: Request,
        port: CanPort,
        session: String,
        totals: Totals,
    ) -> Self {
        Self {
            operator,
            request,
            port,
            session,
            totals,
        }
    }
}

fn done(details: Value) -> Outcome {
    Outcome {
        result: Status::Ok,
        read: String::new(),
        details,
        error: None,
        duration_us: None,
    }
}

impl Store for Recording {
    fn store(&mut self, batch: &Batch, dropped: u64) -> io::Result<()> {
        let bus = self.request.bus.clone();
        self.operator.recorder_now(|recorder| {
            // The user can close a session while the capture goes on.
            let session = recorder.prepare()?.to_owned();
            if session != self.session {
                recorder.operation(self.request.clone(), done(details(&self.port)))?;
                self.session = session;
            }
            if dropped > 0 {
                recorder.loss(Some(&bus), "disk_too_slow", Some(dropped))?;
            }
            if batch.lost > 0 {
                recorder.loss(Some(&bus), "overrun", Some(batch.lost))?;
            }
            if batch.lost_unknown {
                recorder.loss(Some(&bus), "adapter_overrun", None)?;
            }
            let frames = batch.items.iter().filter_map(|item| {
                let frame = Frame::decode(&item.data)?;
                Some((item.time_ns, frame))
            });
            recorder.can_frames(&self.port.interface, frames)
        })
    }

    fn end(&mut self, reason: &str) -> io::Result<()> {
        let request = Request {
            operation: "can.stop".into(),
            parameters: Value::Null,
            ..self.request.clone()
        };
        let totals = self.totals.summary();
        let details = json!({
            "reason": reason,
            "frames": totals.frames,
            "errors": totals.errors,
            "lost": totals.lost,
        });
        self.operator
            .recorder_now(|recorder| recorder.operation(request, done(details)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::CanBus;

    fn open_at(bus: &CanBus, bitrate: u32) -> io::Result<Listening> {
        open(bus.interface(), "can0", bitrate)
    }

    fn refused(bus: &CanBus) -> String {
        let error = open_at(bus, 250_000).err().expect("it is refused");
        assert_eq!(error.kind(), io::ErrorKind::Unsupported);
        assert!(!bus.is_up(), "a refused interface stays down");
        error.to_string()
    }

    #[test]
    fn the_mode_is_confirmed_before_and_after_going_up() {
        let bus = CanBus::new();
        let listening = open_at(&bus, 250_000).expect("it opens");
        assert_eq!(
            bus.log(),
            [
                "state",
                "configure 250000",
                "state",
                "up",
                "state",
                "receive"
            ]
        );
        assert_eq!(listening.port.bitrate, 250_000);
        assert!(bus.is_up());
        drop(listening);
        assert!(!bus.is_up());
    }

    #[test]
    fn an_interface_that_was_up_is_configured_again() {
        let bus = CanBus::new();
        bus.leave_up_in_normal_mode();
        let _listening = open_at(&bus, 250_000).expect("it opens");
        assert_eq!(bus.log()[..3], ["state", "down", "configure 250000"]);
    }

    #[test]
    fn adapters_without_a_confirmed_mode_are_refused() {
        // What a `vcan` interface and an old driver answer.
        for announced in [None, Some(false)] {
            let bus = CanBus::new();
            bus.announce(announced);
            assert!(refused(&bus).contains("does not announce"));
            assert_eq!(bus.log()[0], "state");
            assert!(!bus.log().iter().any(|step| step.starts_with("configure")));
        }
        let bus = CanBus::new();
        bus.ignore_the_mode();
        assert!(refused(&bus).contains("did not confirm"));
        assert!(!bus.log().contains(&"up".to_owned()));
    }

    #[test]
    fn a_wrong_speed_is_refused() {
        let bus = CanBus::new();
        bus.force_bitrate(200_000);
        assert!(refused(&bus).contains("200000"));
        let bus = CanBus::new();
        bus.force_bitrate(250_500);
        assert_eq!(open_at(&bus, 250_000).expect("close").port.bitrate, 250_500);
        assert!(open_at(&CanBus::new(), 2_000_000).is_err());
    }

    fn reception(bus: &CanBus) -> Reception {
        let listening = open_at(bus, 250_000).expect("it opens");
        let totals = Totals::new(listening.port.time_source);
        Reception::new(listening, totals)
    }

    #[test]
    fn losing_the_mode_ends_the_capture_and_brings_it_down() {
        let bus = CanBus::new();
        let mut reception = reception(&bus);
        assert!(reception.read().expect("it works").is_empty());
        bus.leave_up_in_normal_mode();
        let start = Instant::now();
        let error = loop {
            assert!(start.elapsed() < Duration::from_secs(5));
            if let Err(error) = reception.read() {
                break error;
            }
        };
        assert!(error.to_string().contains("listen-only"), "{error}");
        drop(reception);
        assert!(!bus.is_up());
    }

    #[test]
    fn every_kind_of_frame_arrives_with_its_losses() {
        let bus = CanBus::new();
        let mut reception = reception(&bus);
        for line in [
            "123#0102",
            "18FEF100#FF",
            "123#R4",
            "20000004#0001000000000000",
        ] {
            bus.send(line);
        }
        bus.lose(12);
        let batch = reception.read().expect("it works");
        let frames: Vec<_> = batch
            .items
            .iter()
            .map(|item| Frame::decode(&item.data).expect("it is valid").text())
            .collect();
        assert_eq!(
            frames,
            [
                "123#0102",
                "18FEF100#FF",
                "123#R4",
                "20000004#0001000000000000"
            ]
        );
        assert_eq!((batch.lost, batch.lost_unknown), (12, true));
        let summary = reception.totals.summary();
        assert_eq!((summary.frames, summary.errors, summary.lost), (3, 1, 12));
    }

    #[test]
    fn the_adapter_gives_the_intervals_and_the_system_the_date() {
        let bus = CanBus::new();
        bus.use_adapter_clock();
        let mut reception = reception(&bus);
        assert_eq!(reception.listening.port.time_source, TimeSource::Adapter);
        let before = now_ns();
        for adapter_ns in [1_000, 251_000, 501_000] {
            bus.send_at("100#", adapter_ns);
        }
        let batch = reception.read().expect("it works");
        let times: Vec<_> = batch.items.iter().map(|item| item.time_ns).collect();
        assert!(times[0] >= before && times[0] <= now_ns());
        assert_eq!([times[1] - times[0], times[2] - times[1]], [250_000; 2]);
    }

    /// Second barrier: the library can send, so its use is reviewed here.
    #[test]
    fn nothing_in_the_code_can_send_a_frame() {
        let sources = [
            include_str!("mod.rs"),
            include_str!("kernel.rs"),
            include_str!("../service/can.rs"),
        ];
        // Written in parts, so that this list does not match itself.
        let forbidden = [
            ["write_", "frame"],
            ["trans", "mit("],
            ["send", "msg"],
            ["send", "to("],
            [".write", "("],
            [".write_", "all("],
            ["io::", "Write"],
            ["embedded_", "can"],
        ];
        for source in sources {
            for parts in forbidden {
                assert!(!source.contains(&parts.concat()), "{}", parts.concat());
            }
        }
        // The socket of the library never leaves its module.
        assert_eq!(sources[1].matches(&["Can", "Socket"].concat()).count(), 2);
        assert!(!sources[0].contains(&["Can", "Socket"].concat()));
    }
}
