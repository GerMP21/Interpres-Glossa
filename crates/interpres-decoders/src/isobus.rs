// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Who is heard on an ISOBUS or J1939 network. It is only what was observed since
//! the capture started: a silent device can be there.
//!
//! ```
//! use interpres_decoders::{can::parse_candump, isobus::Network};
//!
//! let mut network = Network::new(1_250_000_000);
//! let line = "(0.000000) can0 18FEEE17#6EFFFFFFFFFFFFFF";
//! let (time_ns, _, frame) = parse_candump(line).expect("it is a frame");
//! network.frame(time_ns, &frame);
//! let node = network.nodes().next().expect("somebody sent it");
//! assert_eq!((node.address, node.frames), (0x17, 1));
//! // It never said its name, so nothing else is known about it.
//! assert!(node.name.is_none());
//! ```

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use crate::{
    can::Frame,
    j1939::{Event, Header, Message},
};

/// A device announces its name with its address.
const ADDRESS_CLAIM: u32 = 60928;
/// Asks for a message.
const REQUEST: u32 = 59904;
/// Accepts or rejects a request.
const ACKNOWLEDGMENT: u32 = 59392;
/// A device that could not get an address.
const NO_ADDRESS: u8 = 254;

/// The 64 bits that identify a device, from J1939/81 and ISO 11783-5. The layout is
/// the one that Kvaser publishes; `SOURCES.md` has the address.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Name(pub u64);

impl Name {
    fn bits(self, start: u32, count: u32) -> u32 {
        let mask = (1_u64 << count) - 1;
        u32::try_from(self.0 >> start & mask).unwrap_or_default()
    }

    /// Usually the serial number.
    #[must_use]
    pub fn identity(self) -> u32 {
        self.bits(0, 21)
    }

    /// Number that SAE and AEF give to each manufacturer.
    #[must_use]
    pub fn manufacturer(self) -> u32 {
        self.bits(21, 11)
    }

    /// Tells apart devices with the same function.
    #[must_use]
    pub fn function_instance(self) -> u32 {
        self.bits(35, 5)
    }

    /// What the device does, as a number.
    #[must_use]
    pub fn function(self) -> u32 {
        self.bits(40, 8)
    }

    /// In which kind of machine or implement it is, as a number.
    #[must_use]
    pub fn device_class(self) -> u32 {
        self.bits(49, 7)
    }

    /// For which industry it is, as a number.
    #[must_use]
    pub fn industry_group(self) -> u32 {
        self.bits(60, 3)
    }

    /// The name of its industry.
    #[must_use]
    pub fn industry(self) -> &'static str {
        match self.industry_group() {
            0 => "any industry",
            1 => "road vehicles",
            2 => "agriculture and forestry",
            3 => "construction",
            4 => "marine",
            5 => "industrial",
            _ => "reserved",
        }
    }

    /// The most common functions, from the public list of isobus.net. The rest only
    /// have their number.
    #[must_use]
    pub fn function_name(self) -> Option<&'static str> {
        let agricultural = self.industry_group() == 2 && self.device_class() == 0;
        Some(match self.function() {
            0 => "engine",
            3 => "transmission",
            6 => "rear power take-off",
            9 => "brakes",
            16 => "steering",
            19 => "instrument cluster",
            21 => "cab climate",
            23 => "navigation",
            25 => "network interconnection",
            26 => "body",
            28 => "off-vehicle gateway",
            29 => "virtual terminal",
            33 => "system monitor",
            61 => "file server or printer",
            66 => "input and output",
            128 if agricultural => "display",
            129 if agricultural => "operator controls",
            130 if agricultural => "task controller",
            134 if agricultural => "tractor",
            142 if agricultural => "TIM server",
            _ => return None,
        })
    }
}

/// A name that was announced.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Claim {
    /// When it was heard, in nanoseconds.
    pub time_ns: u64,
    /// Who announced it.
    pub name: Name,
    /// Missing if the device could not get one.
    pub address: Option<u8>,
}

/// Activity of an address.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Node {
    /// The number of its messages.
    pub address: u8,
    /// The last name announced from this address, if any was heard.
    pub name: Option<Name>,
    /// Frames that it sent.
    pub frames: u64,
    /// When the first one was heard, in nanoseconds.
    pub first_ns: u64,
    /// When the last one was heard, in nanoseconds.
    pub last_ns: u64,
}

