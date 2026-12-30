// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Continuous captures. What arrives is recorded and shown to clients by separate
//! paths, so neither a slow disk nor a slow client delays the bus.

use std::{
    collections::{BTreeMap, VecDeque},
    io,
    os::{fd::OwnedFd, unix::net},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError, Weak,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, TrySendError},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

use interpres_client::{
    EdgeEvent, EdgeRecord, LoraMessage, Losses, MAX_DATA, MAX_PACKET, RadioMessage,
    ReceptionErrors, STREAM_VERSION, StreamKind, StreamRecord,
};
use rustix::net::{AddressFamily, SocketFlags, SocketType, socketpair};
use tokio::{net::UnixDatagram, sync::Notify};

use crate::uart::now_ns;

/// Memory for each client that does not keep up.
const QUEUE_BYTES: usize = 4 * 1024 * 1024;
/// Memory that a queued record uses besides its data.
const OVERHEAD: usize = 96;
/// Clients of one capture.
const MAX_CLIENTS: usize = 16;
/// Batches that wait for the disk.
const PENDING_BATCHES: usize = 4096;
/// Time for a client to take what remains when the capture ends.
const FAREWELL: Duration = Duration::from_secs(30);

/// Something that arrived.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Item {
    /// Nanoseconds since 1970.
    pub time_ns: u64,
    pub data: Vec<u8>,
}

/// What a source delivers at once.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Batch {
    pub items: Vec<Item>,
    /// Items lost before the daemon could read them.
    pub lost: u64,
    /// Whether something else was lost and nobody knows how much.
    pub lost_unknown: bool,
    /// New totals, if there were errors.
    pub errors: Option<ReceptionErrors>,
}

impl Batch {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty() && self.lost == 0 && !self.lost_unknown && self.errors.is_none()
    }
}

/// A bus that is being listened to.
pub trait Feed: Send {
    /// Waits briefly for data. An empty batch means that nothing arrived. It must
    /// return at least every half second, so that a capture can be stopped.
    ///
    /// # Errors
    ///
    /// An error ends the capture.
    fn read(&mut self) -> io::Result<Batch>;

    /// What was still waiting when the capture ended.
    fn rest(&mut self) -> Batch {
        Batch::default()
    }
}

/// Where a capture is recorded.
pub trait Store: Send {
    /// Records a batch. `dropped` items before it, or bytes if it is a stream of
    /// them, could not wait for the disk.
    ///
    /// # Errors
    ///
    /// An error ends the capture, since nothing may happen unrecorded.
    fn store(&mut self, batch: &Batch, dropped: u64) -> io::Result<()>;

