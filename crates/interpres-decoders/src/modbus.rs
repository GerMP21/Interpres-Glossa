// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Modbus RTU traffic between other devices, and reading over serial lines and
//! networks. USB adapters join bytes and lose the
//! silences between frames, so frames are found by their structure and their CRC.
//!
//! ```
//! use interpres_decoders::modbus::{Data, Decoder, Event, ReadFunction, ReadRequest};
//!
//! // What another program asked: one holding register of the device 17.
//! let request = ReadRequest::new(17, ReadFunction::HoldingRegisters, 100, 1)
//!     .expect("it is valid")
//!     .frame(0);
//! let mut answer = vec![17, 3, 2, 0x01, 0x2c];
//! answer.extend(interpres_decoders::modbus::crc(&answer));
//!
//! let mut decoder = Decoder::new(1_000_000_000);
//! decoder.add(0, &request.bytes);
//! let events = decoder.add(20_000_000, &answer);
//! let events = events.into_iter().chain(decoder.advance(100_000_000));
//! let values = events.filter_map(|event| match event {
//!     Event::Response { data: Some(Data::Registers { values, .. }), .. } => Some(values),
//!     _ => None,
//! });
//! assert_eq!(values.flatten().collect::<Vec<_>>(), [300]);
//! ```

use alloc::{format, string::String, vec::Vec};

mod map;
mod request;
mod tcp;

pub use map::{Definition, Map, Order, Value};
pub use request::{ReadFunction, ReadRequest};
pub use tcp::{DIRECT_UNIT, TcpMessage, TcpRequest, take_tcp};

/// Nothing arrives for so long only when a frame ended, even with the delays of
/// a USB adapter.
const SILENCE_NS: u64 = 100_000_000;
/// Longest frame.
const MAX_FRAME: usize = 256;
/// Address that every device obeys and nobody answers.
const BROADCAST: u8 = 0;
const MAX_ADDRESS: u8 = 247;

/// The CRC of the end of a frame, in the order in which it is sent.
#[must_use]
pub fn crc(bytes: &[u8]) -> [u8; 2] {
    let mut crc = 0xffff_u16;
    for byte in bytes {
        crc ^= u16::from(*byte);
        for _ in 0..8 {
            let odd = crc & 1 == 1;
            crc >>= 1;
            if odd {
                crc ^= 0xa001;
            }
        }
    }
    crc.to_le_bytes()
}

fn has_crc(frame: &[u8]) -> bool {
    frame
        .split_last_chunk::<2>()
        .is_some_and(|(content, end)| crc(content) == *end)
}

fn word(bytes: &[u8], at: usize) -> Option<u16> {
    let bytes = bytes.get(at..at + 2)?;
    Some(u16::from_be_bytes([bytes[0], bytes[1]]))
}

/// What a function does.
#[must_use]
pub fn function_name(function: u8) -> &'static str {
    match function {
        1 => "read coils",
        2 => "read discrete inputs",
        3 => "read holding registers",
        4 => "read input registers",
        5 => "write a coil",
        6 => "write a register",
        7 => "read the exception status",
        8 => "diagnostics",
        11 => "read the event counter",
        15 => "write coils",
        16 => "write registers",
        17 => "identify",
        22 => "change bits of a register",
        23 => "read and write registers",
        43 => "read the identification",
        _ => "unknown function",
    }
}

/// What the code of an exception means.
#[must_use]
pub fn exception_name(code: u8) -> &'static str {
    match code {
        1 => "it does not have this function",
        2 => "it does not have this address",
        3 => "wrong value",
        4 => "the device failed",
        5 => "accepted, and it needs more time",
        6 => "it is busy",
        8 => "memory error",
        10 => "the gateway has no path",
        11 => "the device behind the gateway did not respond",
        _ => "unknown code",
    }
}

/// A frame with a valid CRC.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Frame {
    /// When its last byte arrived.
    pub time_ns: u64,
    /// Everything, with the address and the CRC.
    pub bytes: Vec<u8>,
}

impl Frame {
    /// The device that it is for, or that sent it.
    #[must_use]
    pub fn address(&self) -> u8 {
        self.bytes[0]
    }

    /// Without the mark of an exception.
    #[must_use]
    pub fn function(&self) -> u8 {
        self.bytes[1] & 0x7f
    }