/// A request that had no response in time.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Unanswered {
    /// When it was asked, in nanoseconds.
    pub time_ns: u64,
    /// Address that asked.
    pub source: u8,
    /// Missing if it was for everybody.
    pub destination: Option<u8>,
    /// Group of parameters that it asked for.
    pub pgn: u32,
    /// Whether frames were lost meanwhile, so the response could be one of them.
    pub frames_lost: bool,
}

/// What was observed on a network.
pub struct Network {
    wait_ns: u64,
    nodes: BTreeMap<u8, Node>,
    claims: Vec<Claim>,
    pending: Vec<Unanswered>,
    unanswered: Vec<Unanswered>,
    /// Unanswered requests that did not fit.
    more_unanswered: u64,
    now_ns: u64,
}

/// Longest histories, since a broken network could fill the memory.
const MAX_HISTORY: usize = 1000;

impl Network {
    /// A response is expected within `wait_ns` nanoseconds.
    #[must_use]
    pub fn new(wait_ns: u64) -> Self {
        Self {
            wait_ns,
            nodes: BTreeMap::new(),
            claims: Vec::new(),
            pending: Vec::new(),
            unanswered: Vec::new(),
            more_unanswered: 0,
            now_ns: 0,
        }
    }

    /// Some frames were lost.
    pub fn frames_lost(&mut self) {
        for request in &mut self.pending {
            request.frames_lost = true;
        }
    }

    /// Counts the frame of a device. What it says comes later, with [`Self::add`].
    pub fn frame(&mut self, time_ns: u64, frame: &Frame) {
        if let Some(header) = Header::of(frame) {
            self.heard(time_ns, header.source);
        }
    }

    /// Adds what an [`Assembler`](crate::j1939::Assembler) gives.
    pub fn add(&mut self, event: &Event) {
        let (time_ns, header) = match event {
            Event::Message(message) => (message.time_ns, message.header),
            Event::Announced { time_ns, header }
            | Event::Incomplete {
                time_ns, header, ..
            } => (*time_ns, *header),
        };
        // The answer counts even if this program did not hear it whole.
        self.answer(header.pgn, header.source);
        self.advance(time_ns);
        if let Event::Message(message) = event {
            self.message(message);
        }
    }

    /// Requests without a response until `time_ns`.
    pub fn advance(&mut self, time_ns: u64) {
        self.now_ns = self.now_ns.max(time_ns);
        let limit = self.now_ns.saturating_sub(self.wait_ns);
        let late = self
            .pending
            .extract_if(.., |request| request.time_ns < limit);
        for request in late {
            if self.unanswered.len() < MAX_HISTORY {
                self.unanswered.push(request);
            } else {
                self.more_unanswered += 1;
            }
        }
    }

    fn heard(&mut self, time_ns: u64, address: u8) {
        if address >= NO_ADDRESS {
            return;
        }
        let node = self.nodes.entry(address).or_insert(Node {
            address,
            name: None,
            frames: 0,
            first_ns: time_ns,
            last_ns: time_ns,
        });
        node.frames += 1;
        node.last_ns = time_ns;
    }

    /// `source` sent `pgn`, which answers whoever asked for it.
    fn answer(&mut self, pgn: u32, source: u8) {
        self.pending.retain(|request| {
            let expected = request.destination.is_none_or(|to| to == source);
            request.pgn != pgn || !expected || request.source == source
        });
    }

    fn message(&mut self, message: &Message) {
        let Header {
            source,
            destination,
            pgn,
            ..
        } = message.header;
        match pgn {
            ADDRESS_CLAIM => {
                let Ok(name) = <[u8; 8]>::try_from(&message.data[..]) else {
                    return;
                };
                self.claim(message.time_ns, Name(u64::from_le_bytes(name)), source);
            }
            REQUEST => {
                let [a, b, c, ..] = message.data[..] else {
                    return;
                };
                let request = Unanswered {
                    time_ns: message.time_ns,
                    source,
                    destination,
                    pgn: u32::from_le_bytes([a, b, c, 0]),
                    frames_lost: false,
                };
                // Repeating it does not give more time to the first one.
                let same = |other: &Unanswered| {
                    (other.source, other.destination, other.pgn)
                        == (request.source, request.destination, request.pgn)
                };
                if self.pending.len() < MAX_HISTORY && !self.pending.iter().any(same) {
                    self.pending.push(request);
                }
            }
            // A rejection is also a response.
            ACKNOWLEDGMENT => {
                if let [_, _, _, _, _, a, b, c] = message.data[..] {
                    self.answer(u32::from_le_bytes([a, b, c, 0]), source);
                }
            }
            _ => {}
        }
    }

