// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Identifiers, and messages that need several frames.

use alloc::collections::BTreeMap;
use alloc::{vec, vec::Vec};

use crate::can::Frame;

/// Announces and controls messages of several packets.
const CONNECTION: u32 = 60416;
/// A packet of such a message.
const TRANSFER: u32 = 60160;
const REQUEST_TO_SEND: u8 = 16;
const CLEAR_TO_SEND: u8 = 17;
const END: u8 = 19;
const BROADCAST: u8 = 32;
const ABORT: u8 = 255;
/// Longest silence inside a message, which is the longest one of the standard.
const SILENCE_NS: u64 = 1_250_000_000;
/// Address that means everybody.
pub const EVERYBODY: u8 = 255;

/// What an extended identifier says.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Header {
    /// 0 is the most urgent and 7 the least.
    pub priority: u8,
    /// Number of the group of parameters.
    pub pgn: u32,
    /// Address that sent it.
    pub source: u8,
    /// Missing if the message is for everybody.
    pub destination: Option<u8>,
}

impl Header {
    /// Nothing if the frame does not follow J1939.
    #[must_use]
    pub fn of(frame: &Frame) -> Option<Self> {
        let id = frame.id();
        // With the highest bit of the page it belongs to another protocol.
        let other = frame.is_error() || frame.is_remote() || id >> 25 & 1 == 1;
        if !frame.is_extended() || other {
            return None;
        }
        let [first, format, specific, source] = id.to_be_bytes();
        let group = u32::from(first & 1) << 16 | u32::from(format) << 8;
        let addressed = format < 240;
        Some(Self {
            priority: first >> 2,
            pgn: if addressed {
                group
            } else {
                group | u32::from(specific)
            },
            source,
            destination: Some(specific).filter(|to| addressed && *to != EVERYBODY),
        })
    }
}

/// A complete message.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Message {
    /// When its last frame arrived.
    pub time_ns: u64,
    /// What its identifier says.
    pub header: Header,
    /// Its bytes, joined if it had several packets.
    pub data: Vec<u8>,
}

/// What a frame gives.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Event {
    /// A message that is complete.
    Message(Message),
    /// A message of several packets starts.
    Announced {
        /// When it was announced, in nanoseconds.
        time_ns: u64,
        /// What the identifier of the announcement says, with the group of the message.
        header: Header,
    },
    /// A message that cannot be used.
    Incomplete {
        /// When it was given up, in nanoseconds.
        time_ns: u64,
        /// What its identifier says.
        header: Header,
        /// Numbers of the packets that did not arrive, from 1.
        missing: Vec<u8>,
        /// How many it has.
        packets: u8,
        /// Why it cannot be used.
        reason: &'static str,
    },
}

struct Transfer {
    header: Header,
    size: usize,
    packets: Vec<Option<[u8; 7]>>,
    last_ns: u64,
    /// Whether frames were lost since it started, so its packets could belong to
    /// two different messages.
    doubtful: bool,
}

impl Transfer {
    fn missing(&self) -> Vec<u8> {
        (1..)
            .zip(&self.packets)
            .filter(|(_, packet)| packet.is_none())
            .map(|(number, _)| number)
            .collect()
    }

    fn incomplete(self, time_ns: u64, reason: &'static str) -> Event {
        Event::Incomplete {
            time_ns,
            header: self.header,
            missing: self.missing(),
            packets: u8::try_from(self.packets.len()).unwrap_or(u8::MAX),
            reason,
        }
    }
}

/// Joins the packets of each pair of devices, only by listening.
#[derive(Default)]
pub struct Assembler {
    /// By source and destination.
    transfers: BTreeMap<(u8, u8), Transfer>,
    orphans: u64,
}

impl Assembler {
    /// Packets whose message started before the capture.
    #[must_use]
    pub fn orphans(&self) -> u64 {
        self.orphans
    }

