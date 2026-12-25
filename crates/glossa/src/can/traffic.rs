// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What a CAN bus said, understood outside the thread of the interface.

use std::collections::BTreeMap;

use interpres_client::{Losses, StreamRecord};
use interpres_decoders::{
    can::{Frame, Statistics},
    isobus::Network,
    j1939::{self, Assembler, Event, Faults, Header, Message},
};

/// How long a device has to answer a request.
const ANSWER_NS: u64 = 1_250_000_000;
/// What arrived can take this time to reach this program.
const DELIVERY_NS: u64 = 300_000_000;
/// Most different messages and identifiers. A broken bus could invent any number.
const LIMIT: usize = 8192;

/// Group of parameters, source and destination.
pub type Route = (u32, u8, Option<u8>);
/// Whether it is extended, and the identifier.
pub type Id = (bool, u32);

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Content {
    Complete(Vec<u8>),
    /// It cannot be used.
    Incomplete(Gap),
}

/// What is wrong with a message.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Gap {
    pub reason: &'static str,
    /// Numbers of the packets that did not arrive.
    pub missing: Vec<u8>,
    pub packets: u8,
}

/// The last message of a route.
#[derive(Clone, Debug)]
pub struct Heard {
    pub time_ns: u64,
    pub changed_ns: u64,
    pub content: Content,
}

/// What a device said about its faults. A message that arrived wrong does not
/// erase the previous one.
#[derive(Clone, Debug, Default)]
pub struct Report {
    pub last: Option<(u64, Faults)>,
    pub gap: Option<(u64, Gap)>,
}

pub struct Traffic {
    pub statistics: Statistics,
    /// The last data of each identifier, and when it changed.
    changes: BTreeMap<Id, (Frame, u64)>,
    assembler: Assembler,
    pub network: Network,
    pub messages: BTreeMap<Route, Heard>,
    /// By group, for active and previous faults, and source.
    pub faults: BTreeMap<(u32, u8), Report>,
    /// Messages that did not fit.
    pub unlisted: u64,
    pub lost: Losses,
    pub started_ns: u64,
    /// The last time that is known.
    pub now_ns: u64,
    /// How far the clock of another computer is ahead of this one, once it is known.
    ahead_ns: Option<i128>,
    /// Why the capture closed.
    pub ended: Option<String>,
}

impl Traffic {
    #[must_use]
    pub fn new(now_ns: u64) -> Self {
        Self {
            statistics: Statistics::default(),
            changes: BTreeMap::new(),
            assembler: Assembler::default(),
            network: Network::new(ANSWER_NS),
            messages: BTreeMap::new(),
            faults: BTreeMap::new(),
            unlisted: 0,
            lost: Losses::default(),
            started_ns: now_ns,
            now_ns,
            ahead_ns: Some(0),
            ended: None,
        }
    }

    /// For the traffic of another computer, with its own clock.
    #[must_use]
    pub fn of_another(now_ns: u64) -> Self {
        Self {
            ahead_ns: None,
            ..Self::new(now_ns)
        }
    }

    /// Learns the clock of the other computer from a record that arrives now. The one
    /// that took the least to arrive knows it best.
    pub fn compare_clocks(&mut self, record: &StreamRecord, now_ns: u64) {
        let StreamRecord::Data { time_ns, .. } = record else {
            return;
        };
        let ahead = i128::from(*time_ns) - i128::from(now_ns);
        if self.ahead_ns.is_none() {
            self.started_ns = shift(self.started_ns, ahead);
            self.now_ns = *time_ns;
        }
        self.ahead_ns = Some(self.ahead_ns.map_or(ahead, |known| known.max(ahead)));
    }