    fn claim(&mut self, time_ns: u64, name: Name, source: u8) {
        let address = Some(source).filter(|address| *address < NO_ADDRESS);
        // Devices repeat their claim when somebody asks for it.
        let last = self.claims.iter().rev().find(|claim| claim.name == name);
        let owner = self.nodes.get(&source).and_then(|node| node.name);
        let repeated = last.is_some_and(|last| last.address == address)
            && (address.is_none() || owner == Some(name));
        if !repeated && self.claims.len() < MAX_HISTORY {
            self.claims.push(Claim {
                time_ns,
                name,
                address,
            });
        }
        if let Some(node) = self.nodes.get_mut(&source) {
            node.name = Some(name);
        }
    }

    /// Addresses that sent something, in order.
    pub fn nodes(&self) -> impl Iterator<Item = &Node> {
        self.nodes.values()
    }

    /// Announced names in order, without repetitions.
    #[must_use]
    pub fn claims(&self) -> &[Claim] {
        &self.claims
    }

    /// Addresses that more than one name announced, with those names in the order
    /// in which they did it.
    #[must_use]
    pub fn conflicts(&self) -> Vec<(u8, Vec<Name>)> {
        let mut by_address = BTreeMap::<u8, Vec<Name>>::new();
        for claim in &self.claims {
            let Some(address) = claim.address else {
                continue;
            };
            let names = by_address.entry(address).or_default();
            if !names.contains(&claim.name) {
                names.push(claim.name);
            }
        }
        by_address.retain(|_, names| names.len() > 1);
        by_address.into_iter().collect()
    }

    /// Requests that still have time.
    #[must_use]
    pub fn waiting(&self) -> usize {
        self.pending.len()
    }

    /// The requests without a response, from the oldest.
    #[must_use]
    pub fn unanswered(&self) -> &[Unanswered] {
        &self.unanswered
    }