    /// Records why the capture ended, after everything else.
    ///
    /// # Errors
    ///
    /// The capture has already ended, so the error is only shown.
    fn end(&mut self, _reason: &str) -> io::Result<()> {
        Ok(())
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Queued {
    /// Nothing if it only carries the totals.
    record: Option<StreamRecord>,
    size: usize,
    source: u64,
    source_unknown: bool,
}

#[derive(Default)]
struct Waiting {
    queue: VecDeque<Arc<Queued>>,
    bytes: usize,
    /// Records discarded because the client was slow.
    discarded: u64,
    told: Losses,
    end: Option<String>,
}

#[derive(Default)]
struct Queue {
    waiting: Mutex<Waiting>,
    changed: Notify,
    ended: Notify,
    /// Whether its client also gets what is not being saved.
    whole: bool,
}

enum Next {
    Packet(Vec<u8>),
    Last(Vec<u8>),
    Nothing,
}

impl Queue {
    /// Never waits for the client: the oldest records make room.
    fn push(&self, queued: &Arc<Queued>, limit: usize) {
        let mut waiting = lock(&self.waiting);
        waiting.bytes += queued.size;
        waiting.queue.push_back(Arc::clone(queued));
        while waiting.bytes > limit
            && waiting.queue.len() > 1
            && let Some(oldest) = waiting.queue.pop_front()
        {
            waiting.bytes -= oldest.size;
            let data = matches!(oldest.record, Some(StreamRecord::Data { .. }));
            waiting.discarded += u64::from(data);
        }
        drop(waiting);
        self.changed.notify_one();
    }

    fn end(&self, reason: &str) {
        lock(&self.waiting).end = Some(reason.into());
        self.changed.notify_one();
        self.ended.notify_one();
    }

    /// As many records as fit in a packet. Losses go before what follows them.
    fn next(&self) -> Next {
        let mut waiting = lock(&self.waiting);
        let mut packet = Vec::new();
        while let Some(queued) = waiting.queue.front().cloned() {
            // Room for the totals too.
            if packet.len() + queued.size + OVERHEAD > MAX_PACKET && !packet.is_empty() {
                break;
            }
            waiting.queue.pop_front();
            waiting.bytes -= queued.size;
            let losses = Losses {
                client: waiting.discarded,
                source: queued.source,
                source_unknown: queued.source_unknown,
            };
            if losses != waiting.told {
                waiting.told = losses;
                StreamRecord::Loss(losses).encode(&mut packet);
            }
            if let Some(record) = &queued.record {
                record.encode(&mut packet);
            }
        }
        if !packet.is_empty() {
            return Next::Packet(packet);
        }
        match &waiting.end {
            Some(reason) => {
                let reason = reason.clone();
                StreamRecord::End { reason }.encode(&mut packet);
                Next::Last(packet)
            }
            None => Next::Nothing,
        }
    }
}

struct Clients {
    queues: Vec<Weak<Queue>>,
    sequence: u64,
    /// The same, counting only what is being saved.
    saved: u64,
    source: u64,
    source_unknown: bool,
    ended: bool,
}

/// Gives what arrives on a bus to every client that asked for it.
struct Channel {
    bus: String,
    /// Nanoseconds since 1970 when it started.
    number: u64,
    kind: StreamKind,
    limit: usize,
    clients: Mutex<Clients>,
}

impl Channel {
    fn publish(&self, batch: &Batch) {
        let mut clients = lock(&self.clients);
        clients.source += batch.lost;
        clients.source_unknown |= batch.lost_unknown;
        let mut records: Vec<_> = Vec::with_capacity(batch.items.len().max(1));
        for item in &batch.items {
            // A message without content is still a message.
            let empty = item.data.is_empty().then_some(&[][..]);
            // The data of a message belongs to its source, and a sweep is only useful
            // whole, so they are never divided.
            let largest = match self.kind {
                StreamKind::Network | StreamKind::Spectrum => usize::MAX,
                _ => MAX_DATA,
            };
            // Sensors of other people are only for who listens to them.
            let shared = match self.kind {
                StreamKind::RadioSensors => {
                    RadioMessage::decode(&item.data).is_ok_and(|message| message.is_saved())
                }
                StreamKind::LoraSensors => {
                    LoraMessage::decode(&item.data).is_ok_and(|message| message.is_shared())
                }
                _ => true,
            };
            for data in item.data.chunks(largest).chain(empty) {
                let record = |sequence| StreamRecord::Data {
                    sequence,
                    time_ns: item.time_ns,
                    data: data.to_vec(),
                };
                let saved = shared.then(|| record(clients.saved));
                records.push((Some(record(clients.sequence)), saved));
                clients.sequence += 1;
                clients.saved += u64::from(shared);
            }
        }
        if let Some(errors) = batch.errors {
            let errors = Some(StreamRecord::Errors(errors));
            records.push((errors.clone(), errors));
        }
        if records.is_empty() {
            records.push((None, None));
        }
        for (record, saved) in records {
            let size = match &record {
                Some(StreamRecord::Data { data, .. }) => data.len() + OVERHEAD,
                _ => OVERHEAD,
            };
            let (source, source_unknown) = (clients.source, clients.source_unknown);
            let queued = |record| {
                Arc::new(Queued {
                    record,
                    size,
                    source,
                    source_unknown,
                })
            };
            let (queued, saved) = (queued(record), queued(saved));
            clients.queues.retain(|queue| {
                let queue = queue.upgrade();
                if let Some(queue) = &queue {
                    queue.push(if queue.whole { &queued } else { &saved }, self.limit);
                }
                queue.is_some()
            });
        }
    }

    fn end(&self, reason: &str) {
        let mut clients = lock(&self.clients);
        clients.ended = true;
        for queue in clients.queues.drain(..).filter_map(|q| q.upgrade()) {
            queue.end(reason);
        }
    }

    /// The stream of a new client, and the number of its first record.
    fn subscribe(&self, whole: bool) -> io::Result<(OwnedFd, u64)> {
        let mut clients = lock(&self.clients);
        clients.queues.retain(|queue| queue.strong_count() > 0);
        if clients.ended {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "the capture just ended",
            ));
        }
        if clients.queues.len() >= MAX_CLIENTS {
            return Err(io::Error::other("too many programs show this capture"));
        }
        let (ours, theirs) = socketpair(
            AddressFamily::UNIX,
            SocketType::SEQPACKET,
            SocketFlags::CLOEXEC | SocketFlags::NONBLOCK,
            None,
        )?;
        let ours = UnixDatagram::from_std(net::UnixDatagram::from(ours))?;
        let queue = Arc::new(Queue {
            whole,
            ..Queue::default()
        });
        // Earlier losses are not of this client, but they are of this capture.
        clients.queues.push(Arc::downgrade(&queue));
        let mut hello = Vec::new();
        StreamRecord::Hello {
            version: STREAM_VERSION,
            kind: self.kind,
            bus: self.bus.clone(),
        }
        .encode(&mut hello);
        tokio::spawn(async move {
            let late = async {
                queue.ended.notified().await;
                tokio::time::sleep(FAREWELL).await;
            };
            tokio::select! {
                // A client that leaves is not an error.
                _ = deliver(&queue, &ours, hello) => {}
                () = late => {}
            }
        });
        let sequence = if whole {
            clients.sequence
        } else {
            clients.saved
        };
        Ok((theirs, sequence))
    }
}