    pub fn record(&mut self, record: &StreamRecord) {
        match record {
            StreamRecord::Data { time_ns, data, .. } => {
                if let Some(frame) = Frame::decode(data) {
                    self.frame(*time_ns, &frame);
                }
            }
            StreamRecord::Loss(losses) => {
                self.lost = *losses;
                self.assembler.frames_lost();
                self.network.frames_lost();
            }
            StreamRecord::End { reason } => self.ended = Some(reason.clone()),
            StreamRecord::Hello { .. } | StreamRecord::Errors(_) => {}
        }
    }

    fn frame(&mut self, time_ns: u64, frame: &Frame) {
        self.now_ns = self.now_ns.max(time_ns);
        self.statistics.add(time_ns, frame);
        if frame.is_error() {
            return;
        }
        let id = (frame.is_extended(), frame.id());
        let has_place = self.changes.len() < LIMIT;
        match self.changes.get_mut(&id) {
            Some((last, _)) if last == frame => {}
            Some(known) => *known = (*frame, time_ns),
            None if has_place => {
                self.changes.insert(id, (*frame, time_ns));
            }
            None => {}
        }
        self.network.frame(time_ns, frame);
        for event in self.assembler.add(time_ns, frame) {
            self.event(event);
        }
    }

    /// Time also passes without traffic. It does nothing after the end.
    pub fn advance(&mut self, now_ns: u64) {
        let Some(ahead) = self.ahead_ns.filter(|_| self.ended.is_none()) else {
            return;
        };
        let now_ns = shift(now_ns, ahead);
        self.now_ns = self.now_ns.max(now_ns);
        let heard_ns = now_ns.saturating_sub(DELIVERY_NS);
        for event in self.assembler.expire(heard_ns) {
            self.event(event);
        }
        self.network.advance(heard_ns);
    }

    fn event(&mut self, event: Event) {
        self.network.add(&event);
        match event {
            Event::Announced { .. } => {}
            Event::Message(Message {
                time_ns,
                header,
                data,
            }) => {
                if is_faults(header.pgn) {
                    let report = self.faults.entry((header.pgn, header.source)).or_default();
                    if let Some(faults) = j1939::faults(&data) {
                        *report = Report {
                            last: Some((time_ns, faults)),
                            gap: None,
                        };
                    } else {
                        report.gap = Some((time_ns, Gap::size()));
                    }
                }
                self.heard(time_ns, &header, Content::Complete(data));
            }
            Event::Incomplete {
                time_ns,
                header,
                missing,
                packets,
                reason,
            } => {
                let gap = Gap {
                    reason,
                    missing,
                    packets,
                };
                if is_faults(header.pgn) {
                    let report = self.faults.entry((header.pgn, header.source)).or_default();
                    report.gap = Some((time_ns, gap.clone()));
                }
                self.heard(time_ns, &header, Content::Incomplete(gap));
            }
        }
    }

    fn heard(&mut self, time_ns: u64, header: &Header, content: Content) {
        let route = (header.pgn, header.source, header.destination);
        let has_place = self.messages.len() < LIMIT;
        match self.messages.get_mut(&route) {
            Some(heard) => {
                heard.time_ns = time_ns;
                if heard.content != content {
                    heard.changed_ns = time_ns;
                    heard.content = content;
                }
            }
            None if has_place => {
                let heard = Heard {
                    time_ns,
                    changed_ns: time_ns,
                    content,
                };
                self.messages.insert(route, heard);
            }
            None => self.unlisted += 1,
        }
    }

    /// When the data of an identifier changed.
    #[must_use]
    pub fn changed_ns(&self, id: Id) -> Option<u64> {
        self.changes.get(&id).map(|known| known.1)
    }

    /// How long ago something happened.
    #[must_use]
    pub fn since(&self, time_ns: u64) -> u64 {
        self.now_ns.saturating_sub(time_ns)
    }
}

fn shift(time_ns: u64, ahead_ns: i128) -> u64 {
    u64::try_from(i128::from(time_ns) + ahead_ns).unwrap_or(0)
}

impl Gap {
    fn size() -> Self {
        Self {
            reason: WRONG_SIZE,
            missing: Vec::new(),
            packets: 0,
        }
    }
}

