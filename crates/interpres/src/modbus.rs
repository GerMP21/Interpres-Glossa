// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Sends Modbus requests that read, and only while nobody else speaks. Everything
//! that arrives passes through a [`Watch`], also between requests.

use std::{
    io,
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use interpres_client::{ApiError, ErrorCode};
use interpres_decoders::modbus::{Data, Decoder, Event, Frame, ReadRequest, exception_name};

use crate::{
    authorization::WritePermit,
    live::{Batch, Feed},
    operations::Recorded,
    uart::{self, Port, now_ns},
};

/// Shortest time to listen before the first request, in seconds.
pub const MIN_LISTENING: u32 = 10;
/// Longest one.
pub const MAX_LISTENING: u32 = 600;
/// How long a device may take to answer, in milliseconds.
pub const WAITS_MS: std::ops::RangeInclusive<u32> = 50..=30_000;

/// Silence before each request. It is longer than the delays of a USB adapter.
const QUIET: Duration = Duration::from_millis(100);
/// How long to wait for that silence.
const QUIET_LIMIT: Duration = Duration::from_secs(2);
/// Bytes that arrived need this time to show what they are.
const RECOGNITION: Duration = Duration::from_secs(1);
/// Fewer bytes cannot be a message. Lines have such noise when a device stops
/// speaking.
const SHORTEST: usize = 4;

/// How much longer than the answer a whole read can take.
#[must_use]
pub fn limit(wait: Duration) -> Duration {
    // The answer before this one can also be late.
    wait * 2 + QUIET_LIMIT + uart::LIMIT * 3
}

/// What a device answered.
#[derive(Debug)]
pub struct Answer {
    bytes: Vec<u8>,
    pub data: Data,
}

impl Recorded for Answer {
    fn read(&self) -> &[u8] {
        &self.bytes
    }
}

struct State {
    decoder: Decoder,
    /// The last request, whose answer can still arrive.
    question: Option<Frame>,
    /// Whether somebody waits for that answer.
    waiting: bool,
    answer: Option<Result<Answer, ApiError>>,
    /// Bytes without a valid frame while waiting.
    corrupt: bool,
    /// Start of what arrived, while it can be our own request. Some adapters
    /// return what they send.
    echo: Option<Vec<u8>>,
    /// When the last byte arrived.
    last: Option<Instant>,
    /// The previous answer, or the rest of a message, could arrive until then.
    not_before: Option<Instant>,
    /// Why nothing may be sent any more.
    other: Option<String>,
    ended: bool,
}

/// What is known about a line.
pub struct Watch {
    state: Mutex<State>,
    changed: Condvar,
}

impl Default for Watch {
    fn default() -> Self {
        Self {
            state: Mutex::new(State {
                // The time to answer is measured here, from the end of the request.
                decoder: Decoder::new(u64::MAX),
                question: None,
                waiting: false,
                answer: None,
                corrupt: false,
                echo: None,
                last: None,
                // A message can be halfway when the port opens.
                not_before: Some(Instant::now() + QUIET),
                other: None,
                ended: false,
            }),
            changed: Condvar::new(),
        }
    }
}

fn error(code: ErrorCode, message: impl Into<String>, action: &str) -> ApiError {
    ApiError::new(code, message, action)
}

fn other_master(what: &str) -> ApiError {
    error(
        ErrorCode::Busy,
        format!("Something else speaks on this network: {what}. Nothing else will be sent"),
        "Use `interpres-cli modbus sniff`, which does not send. To read, turn the other master off \
         first.",
    )
}

fn ended() -> ApiError {
    error(
        ErrorCode::Disconnected,
        "The port stopped listening, so nothing else will be sent",
        "Check the bridge and start again.",
    )
}

impl State {
    fn take(&mut self, time_ns: u64, bytes: &[u8]) {
        self.last = Some(Instant::now());
        let Some(mut start) = self.echo.take() else {
            let events = self.decoder.add(time_ns, bytes);
            return self.understand(events);
        };
        start.extend(bytes);
        let sent = self.question.as_ref().map_or(&[][..], |q| &q.bytes);
        if start.len() < sent.len() && sent.starts_with(&start) {
            self.echo = Some(start);
            return;
        }
        let rest = start.strip_prefix(sent).unwrap_or(&start);
        let events = self.decoder.add(time_ns, rest);
        self.understand(events);
    }

    /// Nothing arrived for a moment.
    fn advance(&mut self, time_ns: u64) {
        let silent = self.last.is_some_and(|last| last.elapsed() >= QUIET);
        if silent
            && self.echo.as_ref().is_some_and(|start| !start.is_empty())
            && let Some(start) = self.echo.take()
        {
            let events = self.decoder.add(time_ns, &start);
            self.understand(events);
        }
        let events = self.decoder.advance(time_ns);
        self.understand(events);
    }

    fn understand(&mut self, events: Vec<Event>) {
        for event in events {
            match event {
                Event::Request(frame) => {
                    let device = frame.address();
                    self.suspend(format!("another master asks device {device}"));
                }
                Event::Ambiguous(_) => self.suspend("messages that were not asked for".into()),
                Event::Response {
                    frame,
                    data: Some(data),
                } => self.answer(Ok(Answer {
                    bytes: frame.bytes,
                    data,
                })),
                Event::Exception { frame, code } if self.is_expected(&frame) => {
                    let device = frame.address();
                    let meaning = exception_name(code);
                    self.answer(Err(error(
                        ErrorCode::BusFailure,
                        format!("Device {device} refused to read: {meaning} (exception {code})"),
                        "Check the address and the function in the manual of the device.",
                    )));
                }
                Event::Response { frame, .. } | Event::Exception { frame, .. } => {
                    let device = frame.address();
                    if self.waiting {
                        self.answer(Err(error(
                            ErrorCode::BusFailure,
                            format!("Device {device} sent an answer to something else"),
                            "It was discarded. Check that no address is repeated and that there \
                             is no other master.",
                        )));
                    } else {
                        self.suspend(format!("device {device} answers something else"));
                    }
                }
                Event::Invalid { bytes, .. } => {
                    if self.waiting {
                        self.corrupt = true;
                    } else if bytes.len() >= SHORTEST {
                        self.suspend("bytes without a valid message".into());
                    }
                }
                Event::NoResponse { .. } => {}
            }
        }
    }

    fn is_expected(&self, frame: &Frame) -> bool {
        let same = |question: &Frame| {
            (question.address(), question.function()) == (frame.address(), frame.function())
        };
        self.question.as_ref().is_some_and(same)
    }

    /// The first answer counts. A late one is ignored, and stays in the session.
    fn answer(&mut self, answer: Result<Answer, ApiError>) {
        if self.waiting && self.answer.is_none() {
            self.answer = Some(answer);
        }
    }

    fn suspend(&mut self, reason: String) {
        self.other.get_or_insert(reason);
    }

    fn is_settled(&self) -> bool {
        let quiet = self.last.is_none_or(|last| last.elapsed() >= QUIET);
        quiet && self.decoder.is_settled() && self.echo.as_ref().is_none_or(Vec::is_empty)
    }

    fn check(&self) -> Result<(), ApiError> {
        if let Some(reason) = &self.other {
            return Err(other_master(reason));
        }
        if self.ended { Err(ended()) } else { Ok(()) }
    }
}

impl Watch {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn wait<'a>(&self, state: MutexGuard<'a, State>, time: Duration) -> MutexGuard<'a, State> {
        let waited = self.changed.wait_timeout(state, time);
        waited.unwrap_or_else(PoisonError::into_inner).0
    }

    /// Whether the port is still being listened to.
    #[must_use]
    pub fn has_ended(&self) -> bool {
        self.state().ended
    }

    /// Whether something else spoke, so nothing may be sent.
    #[must_use]
    pub fn is_suspended(&self) -> bool {
        self.state().other.is_some()
    }

    /// Listens for some time, before anything was sent. Blocks the thread.
    ///
    /// # Errors
    ///
    /// Fails if a single byte arrives, since a master at another speed looks like
    /// noise, or if the port stops working.
    pub fn listen(&self, time: Duration) -> Result<(), ApiError> {
        let end = Instant::now() + time;
        let mut state = self.state();
        loop {
            state.check()?;
            let now = Instant::now();
            if state.last.is_some() {
                break;
            }
            if now >= end {
                return Ok(());
            }
            state = self.wait(state, end - now);
        }
        // There is somebody. A little more shows who.
        let end = Instant::now() + RECOGNITION;
        while Instant::now() < end {
            state.check()?;
            state = self.wait(state, QUIET);
        }
        state.check()?;
        Err(other_master(
            "bytes without a valid message, from another speed or format, or noise",
        ))
    }

    fn begin(&self, request: &ReadRequest) -> Result<(), ApiError> {
        let mut state = self.state();
        let start = Instant::now();
        let limit = state.not_before.map_or(start, |time| time.max(start)) + QUIET_LIMIT;
        loop {
            state.check()?;
            let now = Instant::now();
            if state.is_settled() && state.not_before.is_none_or(|time| now >= time) {
                break;
            }
            if now >= limit {
                state.suspend("the line is never silent".into());
                continue;
            }
            state = self.wait(state, QUIET / 5);
        }
        let frame = request.frame(now_ns());
        state.decoder.expect(frame.clone());
        state.question = Some(frame);
        state.echo = Some(Vec::new());
        state.answer = None;
        state.corrupt = false;
        state.waiting = true;
        Ok(())
    }

    fn finish(&self, wait: Duration) -> Result<Answer, ApiError> {
        let end = Instant::now() + wait;
        let mut state = self.state();
        let result = loop {
            if let Some(answer) = state.answer.take() {
                break answer;
            }
            if let Err(error) = state.check() {
                break Err(error);
            }
            let now = Instant::now();
            if now >= end {
                // Otherwise it could pass for the answer to the next request.
                state.not_before = Some(now + wait);
                break Err(if state.corrupt || !state.is_settled() {
                    error(
                        ErrorCode::BusFailure,
                        "The answer was corrupt or incomplete, so it was discarded",
                        "Check the wiring, the termination and the format. Interpres did not \
                         repeat the request.",
                    )
                } else {
                    error(
                        ErrorCode::NoResponse,
                        "No response observed",
                        "Check the address, the speed, the format, the power and the polarity of \
                         A and B. Interpres did not repeat the request.",
                    )
                });
            }
            state = self.wait(state, end - now);
        };
        state.waiting = false;
        // From now on, the same bytes would be of another master.
        if let Some(start) = state.echo.take().filter(|start| !start.is_empty()) {
            let events = state.decoder.add(now_ns(), &start);
            state.understand(events);
        }
        result
    }
}