    /// How many more there were.
    #[must_use]
    pub fn more_unanswered(&self) -> u64 {
        self.more_unanswered
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::j1939::Assembler;

    const MS: u64 = 1_000_000;
    /// A virtual terminal and a tractor, both agricultural.
    const TERMINAL: u64 = 0xa000_1d00_2aa0_0001;
    const TRACTOR: u64 = 0xa000_8600_2aa0_0002;

    struct Traffic {
        assembler: Assembler,
        network: Network,
    }

    impl Traffic {
        fn new() -> Self {
            Self {
                assembler: Assembler::default(),
                network: Network::new(1250 * MS),
            }
        }

        fn send(&mut self, ms: u64, id: u32, data: &[u8]) {
            let frame = Frame::new(0x8000_0000 | id, data).expect("it is valid");
            self.network.frame(ms * MS, &frame);
            for event in self.assembler.add(ms * MS, &frame) {
                self.network.add(&event);
            }
        }

        fn claim(&mut self, ms: u64, address: u8, name: u64) {
            self.send(ms, 0x18ee_ff00 | u32::from(address), &name.to_le_bytes());
        }

        /// Address 0x26 asks for the hours.
        fn ask(&mut self, ms: u64, to: u8) {
            let id = 0x18ea_0026 | u32::from(to) << 8;
            self.send(ms, id, &[0xe5, 0xfe, 0]);
        }

        fn unanswered(&mut self, ms: u64) -> Vec<Unanswered> {
            self.network.advance(ms * MS);
            self.network.unanswered().to_vec()
        }
    }

    #[test]
    fn names_are_decoded() {
        let name = Name(TERMINAL);
        assert_eq!(name.function_name(), Some("virtual terminal"));
        assert_eq!((name.industry_group(), name.device_class()), (2, 0));
        assert_eq!((name.manufacturer(), name.identity()), (0x155, 1));
        assert_eq!(Name(TRACTOR).function_name(), Some("tractor"));
        // The same number is another function in other industries.
        assert_eq!(Name(TRACTOR & 0x8fff_ffff_ffff_ffff).function_name(), None);
    }

    #[test]
    fn a_node_without_a_claim_has_no_name() {
        let mut traffic = Traffic::new();
        traffic.send(10, 0x0cf0_0400, &[0xff; 8]);
        traffic.send(20, 0x0cf0_0400, &[0xff; 8]);
        traffic.claim(30, 0x26, TERMINAL);
        let nodes: Vec<_> = traffic.network.nodes().copied().collect();
        assert_eq!(nodes.len(), 2);
        assert_eq!(
            (nodes[0].address, nodes[0].name, nodes[0].frames),
            (0, None, 2)
        );
        assert_eq!((nodes[0].first_ns, nodes[0].last_ns), (10 * MS, 20 * MS));
        assert_eq!(nodes[1].name, Some(Name(TERMINAL)));
    }

    #[test]
    fn a_change_of_address_keeps_its_history() {
        let mut traffic = Traffic::new();
        traffic.claim(10, 0x26, TERMINAL);
        traffic.claim(20, 0x26, TERMINAL);
        traffic.claim(30, 0x80, TERMINAL);
        traffic.claim(40, NO_ADDRESS, TERMINAL);
        let claims: Vec<_> = traffic.network.claims().iter().map(|c| c.address).collect();
        assert_eq!(claims, [Some(0x26), Some(0x80), None]);
        assert!(traffic.network.conflicts().is_empty());
        assert_eq!(traffic.network.nodes().count(), 2);
    }

    #[test]
    fn two_names_in_an_address_are_a_conflict() {
        let mut traffic = Traffic::new();
        traffic.claim(10, 0x26, TRACTOR);
        traffic.claim(20, 0x26, TERMINAL);
        traffic.claim(30, 0x26, TRACTOR);
        let expected = vec![(0x26, vec![Name(TRACTOR), Name(TERMINAL)])];
        assert_eq!(traffic.network.conflicts(), expected);
        assert_eq!(traffic.network.claims().len(), 3);
    }

    #[test]
    fn answers_and_rejections_are_responses() {
        let mut traffic = Traffic::new();
        traffic.ask(0, 0);
        traffic.send(100, 0x18fe_e500, &[0; 8]);
        traffic.ask(200, 3);
        // Negative acknowledgment of address 3 about the same message.
        let rejection = [1, 0xff, 0xff, 0xff, 0x26, 0xe5, 0xfe, 0];
        traffic.send(300, 0x18e8_ff03, &rejection);
        assert_eq!(traffic.unanswered(5000), []);
        // An announcement of a long response arrives in time.
        traffic.ask(6000, 0);
        let announcement = [32, 20, 0, 3, 0xff, 0xe5, 0xfe, 0];
        traffic.send(6100, 0x18ec_ff00, &announcement);
        assert_eq!(traffic.unanswered(9000), []);
    }

    #[test]
    fn silence_and_the_wrong_device_are_not_a_response() {
        let mut traffic = Traffic::new();
        traffic.ask(1000, 0);
        // The same message from another device.
        traffic.send(1100, 0x18fe_e503, &[0; 8]);
        assert_eq!(traffic.unanswered(2000), [], "there is still time");
        assert_eq!(traffic.network.waiting(), 1);
        traffic.ask(2100, 0);
        let found = traffic.unanswered(2300);
        let [request] = found[..] else {
            panic!("{found:?}");
        };
        assert_eq!((request.source, request.destination), (0x26, Some(0)));
        assert_eq!((request.pgn, request.time_ns), (65253, 1000 * MS));
        assert!(!request.frames_lost);
    }

    #[test]
    fn a_request_to_everybody_needs_any_response() {
        let mut traffic = Traffic::new();
        traffic.ask(0, 255);
        traffic.send(100, 0x18fe_e503, &[0; 8]);
        assert_eq!(traffic.unanswered(3000), []);
        traffic.ask(4000, 255);
        assert_eq!(traffic.unanswered(9000)[0].destination, None);
    }

    #[test]
    fn lost_frames_are_said_next_to_the_request() {
        let mut traffic = Traffic::new();
        traffic.ask(0, 0);
        traffic.network.frames_lost();
        traffic.ask(500, 3);
        let found = traffic.unanswered(5000);
        let lost: Vec<_> = found
            .iter()
            .map(|r| (r.destination, r.frames_lost))
            .collect();
        assert_eq!(lost, [(Some(0), true), (Some(3), false)]);
    }
}