    /// First register or coil of a request, and how many.
    #[must_use]
    pub fn range(&self) -> Option<(u16, u16)> {
        let start = word(&self.bytes, 2)?;
        match self.function() {
            1..=4 | 15 | 16 | 23 => Some((start, word(&self.bytes, 4)?)),
            5 | 6 | 22 => Some((start, 1)),
            _ => None,
        }
    }

    /// Without the address, the function and the CRC.
    #[must_use]
    pub fn content(&self) -> &[u8] {
        &self.bytes[2..self.bytes.len() - 2]
    }
}

/// What a response says, which needs its request.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Data {
    /// Numbers of 16 bits.
    Registers {
        /// Address of the first one, from 0.
        start: u16,
        /// Their values, in order.
        values: Vec<u16>,
    },
    /// Coils or discrete inputs.
    Bits {
        /// Address of the first one, from 0.
        start: u16,
        /// Their values, in order.
        values: Vec<bool>,
    },
    /// The device accepted a write.
    Written {
        /// Address of the first one, from 0.
        start: u16,
        /// How many.
        count: u16,
    },
    /// Bytes of a function that is not interpreted.
    Other,
}

/// What was heard.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Event {
    /// A question for a device.
    Request(Frame),
    /// What a device answered.
    Response {
        /// The answer.
        frame: Frame,
        /// Missing if the request was not heard.
        data: Option<Data>,
    },
    /// A device refused a request.
    Exception {
        /// The answer.
        frame: Frame,
        /// Its reason, as a number.
        code: u8,
    },
    /// It has a valid CRC, but it can be a request or a response, or its function
    /// is not known.
    Ambiguous(Frame),
    /// Bytes without a valid frame.
    Invalid {
        /// When the last one arrived, in nanoseconds.
        time_ns: u64,
        /// All of them.
        bytes: Vec<u8>,
    },
    /// Nobody answered in time, or before the next request.
    NoResponse {
        /// The question.
        request: Frame,
        /// Whether wrong bytes were heard meanwhile, which could be the response.
        doubtful: bool,
    },
}

enum Length {
    Known(usize),
    /// The bytes that say it did not arrive yet.
    Later,
    Impossible,
}

fn known_if(condition: bool, length: usize) -> Length {
    if condition {
        Length::Known(length)
    } else {
        Length::Impossible
    }
}

/// How long a request would be. It has at least two bytes.
fn request_length(bytes: &[u8]) -> Length {
    let [address, function, ..] = *bytes else {
        return Length::Later;
    };
    let writes = matches!(function, 5 | 6 | 15 | 16 | 22);
    if address > MAX_ADDRESS || (address == BROADCAST && !writes) {
        return Length::Impossible;
    }
    let count = word(bytes, 4);
    let limit = match function {
        1 | 2 => 2000,
        3 | 4 => 125,
        15 => 1968,
        16 => 123,
        5 => {
            return count.map_or(Length::Later, |value| {
                known_if(matches!(value, 0 | 0xff00), 8)
            });
        }
        6 | 8 => return Length::Known(8),
        7 | 11 | 17 => return Length::Known(4),
        22 => return Length::Known(10),
        23 => {
            return bytes.get(10).map_or(Length::Later, |size| {
                known_if(size % 2 == 0 && *size > 0, 13 + usize::from(*size))
            });
        }
        _ => return Length::Impossible,
    };
    let Some(count) = count else {
        return Length::Later;
    };
    if !(1..=limit).contains(&count) {
        return Length::Impossible;
    }
    if function <= 4 {
        return Length::Known(8);
    }
    let expected = if function == 15 {
        count.div_ceil(8)
    } else {
        count * 2
    };
    bytes.get(6).map_or(Length::Later, |size| {
        known_if(u16::from(*size) == expected, 9 + usize::from(*size))
    })
}

/// How long a response would be. It has at least two bytes.
fn response_length(bytes: &[u8]) -> Length {
    let [address, function, ..] = *bytes else {
        return Length::Later;
    };
    if !(1..=MAX_ADDRESS).contains(&address) {
        return Length::Impossible;
    }
    match function {
        1 | 2 | 17 => bytes.get(2).map_or(Length::Later, |size| {
            known_if((1..=250).contains(size), 5 + usize::from(*size))
        }),
        3 | 4 | 23 => bytes.get(2).map_or(Length::Later, |size| {
            let whole = size % 2 == 0 && (2..=250).contains(size);
            known_if(whole, 5 + usize::from(*size))
        }),
        5 | 6 | 8 | 11 | 15 | 16 => Length::Known(8),
        7 => Length::Known(5),
        22 => Length::Known(10),
        0x81.. => bytes
            .get(2)
            .map_or(Length::Later, |code| known_if((1..=11).contains(code), 5)),
        _ => Length::Impossible,
    }
}