/// Sends one request and waits for its answer. It is never repeated.
///
/// # Errors
///
/// Fails without sending if something else spoke, or if there is no valid answer.
pub fn ask(
    port: &mut Port,
    watch: &Watch,
    request: &ReadRequest,
    wait: Duration,
    sending: Duration,
    permit: &WritePermit,
) -> io::Result<Answer> {
    watch.begin(request).map_err(io::Error::other)?;
    if let Err(error) = port.ask(request, uart::LIMIT, permit) {
        watch.state().waiting = false;
        return Err(error);
    }
    // The adapter can still be sending what the kernel gave it.
    watch.finish(wait + sending).map_err(io::Error::other)
}

/// A capture that a [`Watch`] also sees. It ends if something else speaks.
pub struct Watched<F> {
    feed: F,
    watch: Arc<Watch>,
}

impl<F> Watched<F> {
    #[must_use]
    pub fn new(feed: F, watch: Arc<Watch>) -> Self {
        Self { feed, watch }
    }
}

impl<F: Feed> Feed for Watched<F> {
    fn read(&mut self) -> io::Result<Batch> {
        if let Some(reason) = &self.watch.state().other {
            // What it said was already recorded.
            return Err(io::Error::other(reason.clone()));
        }
        let batch = self.feed.read()?;
        let mut state = self.watch.state();
        if batch.errors.is_some() || batch.lost > 0 || batch.lost_unknown {
            state.decoder.bytes_lost();
            state.last = Some(Instant::now());
            state.corrupt = true;
        }
        for item in &batch.items {
            state.take(item.time_ns, &item.data);
        }
        if batch.items.is_empty() {
            state.advance(now_ns());
        }
        drop(state);
        self.watch.changed.notify_all();
        Ok(batch)
    }
}