/// A capture that someone else started.
pub struct Followed {
    pub capture: u64,
    pub sequence: u64,
    pub socket: OwnedFd,
}

async fn deliver(queue: &Queue, socket: &UnixDatagram, hello: Vec<u8>) -> io::Result<()> {
    let mut packet = hello;
    let mut nothing = [0; 1];
    loop {
        socket.send(&packet).await?;
        packet = loop {
            match queue.next() {
                Next::Packet(packet) => break packet,
                Next::Last(packet) => {
                    socket.send(&packet).await?;
                    return Ok(());
                }
                Next::Nothing => tokio::select! {
                    () = queue.changed.notified() => {}
                    // Clients send nothing, so this means that it left.
                    _ = socket.recv(&mut nothing) => return Ok(()),
                },
            }
        };
    }
}

/// The captures in progress.
#[derive(Clone, Default)]
pub struct Captures(Arc<Mutex<BTreeMap<String, Capture>>>);

struct Capture {
    channel: Arc<Channel>,
    stop: Arc<AtomicBool>,
    reader: JoinHandle<()>,
}

impl Captures {
    /// Starts to listen. The caller must have the bus. Returns the stream of the
    /// first client, which misses nothing.
    ///
    /// # Errors
    ///
    /// Fails if the bus is already being captured or there are no threads left.
    pub fn start(
        &self,
        bus: &str,
        kind: StreamKind,
        feed: impl Feed + 'static,
        store: impl Store + 'static,
    ) -> io::Result<OwnedFd> {
        self.start_with(bus, kind, feed, store, QUEUE_BYTES)
    }