pub const WRONG_SIZE: &str = "its size is wrong";

/// Whether a group is a list of faults.
#[must_use]
pub fn is_faults(pgn: u32) -> bool {
    [j1939::ACTIVE_FAULTS, j1939::PREVIOUS_FAULTS].contains(&pgn)
}

#[cfg(test)]
mod tests {
    use interpres_decoders::can::parse_candump;

    use super::*;

    const SECOND: u64 = 1_000_000_000;

    fn data(time_ns: u64, frame: &str) -> StreamRecord {
        let line = format!("(0.000000) can0 {frame}");
        let (_, _, frame) = parse_candump(&line).expect("it is a frame");
        StreamRecord::Data {
            sequence: 0,
            time_ns,
            data: frame.encode(),
        }
    }

    /// A DM1 of three codes in two packets, from the engine.
    const LONG: [&str; 3] = [
        "18ECFF00#200E0002FFCAFE00",
        "18EBFF00#01041F6E0000036E",
        "18EBFF00#020004024006FFFF",
    ];

    #[test]
    fn a_fault_message_of_several_packets_is_joined() {
        let mut traffic = Traffic::new(0);
        for (n, frame) in LONG.iter().enumerate() {
            assert!(traffic.faults.is_empty(), "not before the last packet");
            traffic.record(&data(SECOND + n as u64 * 50_000_000, frame));
        }
        let report = &traffic.faults[&(j1939::ACTIVE_FAULTS, 0)];
        let (_, faults) = report.last.as_ref().expect("it is complete");
        assert_eq!(faults.faults.len(), 3);
        assert_eq!(faults.faults[0].spn, 110);
    }

    #[test]
    fn a_missing_packet_does_not_erase_the_previous_faults() {
        let mut traffic = Traffic::new(0);
        traffic.record(&data(SECOND, "18FECA00#04FF6E000003FFFF"));
        for frame in &LONG[..2] {
            traffic.record(&data(2 * SECOND, frame));
        }
        traffic.advance(10 * SECOND);
        let report = &traffic.faults[&(j1939::ACTIVE_FAULTS, 0)];
        assert_eq!(report.last.as_ref().map(|last| last.0), Some(SECOND));
        let (_, gap) = report.gap.as_ref().expect("it is known");
        assert_eq!((gap.missing.clone(), gap.packets), (vec![2], 2));
    }

    #[test]
    fn nothing_moves_after_the_end() {
        let mut traffic = Traffic::new(0);
        traffic.record(&data(SECOND, "123#01"));
        traffic.record(&StreamRecord::End {
            reason: "closed".into(),
        });
        traffic.advance(50 * SECOND);
        assert_eq!(traffic.now_ns, SECOND);
    }

    #[test]
    fn another_computer_has_its_own_clock() {
        // This clock says 100 s when the other one says 7000 s.
        let mut traffic = Traffic::of_another(100 * SECOND);
        traffic.advance(105 * SECOND);
        assert_eq!(traffic.statistics.frames(), 0);
        let mut arrive = |time: u64, now: u64| {
            let record = data(time * SECOND, "123#01");
            traffic.compare_clocks(&record, now * SECOND);
            traffic.record(&record);
        };
        // The first one arrives late.
        arrive(7008, 110);
        arrive(7011, 111);
        traffic.advance(113 * SECOND);
        assert_eq!(traffic.now_ns, 7013 * SECOND);
        assert_eq!(traffic.since(7011 * SECOND), 2 * SECOND);
    }

    #[test]
    fn a_change_is_only_a_different_content() {
        let mut traffic = Traffic::new(0);
        for (time, frame) in [(1, "123#01"), (2, "123#01"), (3, "123#02"), (4, "123#02")] {
            traffic.record(&data(time, frame));
        }
        assert_eq!(traffic.changed_ns((false, 0x123)), Some(3));
        assert_eq!(traffic.changed_ns((true, 0x123)), None);
    }
}