    /// Some frames were lost, and nobody knows which.
    pub fn frames_lost(&mut self) {
        for transfer in self.transfers.values_mut() {
            transfer.doubtful = true;
        }
    }

    /// Nothing else will come.
    pub fn finish(&mut self, time_ns: u64) -> Vec<Event> {
        core::mem::take(&mut self.transfers)
            .into_values()
            .map(|transfer| transfer.incomplete(time_ns, "the capture ended"))
            .collect()
    }

    /// Adds a frame. Frames of other protocols give nothing.
    pub fn add(&mut self, time_ns: u64, frame: &Frame) -> Vec<Event> {
        let mut events = self.expire(time_ns);
        let Some(header) = Header::of(frame) else {
            return events;
        };
        let data = frame.data();
        match header.pgn {
            CONNECTION => self.control(time_ns, header, data, &mut events),
            TRANSFER => self.packet(time_ns, header, data, &mut events),
            _ => events.push(Event::Message(Message {
                time_ns,
                header,
                data: data.to_vec(),
            })),
        }
        events
    }

    /// Gives up on the messages that stopped before `time_ns`.
    pub fn expire(&mut self, time_ns: u64) -> Vec<Event> {
        let late = |transfer: &Transfer| time_ns.saturating_sub(transfer.last_ns) > SILENCE_NS;
        let late: Vec<_> = self
            .transfers
            .iter()
            .filter(|(_, transfer)| late(transfer))
            .map(|(key, _)| *key)
            .collect();
        late.iter()
            .filter_map(|key| self.transfers.remove(key))
            .map(|transfer| transfer.incomplete(time_ns, "it stopped"))
            .collect()
    }

    fn control(&mut self, time_ns: u64, header: Header, data: &[u8], events: &mut Vec<Event>) {
        let Ok(data) = <&[u8; 8]>::try_from(data) else {
            return;
        };
        let to = header.destination.unwrap_or(EVERYBODY);
        match data[0] {
            BROADCAST | REQUEST_TO_SEND => {
                if let Some(old) = self.transfers.remove(&(header.source, to)) {
                    events.push(old.incomplete(time_ns, "another one started"));
                }
                let size = u16::from_le_bytes([data[1], data[2]]).into();
                let packets = usize::from(data[3]);
                if !(9..=1785).contains(&size) || usize::div_ceil(size, 7) != packets {
                    return;
                }
                let header = Header {
                    pgn: u32::from_le_bytes([data[5], data[6], data[7], 0]),
                    ..header
                };
                events.push(Event::Announced { time_ns, header });
                let transfer = Transfer {
                    header,
                    size,
                    packets: vec![None; packets],
                    last_ns: time_ns,
                    doubtful: false,
                };
                self.transfers.insert((header.source, to), transfer);
            }
            // The receiver asks for packets, perhaps again.
            CLEAR_TO_SEND => {
                if let Some(transfer) = self.transfers.get_mut(&(to, header.source)) {
                    transfer.last_ns = time_ns;
                }
            }
            ABORT => {
                for key in [(header.source, to), (to, header.source)] {
                    if let Some(old) = self.transfers.remove(&key) {
                        events.push(old.incomplete(time_ns, "a device cancelled it"));
                    }
                }
            }
            // The receiver has everything, but this program may not.
            END => {
                if let Some(old) = self.transfers.remove(&(to, header.source)) {
                    events.push(old.incomplete(time_ns, "some packets were not heard"));
                }
            }
            _ => {}
        }
    }