    fn start_with(
        &self,
        bus: &str,
        kind: StreamKind,
        feed: impl Feed + 'static,
        store: impl Store + 'static,
        limit: usize,
    ) -> io::Result<OwnedFd> {
        let mut captures = lock(&self.0);
        if captures.get(bus).is_some_and(|c| !c.reader.is_finished()) {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "it is already being captured",
            ));
        }
        let channel = Arc::new(Channel {
            bus: bus.into(),
            number: now_ns(),
            kind,
            limit,
            clients: Mutex::new(Clients {
                queues: Vec::new(),
                sequence: 0,
                saved: 0,
                source: 0,
                source_unknown: false,
                ended: false,
            }),
        });
        let (first, _) = channel.subscribe(true)?;
        let stop = Arc::new(AtomicBool::new(false));
        let thread_channel = Arc::clone(&channel);
        let thread_stop = Arc::clone(&stop);
        let reader = thread::Builder::new()
            .name(format!("capture {bus}"))
            .spawn(move || {
                let channel = EndOnDrop(thread_channel);
                let reason = capture(&channel.0, &thread_stop, feed, store);
                channel.0.end(&reason);
            })?;
        let capture = Capture {
            channel,
            stop,
            reader,
        };
        captures.insert(bus.into(), capture);
        Ok(first)
    }

    /// Whether something is listening to a bus.
    #[must_use]
    pub fn is_active(&self, bus: &str) -> bool {
        lock(&self.0)
            .get(bus)
            .is_some_and(|capture| !capture.reader.is_finished())
    }

    /// Stops listening, and returns once everything is recorded.
    pub async fn stop(&self, bus: &str) {
        let capture = lock(&self.0).remove(bus);
        if let Some(capture) = capture {
            capture.stop.store(true, Ordering::Release);
            let _ = tokio::task::spawn_blocking(move || capture.reader.join()).await;
        }
    }

    /// Gives a client its own stream, or nothing if the bus is not captured. One that is
    /// not `whole` lacks the radio sensors and LoRa nodes that are not being saved.
    ///
    /// # Errors
    ///
    /// Fails if there are too many clients or no descriptors left.
    pub fn subscribe(&self, bus: &str, whole: bool) -> io::Result<Option<OwnedFd>> {
        let followed = self.follow_with(bus, whole)?;
        Ok(followed.map(|followed| followed.socket))
    }

    /// The same as [`Captures::subscribe`], for another computer, which may have to
    /// return and only gets what is being saved.
    ///
    /// # Errors
    ///
    /// Fails if there are too many clients or no descriptors left.
    pub fn follow(&self, bus: &str) -> io::Result<Option<Followed>> {
        self.follow_with(bus, false)
    }

    fn follow_with(&self, bus: &str, whole: bool) -> io::Result<Option<Followed>> {
        let captures = lock(&self.0);
        let Some(capture) = captures.get(bus) else {
            return Ok(None);
        };
        match capture.channel.subscribe(whole) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
            Ok((socket, sequence)) => Ok(Some(Followed {
                capture: capture.channel.number,
                sequence,
                socket,
            })),
        }
    }

    /// Every bus that is being captured, with the kind and the number of the capture.
    #[must_use]
    pub fn active(&self) -> Vec<(String, StreamKind, u64)> {
        let captures = lock(&self.0);
        let active = captures.iter().filter(|(_, c)| !c.reader.is_finished());
        active
            .map(|(bus, c)| (bus.clone(), c.channel.kind, c.channel.number))
            .collect()
    }
}

/// Clients must know that a capture ended even if its thread panics.
struct EndOnDrop(Arc<Channel>);

impl Drop for EndOnDrop {
    fn drop(&mut self) {
        self.0.end("an internal error of the daemon");
    }
}