/// Compares as much as there is in both.
fn same_start(one: &[u8], other: &[u8]) -> bool {
    one.iter().zip(other).all(|(one, other)| one == other)
}

/// Whether the bytes, which can be only the start of a response, answer a request.
fn answers(response: &[u8], request: &Frame) -> bool {
    let asked = &request.bytes;
    if response[0] != asked[0] || response[1] & 0x7f != asked[1] {
        return false;
    }
    if response[1] & 0x80 != 0 {
        return true;
    }
    let count = usize::from(request.range().map_or(0, |(_, count)| count));
    match asked[1] {
        1 | 2 => usize::from(response[2]) == count.div_ceil(8),
        3 | 4 | 23 => usize::from(response[2]) == count * 2,
        5 | 6 | 22 => same_start(response, asked),
        15 | 16 => same_start(response, &asked[..6]),
        _ => true,
    }
}

/// Checks a frame that must answer `request`, and reads it.
///
/// # Errors
///
/// Says what is wrong.
pub fn read_response(request: &Frame, bytes: &[u8]) -> Result<Event, String> {
    let (Length::Known(length), true) = (response_length(bytes), bytes.len() >= 4) else {
        return Err("it is not a response".into());
    };
    if bytes.len() != length {
        return Err(format!(
            "it has {} bytes, and it should have {length}",
            bytes.len()
        ));
    }
    if !has_crc(bytes) {
        return Err("its CRC is wrong".into());
    }
    if bytes[0] != request.address() {
        return Err(format!("it comes from device {}", bytes[0]));
    }
    if !answers(bytes, request) {
        return Err("it does not match the request".into());
    }
    let frame = Frame {
        time_ns: request.time_ns,
        bytes: bytes.into(),
    };
    Ok(response(frame, Some(request)))
}

fn response(frame: Frame, request: Option<&Frame>) -> Event {
    if frame.bytes[1] & 0x80 != 0 {
        let code = frame.bytes[2];
        return Event::Exception { frame, code };
    }
    let data = request.map(|request| {
        let (start, count) = request.range().unwrap_or_default();
        let values = frame.content().get(1..).unwrap_or_default();
        match frame.function() {
            1 | 2 => Data::Bits {
                start,
                values: values
                    .iter()
                    .flat_map(|byte| (0..8).map(move |bit| byte >> bit & 1 == 1))
                    .take(count.into())
                    .collect(),
            },
            3 | 4 | 23 => Data::Registers {
                start,
                values: values
                    .as_chunks()
                    .0
                    .iter()
                    .map(|pair| u16::from_be_bytes(*pair))
                    .collect(),
            },
            5 | 6 | 15 | 16 | 22 => Data::Written { start, count },
            _ => Data::Other,
        }
    });
    Event::Response { frame, data }
}

struct Pending {
    request: Frame,
    doubtful: bool,
}

/// What the bytes at the start can be.
enum Found {
    Request(usize),
    Response(usize),
    Ambiguous(usize),
    /// More bytes can complete it.
    Wait,
    Nothing,
}

/// Finds the frames in what a serial port receives.
pub struct Decoder {
    wait_ns: u64,
    /// Bytes with their time.
    buffer: Vec<(u64, u8)>,
    /// Bytes that do not start a frame.
    wrong: Vec<(u64, u8)>,
    pending: Option<Pending>,
    /// Whether the last frame was understood, so the next one is a request unless
    /// it answers something.
    in_step: bool,
    invalid: u64,
}

impl Decoder {
    /// Devices have `wait_ns` nanoseconds to answer.
    #[must_use]
    pub fn new(wait_ns: u64) -> Self {
        Self {
            wait_ns,
            buffer: Vec::new(),
            wrong: Vec::new(),
            pending: None,
            in_step: false,
            invalid: 0,
        }
    }