    fn packet(&mut self, time_ns: u64, header: Header, data: &[u8], events: &mut Vec<Event>) {
        let key = (header.source, header.destination.unwrap_or(EVERYBODY));
        let Some((number, bytes)) = data.split_first() else {
            return;
        };
        let (Some(transfer), Ok(bytes)) = (self.transfers.get_mut(&key), bytes.try_into()) else {
            self.orphans += 1;
            return;
        };
        let place = usize::from(*number).checked_sub(1);
        let Some(place) = place.and_then(|at| transfer.packets.get_mut(at)) else {
            return;
        };
        *place = Some(bytes);
        transfer.last_ns = time_ns;
        let last = usize::from(*number) == transfer.packets.len();
        let complete = transfer.packets.iter().all(Option::is_some);
        // Only a transfer between two devices can repeat what is missing.
        if !complete && !(last && key.1 == EVERYBODY) {
            return;
        }
        let Some(transfer) = self.transfers.remove(&key) else {
            return;
        };
        if !complete {
            events.push(transfer.incomplete(time_ns, "some packets were not heard"));
            return;
        }
        if transfer.doubtful {
            events.push(transfer.incomplete(time_ns, "frames were lost while it arrived"));
            return;
        }
        let mut data: Vec<u8> = transfer.packets.into_iter().flatten().flatten().collect();
        data.truncate(transfer.size);
        events.push(Event::Message(Message {
            time_ns,
            header: transfer.header,
            data,
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXTENDED: u32 = 0x8000_0000;

    fn frame(id: u32, data: &[u8]) -> Frame {
        Frame::new(EXTENDED | id, data).expect("it is valid")
    }

    /// Joins frames that arrive every 10 ms.
    fn run(frames: &[Frame]) -> (Vec<Event>, Assembler) {
        let mut assembler = Assembler::default();
        let mut events = Vec::new();
        for (number, frame) in (1_u64..).zip(frames) {
            events.extend(assembler.add(number * 10_000_000, frame));
        }
        events.retain(|event| !matches!(event, Event::Announced { .. }));
        (events, assembler)
    }

    /// The announcement and the packets of a message for everybody.
    fn broadcast(source: u32, pgn: u32, data: &[u8]) -> Vec<Frame> {
        let size = u16::try_from(data.len()).expect("small").to_le_bytes();
        let packets = data.len().div_ceil(7) as u8;
        let group = pgn.to_le_bytes();
        let announcement = [
            BROADCAST, size[0], size[1], packets, 0xff, group[0], group[1], group[2],
        ];
        let mut frames = vec![frame(0x18ec_ff00 | source, &announcement)];
        for (number, part) in (1_u8..).zip(data.chunks(7)) {
            let mut packet = [0xff; 8];
            packet[0] = number;
            packet[1..=part.len()].copy_from_slice(part);
            frames.push(frame(0x18eb_ff00 | source, &packet));
        }
        frames
    }

    #[test]
    fn identifiers_give_group_source_and_destination() {
        let header = Header::of(&frame(0x0cf0_0400, &[])).expect("it is J1939");
        assert_eq!((header.priority, header.pgn), (3, 61444));
        assert_eq!((header.source, header.destination), (0, None));
        // A request from the panel to the engine.
        let header = Header::of(&frame(0x18ea_0003, &[])).expect("it is J1939");
        assert_eq!((header.priority, header.pgn), (6, 59904));
        assert_eq!((header.source, header.destination), (3, Some(0)));
        let header = Header::of(&frame(0x18ea_ff03, &[])).expect("it is J1939");
        assert_eq!((header.pgn, header.destination), (59904, None));
        // The second page.
        assert_eq!(
            Header::of(&frame(0x19f1_1234, &[])).expect("ok").pgn,
            0x1_f112
        );
        assert_eq!(Header::of(&frame(0x1af0_0400, &[])), None);
        assert_eq!(Header::of(&Frame::new(0x123, &[]).expect("ok")), None);
    }

    #[test]
    fn interleaved_sources_do_not_mix() {
        let (first, second) = (vec![0xaa; 20], vec![0xbb; 9]);
        let a = broadcast(0x00, 65226, &first);
        let b = broadcast(0x3d, 65226, &second);
        let mixed = [a[0], b[0], a[1], b[1], a[2], b[2], a[3]];
        let (events, _) = run(&mixed);
        let data: Vec<_> = events
            .iter()
            .map(|event| match event {
                Event::Message(message) => (message.header.source, message.data.clone()),
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(data, [(0x3d, second), (0x00, first)]);
    }

    #[test]
    fn a_missing_packet_is_named() {
        let mut frames = broadcast(0, 65226, &[1; 26]);
        frames.remove(2);
        let (events, assembler) = run(&frames);
        let [
            Event::Incomplete {
                header,
                missing,
                packets,
                ..
            },
        ] = &events[..]
        else {
            panic!("{events:?}");
        };
        assert_eq!((header.pgn, &missing[..], *packets), (65226, &[2][..], 4));
        assert_eq!(assembler.orphans(), 0);
    }

    #[test]
    fn a_message_that_stops_or_starts_again_is_incomplete() {
        let frames = broadcast(0, 65226, &[1; 26]);
        let (events, mut assembler) = run(&frames[..3]);
        assert!(events.is_empty());
        assert!(assembler.expire(1_000_000_000).is_empty());
        let late = assembler.expire(2_000_000_000);
        assert!(matches!(&late[..], [Event::Incomplete { missing, .. }] if *missing == [3, 4]));

        let again = [&frames[..2], &frames[..]].concat();
        let (events, _) = run(&again);
        assert!(matches!(
            &events[..],
            [Event::Incomplete { .. }, Event::Message(message)] if message.data == [1; 26]
        ));
    }

    #[test]
    fn frames_lost_make_a_message_doubtful() {
        let frames = broadcast(0, 65226, &[1; 26]);
        let mut assembler = Assembler::default();
        assembler.frames_lost();
        for frame in &frames[..3] {
            assembler.add(0, frame);
        }
        assembler.frames_lost();
        let mut events = Vec::new();
        for frame in &frames[3..] {
            events.extend(assembler.add(0, frame));
        }
        assert!(matches!(&events[..], [Event::Incomplete { missing, .. }] if missing.is_empty()));

        assembler.add(0, &frames[0]);
        let events = assembler.finish(1);
        assert!(matches!(&events[..], [Event::Incomplete { missing, .. }] if missing.len() == 4));
    }

    #[test]
    fn a_capture_that_starts_midway_shows_nothing_false() {
        let frames = broadcast(0, 65226, &[1; 26]);
        let (events, assembler) = run(&frames[2..]);
        assert_eq!((events.len(), assembler.orphans()), (0, 3));
    }

    /// From device 0x27 to device 0, which asks again for a packet.
    #[test]
    fn a_transfer_between_two_devices_can_repeat_packets() {
        let control = |id, data: [u8; 8]| frame(id, &data);
        let packet = |number| frame(0x18eb_0027, &[number; 8]);
        let start = control(0x18ec_0027, [16, 14, 0, 2, 2, 0xeb, 0xfe, 0]);
        let ask = control(0x18ec_2700, [17, 1, 1, 0xff, 0xff, 0xeb, 0xfe, 0]);
        let done = control(0x18ec_2700, [19, 14, 0, 2, 0xff, 0xeb, 0xfe, 0]);
        let (events, _) = run(&[start, ask, packet(2), ask, packet(1), done]);
        let [Event::Message(message)] = &events[..] else {
            panic!("{events:?}");
        };
        assert_eq!(message.header.destination, Some(0));
        assert_eq!(message.data, [[1; 7], [2; 7]].concat());

        let (events, _) = run(&[start, packet(1), done]);
        assert!(matches!(&events[..], [Event::Incomplete { missing, .. }] if *missing == [2]));
        let cancel = control(0x18ec_2700, [255, 1, 0xff, 0xff, 0xff, 0xeb, 0xfe, 0]);
        let (events, _) = run(&[start, cancel]);
        assert!(matches!(&events[..], [Event::Incomplete { .. }]));
    }
}