/// Reads until it is stopped or fails, and returns why.
fn capture(
    channel: &Channel,
    stop: &AtomicBool,
    mut feed: impl Feed,
    mut store: impl Store + 'static,
) -> String {
    let (batches, queue) = mpsc::sync_channel::<(Arc<Batch>, u64)>(PENDING_BATCHES);
    let writer = thread::Builder::new()
        .name("capture disk".into())
        .spawn(move || {
            queue
                .into_iter()
                .try_for_each(|(batch, dropped)| store.store(&batch, dropped))
                .map(|()| store)
        });
    let writer = match writer {
        Ok(writer) => writer,
        Err(error) => return format!("nothing could be recorded: {error}"),
    };
    let mut dropped = 0;
    let mut reason = "stopped".to_owned();
    let mut ended = false;
    while !ended {
        ended = stop.load(Ordering::Acquire);
        let read = if ended { Ok(feed.rest()) } else { feed.read() };
        let read = read.unwrap_or_else(|error| {
            reason = error.to_string();
            ended = true;
            feed.rest()
        });
        if read.is_empty() {
            continue;
        }
        let batch = Arc::new(read);
        match batches.try_send((Arc::clone(&batch), dropped)) {
            Ok(()) => dropped = 0,
            Err(TrySendError::Full(_)) => {
                let count = |item: &Item| match channel.kind {
                    StreamKind::Bytes => item.data.len() as u64,
                    StreamKind::CanFrames
                    | StreamKind::Messages
                    | StreamKind::Network
                    | StreamKind::Spectrum
                    | StreamKind::RadioSensors
                    | StreamKind::LoraSensors => 1,
                    // The totals of the bridge are kept apart.
                    StreamKind::Edges => {
                        let record = EdgeRecord::decode(&item.data);
                        u64::from(record.is_some_and(|own| own.event != EdgeEvent::BridgeLost))
                    }
                };
                dropped += batch.items.iter().map(count).sum::<u64>() + batch.lost;
            }
            // The disk failed, and its error is below.
            Err(TrySendError::Disconnected(_)) => break,
        }
        channel.publish(&batch);
    }
    if dropped > 0 {
        let _ = batches.send((Arc::default(), dropped));
    }
    drop(batches);
    match writer.join() {
        Ok(Ok(mut store)) => {
            if let Err(error) = store.end(&reason) {
                eprintln!("interpres: the end of a capture was not recorded: {error}");
            }
            reason
        }
        Ok(Err(error)) => format!("it could not be recorded: {error}"),
        Err(_) => "an internal error of the daemon".into(),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use interpres_client::{LiveStream, SpectrumPart, SpectrumSweep};

    use super::*;

    /// Delivers numbered items as fast as they are read.
    struct Numbers {
        next: u64,
        total: u64,
        batch: u64,
    }

    impl Feed for Numbers {
        fn read(&mut self) -> io::Result<Batch> {
            if self.next == self.total {
                return Err(io::Error::other("no more numbers"));
            }
            let end = (self.next + self.batch).min(self.total);
            let items = (self.next..end)
                .map(|n| Item {
                    time_ns: n,
                    data: n.to_le_bytes().into(),
                })
                .collect();
            self.next = end;
            // A real bus gives the others time to work.
            thread::sleep(Duration::from_micros(200));
            Ok(Batch {
                items,
                ..Batch::default()
            })
        }
    }

    #[derive(Clone, Default)]
    struct Memory(Arc<Mutex<(Vec<u8>, u64)>>);

    impl Store for Memory {
        fn store(&mut self, batch: &Batch, dropped: u64) -> io::Result<()> {
            let mut memory = lock(&self.0);
            for item in &batch.items {
                memory.0.extend(&item.data);
            }
            memory.1 += dropped + batch.lost;
            Ok(())
        }
    }

    /// Waits for the first subscription, so nothing is missed.
    struct Gate<F>(Arc<AtomicBool>, F);

    impl<F: Feed> Feed for Gate<F> {
        fn read(&mut self) -> io::Result<Batch> {
            if self.0.load(Ordering::Acquire) {
                return self.1.read();
            }
            thread::sleep(Duration::from_millis(1));
            Ok(Batch::default())
        }
    }

    struct Seen {
        received: u64,
        losses: Losses,
        reason: String,
    }

    /// Reads everything, checking that each gap was announced before.
    async fn read_all(stream: &mut LiveStream, pause: Duration) -> Seen {
        let mut seen = Seen {
            received: 0,
            losses: Losses::default(),
            reason: String::new(),
        };
        while let Some(record) = stream.next().await.expect("it works") {
            match record {
                StreamRecord::Data { sequence, data, .. } => {
                    assert_eq!(sequence, seen.received + seen.losses.client);
                    assert_eq!(data, sequence.to_le_bytes());
                    seen.received += 1;
                    if !pause.is_zero() && seen.received == 1 {
                        tokio::time::sleep(pause).await;
                    }
                }
                StreamRecord::Loss(losses) => seen.losses = losses,
                StreamRecord::End { reason } => seen.reason = reason,
                StreamRecord::Hello { .. } => panic!("only once"),
                StreamRecord::Errors(_) => panic!("this source has none"),
            }
        }
        seen
    }

    async fn subscribe(captures: &Captures, bus: &str) -> LiveStream {
        let socket = captures.subscribe(bus, true).expect("it works");
        LiveStream::open(socket.expect("it is captured"))
            .await
            .expect("it is compatible")
    }

    #[tokio::test]
    async fn a_slow_client_only_loses_its_own_data() {
        const TOTAL: u64 = 100_000;
        let captures = Captures::default();
        let gate = Arc::new(AtomicBool::new(false));
        let numbers = Numbers {
            next: 0,
            total: TOTAL,
            batch: 50,
        };
        let memory = Memory::default();
        let feed = Gate(Arc::clone(&gate), numbers);
        captures
            .start_with(
                "x/can",
                StreamKind::CanFrames,
                feed,
                memory.clone(),
                2 * 1024 * 1024,
            )
            .expect("it starts");
        let mut quick = subscribe(&captures, "x/can").await;
        assert_eq!(
            (quick.bus(), quick.kind()),
            ("x/can", StreamKind::CanFrames)
        );
        let mut slow = subscribe(&captures, "x/can").await;
        let mut absent = subscribe(&captures, "x/can").await;
        drop(subscribe(&captures, "x/can").await);
        gate.store(true, Ordering::Release);

        let quick = tokio::spawn(async move { read_all(&mut quick, Duration::ZERO).await });
        let pause = Duration::from_millis(1500);
        let slow = tokio::spawn(async move { read_all(&mut slow, pause).await });
        let (quick, slow) = (quick.await.expect("ok"), slow.await.expect("ok"));
        // It reads nothing until everything ended.
        let absent = read_all(&mut absent, Duration::ZERO).await;

        assert_eq!((quick.received, quick.losses.client), (TOTAL, 0));
        assert_eq!(slow.received + slow.losses.client, TOTAL);
        assert_eq!(absent.received + absent.losses.client, TOTAL);
        assert!(slow.losses.client > 0 && absent.losses.client > 0);
        assert_eq!(quick.reason, "no more numbers");
        let memory = lock(&memory.0);
        assert_eq!((memory.0.len() as u64, memory.1), (TOTAL * 8, 0));
        println!("the quick client received {TOTAL} records without losses");
    }

    struct Script(Vec<io::Result<Batch>>);

    impl Feed for Script {
        fn read(&mut self) -> io::Result<Batch> {
            if self.0.is_empty() {
                thread::sleep(Duration::from_millis(5));
                return Ok(Batch::default());
            }
            self.0.remove(0)
        }
    }

    fn one(byte: u8, lost: u64, lost_unknown: bool) -> io::Result<Batch> {
        Ok(Batch {
            items: vec![Item {
                time_ns: 0,
                data: vec![byte],
            }],
            lost,
            lost_unknown,
            errors: None,
        })
    }

    #[tokio::test]
    async fn losses_of_the_source_reach_clients_and_the_record() {
        let captures = Captures::default();
        let gate = Arc::new(AtomicBool::new(false));
        let only_loss = Ok(Batch {
            lost: 5,
            ..Batch::default()
        });
        let script = Script(vec![
            one(1, 0, false),
            one(2, 12, false),
            only_loss,
            one(3, 0, true),
        ]);
        let memory = Memory::default();
        let feed = Gate(Arc::clone(&gate), script);
        captures
            .start("x/can", StreamKind::Bytes, feed, memory.clone())
            .expect("it starts");
        assert!(captures.is_active("x/can"));
        assert!(
            captures
                .start(
                    "x/can",
                    StreamKind::Bytes,
                    Script(vec![]),
                    Memory::default()
                )
                .is_err()
        );
        let mut stream = subscribe(&captures, "x/can").await;
        gate.store(true, Ordering::Release);
        let mut totals = Vec::new();
        while totals.len() < 3 {
            if let Some(StreamRecord::Loss(l)) = stream.next().await.expect("it works") {
                totals.push((l.source, l.source_unknown));
            }
        }
        assert_eq!(totals, [(12, false), (17, false), (17, true)]);
        captures.stop("x/can").await;
        assert_eq!(*lock(&memory.0), (vec![1, 2, 3], 17));
        let seen = read_to_end(&mut stream).await;
        assert_eq!(seen, "stopped");
        assert!(
            captures
                .subscribe("x/can", true)
                .expect("it works")
                .is_none()
        );
    }

    async fn read_to_end(stream: &mut LiveStream) -> String {
        loop {
            match stream.next().await.expect("it works") {
                Some(StreamRecord::End { reason }) => return reason,
                Some(_) => {}
                None => panic!("the end has a reason"),
            }
        }
    }

    #[tokio::test]
    async fn a_slow_client_loses_whole_sweeps_and_the_record_none() {
        const TOTAL: u32 = 300;
        let sweep = |number| SpectrumSweep {
            number,
            parts: vec![SpectrumPart {
                low_hz: 100_000_000,
                step_hz: 5000.0,
                samples: 16,
                levels: vec![-20.0; 16_384],
            }],
        };
        let captures = Captures::default();
        let gate = Arc::new(AtomicBool::new(false));
        let mut script: Vec<_> = (1..=TOTAL)
            .map(|number| {
                let item = Item {
                    time_ns: 0,
                    data: sweep(number).encode(),
                };
                Ok(Batch {
                    items: vec![item],
                    ..Batch::default()
                })
            })
            .collect();
        script.push(Err(io::Error::other("it ended")));
        let memory = Memory::default();
        let feed = Gate(Arc::clone(&gate), Script(script));
        captures
            .start("x/radio", StreamKind::Spectrum, feed, memory.clone())
            .expect("it starts");
        let mut stream = subscribe(&captures, "x/radio").await;
        gate.store(true, Ordering::Release);
        while captures.is_active("x/radio") {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        let (mut received, mut lost) = (0, 0);
        loop {
            match stream.next().await.expect("it works") {
                Some(StreamRecord::Data { data, .. }) => {
                    received += 1;
                    let number = received + u32::try_from(lost).expect("few");
                    assert_eq!(SpectrumSweep::decode(&data), Ok(sweep(number)));
                }
                Some(StreamRecord::Loss(losses)) => lost = losses.client,
                Some(StreamRecord::End { .. }) => break,
                other => panic!("unexpected: {other:?}"),
            }
        }
        assert!(lost > 0 && received > 0);
        assert_eq!(u64::from(received) + lost, u64::from(TOTAL));
        let memory = lock(&memory.0);
        let size = sweep(1).encode().len();
        assert_eq!((memory.0.len(), memory.1), (size * TOTAL as usize, 0));
    }

    struct SlowDisk(Duration, Memory);

    impl Store for SlowDisk {
        fn store(&mut self, batch: &Batch, dropped: u64) -> io::Result<()> {
            thread::sleep(self.0);
            self.1.store(batch, dropped)
        }
    }

    #[tokio::test]
    async fn a_slow_disk_loses_an_exact_amount() {
        let captures = Captures::default();
        let memory = Memory::default();
        let numbers = Numbers {
            next: 0,
            total: 6000,
            batch: 1,
        };
        let disk = SlowDisk(Duration::from_micros(700), memory.clone());
        captures
            .start("x/can", StreamKind::CanFrames, numbers, disk)
            .expect("it starts");
        let start = Instant::now();
        while captures.is_active("x/can") {
            assert!(start.elapsed() < Duration::from_secs(60));
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let memory = lock(&memory.0);
        assert_eq!(memory.0.len() as u64 / 8 + memory.1, 6000);
    }

    struct FullDisk;

    impl Store for FullDisk {
        fn store(&mut self, _: &Batch, _: u64) -> io::Result<()> {
            Err(io::Error::from(io::ErrorKind::StorageFull))
        }
    }

    #[tokio::test]
    async fn a_capture_that_cannot_be_recorded_ends() {
        let captures = Captures::default();
        let gate = Arc::new(AtomicBool::new(false));
        let numbers = Numbers {
            next: 0,
            total: u64::MAX,
            batch: 1,
        };
        let feed = Gate(Arc::clone(&gate), numbers);
        captures
            .start("x/can", StreamKind::CanFrames, feed, FullDisk)
            .expect("it starts");
        let mut stream = subscribe(&captures, "x/can").await;
        gate.store(true, Ordering::Release);
        let reason = read_to_end(&mut stream).await;
        assert!(reason.contains("could not be recorded"), "{reason}");
    }
}