    /// Groups of bytes without a valid frame.
    #[must_use]
    pub fn invalid(&self) -> u64 {
        self.invalid
    }

    /// Some bytes were lost, and nobody knows where.
    pub fn bytes_lost(&mut self) {
        self.in_step = false;
        if let Some(pending) = &mut self.pending {
            pending.doubtful = true;
        }
    }

    /// This program sent a request, so its answer is expected.
    pub fn expect(&mut self, request: Frame) {
        self.in_step = true;
        self.pending = Some(Pending {
            request,
            doubtful: false,
        });
    }

    /// Whether everything that arrived was already understood or rejected.
    #[must_use]
    pub fn is_settled(&self) -> bool {
        self.buffer.is_empty() && self.wrong.is_empty()
    }

    /// Adds bytes that arrived together.
    pub fn add(&mut self, time_ns: u64, bytes: &[u8]) -> Vec<Event> {
        let mut events = self.advance(time_ns);
        self.buffer
            .extend(bytes.iter().map(|byte| (time_ns, *byte)));
        self.decode(false, &mut events);
        events
    }

    /// Nothing else arrived until `time_ns`.
    pub fn advance(&mut self, time_ns: u64) -> Vec<Event> {
        let mut events = Vec::new();
        let silent = |last: &(u64, u8)| time_ns.saturating_sub(last.0) >= SILENCE_NS;
        if self.buffer.last().is_some_and(silent) {
            self.decode(true, &mut events);
        }
        let late =
            |pending: &Pending| time_ns.saturating_sub(pending.request.time_ns) > self.wait_ns;
        if self.buffer.is_empty() && self.pending.as_ref().is_some_and(late) {
            self.give_up(&mut events);
            self.in_step = true;
        }
        events
    }

    fn give_up(&mut self, events: &mut Vec<Event>) {
        if let Some(pending) = self.pending.take()
            && pending.request.address() != BROADCAST
        {
            events.push(Event::NoResponse {
                request: pending.request,
                doubtful: pending.doubtful,
            });
        }
    }

    fn decode(&mut self, silence: bool, events: &mut Vec<Event>) {
        while !self.buffer.is_empty() {
            let bytes: Vec<u8> = self.buffer.iter().map(|(_, byte)| *byte).collect();
            let found = self.find(&bytes, silence);
            let (Found::Request(length) | Found::Response(length) | Found::Ambiguous(length)) =
                found
            else {
                if matches!(found, Found::Wait) {
                    return;
                }
                self.wrong.push(self.buffer.remove(0));
                continue;
            };
            self.reject(events);
            let time_ns = self.buffer[length - 1].0;
            self.buffer.drain(..length);
            let frame = Frame {
                time_ns,
                bytes: bytes[..length].into(),
            };
            self.accept(&found, frame, events);
        }
        if silence {
            self.reject(events);
        }
    }

    /// Reports the bytes that do not belong to a frame.
    fn reject(&mut self, events: &mut Vec<Event>) {
        let Some((time_ns, _)) = self.wrong.first().copied() else {
            return;
        };
        self.invalid += 1;
        self.bytes_lost();
        let bytes = core::mem::take(&mut self.wrong);
        events.push(Event::Invalid {
            time_ns,
            bytes: bytes.into_iter().map(|(_, byte)| byte).collect(),
        });
    }

    fn accept(&mut self, found: &Found, frame: Frame, events: &mut Vec<Event>) {
        match found {
            Found::Request(_) => {
                self.give_up(events);
                events.push(Event::Request(frame.clone()));
                self.pending = Some(Pending {
                    request: frame,
                    doubtful: false,
                });
                self.in_step = true;
            }
            Found::Response(_) => {
                let expected = |pending: &mut Pending| answers(&frame.bytes, &pending.request);
                let request = self.pending.take_if(expected);
                events.push(response(frame, request.as_ref().map(|p| &p.request)));
                self.in_step = true;
            }
            _ => {
                // It can be the response, or the next request.
                self.bytes_lost();
                events.push(Event::Ambiguous(frame));
            }
        }
    }