impl<F> Drop for Watched<F> {
    fn drop(&mut self) {
        self.watch.state().ended = true;
        self.watch.changed.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use interpres_decoders::modbus::{ReadFunction, crc};

    use super::*;

    fn frame(content: &[u8]) -> Vec<u8> {
        [content, &crc(content)].concat()
    }

    fn asked() -> (Watch, ReadRequest) {
        let watch = Watch::default();
        let request = ReadRequest::new(5, ReadFunction::HoldingRegisters, 100, 1);
        let request = request.expect("it is valid");
        watch.begin(&request).expect("nobody speaks");
        (watch, request)
    }

    const SHORT: Duration = Duration::from_millis(1);

    #[test]
    fn an_adapter_that_returns_what_it_sends_is_not_another_master() {
        let answer = frame(&[5, 3, 2, 0, 7]);
        let (_, request) = asked();
        let all = [&request.bytes()[..], &answer].concat();
        // In pieces of any size, with the echo and without it.
        for start in [0, 8] {
            for size in 1..=all.len() {
                let (watch, _) = asked();
                for piece in all[start..].chunks(size) {
                    watch.state().take(1, piece);
                }
                assert!(!watch.is_suspended(), "{start} {size}");
                let read = watch.finish(SHORT).expect("it answered");
                assert_eq!(read.read(), answer);
                let values = vec![7];
                assert_eq!(read.data, Data::Registers { start: 100, values });
            }
        }
    }

    #[test]
    fn a_second_request_is_another_master() {
        let (watch, request) = asked();
        watch.state().take(1, &request.bytes());
        watch.state().take(2, &request.bytes());
        let error = watch.finish(SHORT).expect_err("suspended");
        assert_eq!(error.code, ErrorCode::Busy);
        assert!(error.message.contains("asks device 5"), "{error}");
        assert_eq!(
            watch.begin(&request).expect_err("still").code,
            ErrorCode::Busy
        );
    }

    #[test]
    fn a_late_answer_is_never_the_one_of_the_next_request() {
        let (watch, _) = asked();
        let wait = Duration::from_millis(300);
        assert_eq!(
            watch.finish(wait).expect_err("late").code,
            ErrorCode::NoResponse
        );
        let start = Instant::now();
        let next = ReadRequest::new(5, ReadFunction::HoldingRegisters, 101, 1).expect("valid");
        std::thread::scope(|scope| {
            let begun = scope.spawn(|| watch.begin(&next));
            std::thread::sleep(Duration::from_millis(50));
            watch.state().take(1, &frame(&[5, 3, 2, 0, 7]));
            begun
                .join()
                .expect("no panic")
                .expect("a device may be late");
        });
        assert!(start.elapsed() >= Duration::from_millis(250));
        assert_eq!(
            watch.finish(SHORT).expect_err("nothing").code,
            ErrorCode::NoResponse
        );
    }

    #[test]
    fn other_answers_and_refusals_are_not_data() {
        for (content, text) in [
            (&[6, 3, 2, 0, 7][..], "Device 6"),
            (&[5, 3, 4, 0, 7, 0, 8], "something else"),
            (&[5, 0x83, 2], "refused"),
        ] {
            let (watch, _) = asked();
            watch.state().take(1, &frame(content));
            let error = watch.finish(SHORT).expect_err("it is not data");
            assert_eq!(error.code, ErrorCode::BusFailure);
            assert!(error.message.contains(text), "{error}");
        }
        let (watch, _) = asked();
        let mut corrupt = frame(&[5, 3, 2, 0, 7]);
        corrupt[4] ^= 1;
        watch.state().take(1, &corrupt);
        let error = watch.finish(SHORT).expect_err("corrupt");
        assert!(error.message.contains("corrupt"), "{error}");
    }

    #[test]
    fn a_single_byte_stops_the_first_request() {
        let watch = Watch::default();
        watch.state().take(1, &[0]);
        let error = watch.listen(Duration::from_secs(60)).expect_err("noise");
        assert_eq!(error.code, ErrorCode::Busy);
        assert!(Watch::default().listen(SHORT).is_ok());
    }
}