    /// `silence` means that nothing else will complete the frame.
    fn find(&self, bytes: &[u8], silence: bool) -> Found {
        if bytes.len() < 4 {
            return if silence { Found::Nothing } else { Found::Wait };
        }
        let (request, response) = (request_length(bytes), response_length(bytes));
        let complete = |length: &Length| match length {
            Length::Known(length) => bytes.get(..*length).is_some_and(has_crc).then_some(*length),
            _ => None,
        };
        let more = |length: &Length| match length {
            Length::Known(length) => *length > bytes.len(),
            Length::Later => true,
            Length::Impossible => false,
        };
        let expected = self
            .pending
            .as_ref()
            .is_some_and(|pending| answers(bytes, &pending.request));
        match (complete(&request), complete(&response)) {
            (_, Some(length)) if expected => Found::Response(length),
            // A part of the expected response can look like a request.
            _ if expected && more(&response) && !silence => Found::Wait,
            (Some(length), Some(other)) if length == other => {
                if self.in_step {
                    Found::Request(length)
                } else {
                    Found::Ambiguous(length)
                }
            }
            (Some(length), _) => Found::Request(length),
            (None, Some(length)) => Found::Response(length),
            _ if (more(&request) || more(&response)) && !silence => Found::Wait,
            _ => self.unknown(bytes, silence, &request, &response),
        }
    }

    /// A function whose length is not known ends where the bytes stop arriving.
    fn unknown(&self, bytes: &[u8], silence: bool, request: &Length, response: &Length) -> Found {
        let known = !matches!(
            (request, response),
            (Length::Impossible, Length::Impossible)
        );
        let (address, function) = (bytes[0], bytes[1]);
        // After wrong bytes, a CRC could match by chance.
        if known
            || !self.wrong.is_empty()
            || address > MAX_ADDRESS
            || function == 0
            || function_name(function) != "unknown function" && function != 43
        {
            return Found::Nothing;
        }
        let ends = |length: usize| {
            let next = self.buffer.get(length);
            next.is_none_or(|next| next.0 != self.buffer[length - 1].0)
        };
        let limit = bytes.len().min(MAX_FRAME);
        let end = (4..=limit).find(|length| ends(*length) && has_crc(&bytes[..*length]));
        match end {
            Some(length) => Found::Ambiguous(length),
            None if !silence && bytes.len() < MAX_FRAME => Found::Wait,
            None => Found::Nothing,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: u64 = 1_000_000;

    fn frame(content: &[u8]) -> Vec<u8> {
        [content, &crc(content)].concat()
    }

    fn decoder() -> Decoder {
        Decoder::new(1000 * MS)
    }

    /// Everything that is found, with silence at the end.
    fn run(chunks: &[(u64, &[u8])]) -> Vec<Event> {
        let mut decoder = decoder();
        let mut events = Vec::new();
        for (ms, bytes) in chunks {
            events.extend(decoder.add(ms * MS, bytes));
        }
        let end = chunks.last().map_or(0, |chunk| chunk.0) + 200;
        events.extend(decoder.advance(end * MS));
        events
    }

    fn registers(event: &Event) -> (u16, &[u16]) {
        match event {
            Event::Response {
                data: Some(Data::Registers { start, values }),
                ..
            } => (*start, values),
            other => panic!("{other:?}"),
        }
    }

    const ASK: [u8; 6] = [5, 3, 0, 100, 0, 2];
    const ANSWER: [u8; 7] = [5, 3, 4, 0, 250, 0xff, 0x9c];

    #[test]
    fn the_crc_is_the_one_of_the_standard() {
        assert_eq!(crc(&[1, 3, 0, 0, 0, 10]), [0xc5, 0xcd]);
        assert_eq!(crc(&[2, 7]), [0x41, 0x12]);
    }

    #[test]
    fn joined_frames_are_separated() {
        let joined = [frame(&ASK), frame(&ANSWER), frame(&ASK), frame(&ANSWER)].concat();
        let events = run(&[(0, &joined)]);
        assert_eq!(events.len(), 4, "{events:?}");
        assert!(matches!(&events[0], Event::Request(f) if f.range() == Some((100, 2))));
        assert_eq!(registers(&events[1]), (100, &[250, 65436][..]));
        assert_eq!(registers(&events[3]), (100, &[250, 65436][..]));
    }

    #[test]
    fn split_frames_are_joined() {
        let all = [frame(&ASK), frame(&ANSWER)].concat();
        let chunks: Vec<_> = (0..).zip(all.chunks(1)).collect();
        let events = run(&chunks);
        assert_eq!(events.len(), 2, "{events:?}");
        assert_eq!(registers(&events[1]).1, [250, 65436]);
        let Event::Response { frame, .. } = &events[1] else {
            unreachable!()
        };
        assert_eq!(frame.time_ns, 16 * MS, "the time of its last byte");
    }

    #[test]
    fn a_corrupted_response_has_no_registers() {
        let mut wrong = frame(&ANSWER);
        wrong[4] ^= 1;
        let mut decoder = decoder();
        decoder.add(0, &frame(&ASK));
        assert!(decoder.add(20 * MS, &wrong).is_empty());
        let events = decoder.add(300 * MS, &frame(&[6, 3, 0, 0, 0, 1]));
        let [
            Event::Invalid { bytes, .. },
            Event::NoResponse { request, doubtful },
            Event::Request(_),
        ] = &events[..]
        else {
            panic!("{events:?}");
        };
        assert_eq!((bytes, request.address(), *doubtful), (&wrong, 5, true));
        assert_eq!(decoder.invalid(), 1);
    }

    #[test]
    fn noise_does_not_hide_the_next_frame() {
        // A lost start and the zeros that appear when a line changes direction.
        let noise = [&frame(&ANSWER)[3..], &[0, 0], &frame(&ASK)].concat();
        let events = run(&[(0, &noise), (30, &frame(&ANSWER))]);
        assert!(matches!(&events[0], Event::Invalid { bytes, .. } if bytes.len() == 8));
        assert!(matches!(&events[1], Event::Request(_)), "{events:?}");
        assert_eq!(registers(&events[2]).0, 100);
    }

    /// A request for 8 coils from 0x0312, or a response with 3 bytes.
    const BOTH: [u8; 6] = [5, 1, 3, 0x12, 0, 8];

    #[test]
    fn a_frame_that_fits_both_forms_is_ambiguous_at_the_start() {
        let events = run(&[(0, &frame(&BOTH))]);
        assert!(matches!(&events[..], [Event::Ambiguous(_)]), "{events:?}");
        // The same writes and their responses.
        let events = run(&[(0, &frame(&[5, 6, 0, 1, 0, 7]))]);
        assert!(matches!(&events[..], [Event::Ambiguous(_)]), "{events:?}");
    }

    #[test]
    fn the_context_decides_when_there_is_one() {
        // It answers a request for 20 coils.
        let ask = frame(&[5, 1, 0, 0, 0, 20]);
        let events = run(&[(0, &ask), (20, &frame(&BOTH))]);
        let Event::Response {
            data: Some(Data::Bits { start: 0, values }),
            ..
        } = &events[1]
        else {
            panic!("{events:?}");
        };
        assert_eq!(values.len(), 20);
        assert_eq!(
            values[..8],
            [false, true, false, false, true, false, false, false]
        );
        // After an answered request, it asks.
        let start = [(0, &frame(&ASK)[..]), (20, &frame(&ANSWER))];
        let events = run(&[&start[..], &[(60, &frame(&BOTH))]].concat());
        assert!(matches!(&events[2], Event::Request(_)), "{events:?}");
    }

    #[test]
    fn a_response_without_its_request_is_not_interpreted() {
        let events = run(&[(0, &frame(&ANSWER))]);
        assert!(
            matches!(&events[..], [Event::Response { data: None, .. }]),
            "{events:?}"
        );
    }

    #[test]
    fn exceptions_are_matched() {
        let events = run(&[(0, &frame(&ASK)), (20, &frame(&[5, 0x83, 2]))]);
        let Event::Exception { frame, code } = &events[1] else {
            panic!("{events:?}");
        };
        assert_eq!((frame.address(), frame.function(), *code), (5, 3, 2));
        assert_eq!(events.len(), 2);
        assert!(exception_name(*code).contains("address"));
    }

    #[test]
    fn a_silent_device_is_named() {
        // The master continues with another device.
        let next = frame(&[6, 4, 0, 0, 0, 1]);
        let answer = frame(&[6, 4, 2, 0, 1]);
        let events = run(&[(0, &frame(&ASK)), (300, &next), (320, &answer)]);
        let silent: Vec<_> = events
            .iter()
            .filter_map(|event| match event {
                Event::NoResponse { request, doubtful } => Some((request.address(), *doubtful)),
                _ => None,
            })
            .collect();
        assert_eq!(silent, [(5, false)]);

        let mut decoder = decoder();
        decoder.add(0, &frame(&ASK));
        assert!(decoder.advance(900 * MS).is_empty());
        let events = decoder.advance(1100 * MS);
        assert!(matches!(&events[..], [Event::NoResponse { .. }]));
        // Nobody answers what is for everybody.
        decoder.add(1200 * MS, &frame(&[0, 6, 0, 1, 0, 7]));
        assert!(decoder.advance(9000 * MS).is_empty());
    }

    #[test]
    fn writes_are_matched() {
        let ask = frame(&[5, 16, 0, 10, 0, 2, 4, 1, 2, 3, 4]);
        let answer = frame(&[5, 16, 0, 10, 0, 2]);
        let events = run(&[(0, &ask), (20, &answer)]);
        let written = Data::Written {
            start: 10,
            count: 2,
        };
        assert!(matches!(&events[1], Event::Response { data: Some(data), .. } if *data == written));
        let all = [ask, answer].concat();
        let bytes: Vec<_> = (0..).zip(all.chunks(1)).collect();
        assert_eq!(run(&bytes), {
            let mut joined = run(&[(0, &all)]);
            joined
                .iter_mut()
                .zip([12, 20])
                .for_each(|(event, ms)| match event {
                    Event::Request(frame) | Event::Response { frame, .. } => {
                        frame.time_ns = ms * MS
                    }
                    _ => {}
                });
            joined
        });
        let write = frame(&[5, 6, 0, 1, 0, 7]);
        let start = [(0, &frame(&ASK)[..]), (20, &frame(&ANSWER))];
        let events = run(&[&start[..], &[(60, &write), (80, &write)]].concat());
        assert!(matches!(&events[2], Event::Request(_)));
        assert!(
            matches!(&events[3], Event::Response { data: Some(_), .. }),
            "{events:?}"
        );
    }

    #[test]
    fn unknown_functions_end_with_a_silence() {
        let strange = frame(&[5, 100, 1, 2, 3]);
        let events = run(&[(0, &strange), (30, &frame(&ASK))]);
        assert!(matches!(&events[0], Event::Ambiguous(f) if f.bytes == strange));
        assert!(matches!(&events[1], Event::Request(_)), "{events:?}");
    }

    #[test]
    fn a_response_must_be_the_expected_one() {
        let request = Frame {
            time_ns: 0,
            bytes: frame(&ASK),
        };
        let check = |bytes: &[u8]| read_response(&request, bytes);
        assert_eq!(registers(&check(&frame(&ANSWER)).expect("ok")).0, 100);
        let error = |bytes: &[u8]| check(bytes).expect_err("it is wrong");
        assert!(error(&frame(&[6, 3, 4, 0, 1, 0, 2])).contains("device 6"));
        assert!(error(&frame(&[5, 4, 4, 0, 1, 0, 2])).contains("match"));
        assert!(error(&frame(&[5, 3, 2, 0, 1])).contains("match"));
        assert!(error(&frame(&ANSWER)[..8]).contains("8 bytes"));
        assert!(error(&[5, 3, 4, 0, 250, 0xff, 0x9c, 0, 0]).contains("CRC"));
        assert!(error(&[]).contains("not a response"));
        let exception = check(&frame(&[5, 0x83, 2])).expect("ok");
        assert!(matches!(exception, Event::Exception { code: 2, .. }));
    }

    /// Any bytes give a result, and none disappears.
    #[test]
    fn every_byte_is_accounted_for() {
        let mut state = 1_u32;
        let mut noise = || {
            state = state.wrapping_mul(1_103_515_245).wrapping_add(12345);
            (state >> 16) as u8
        };
        let bytes: Vec<u8> = (0..20_000).map(|_| noise()).collect();
        let chunks: Vec<_> = (0..).step_by(7).zip(bytes.chunks(37)).collect();
        let count: usize = run(&chunks)
            .iter()
            .map(|event| match event {
                Event::Request(frame)
                | Event::Response { frame, .. }
                | Event::Exception { frame, .. }
                | Event::Ambiguous(frame) => frame.bytes.len(),
                Event::Invalid { bytes, .. } => bytes.len(),
                Event::NoResponse { .. } => 0,
            })
            .sum();
        assert_eq!(count, bytes.len());
    }
}
