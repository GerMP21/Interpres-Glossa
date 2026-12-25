// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Passive J1939: messages, parameters and fault codes from CAN frames.
//!
//! ```
//! use interpres_decoders::{
//!     can::parse_candump,
//!     j1939::{Assembler, Event, Value, Table},
//! };
//!
//! # #[cfg(feature = "tables")] {
//! let line = "(0.000000) can0 18FEEE00#6EFFFFFFFFFFFFFF";
//! let (time_ns, _, frame) = parse_candump(line).expect("it is a frame");
//! let events = Assembler::default().add(time_ns, &frame);
//! let Some(Event::Message(message)) = events.first() else { panic!("it is whole") };
//! for parameter in Table::base().of(message.header.pgn) {
//!     if let Value::Number(number) = parameter.value(&message.data) {
//!         // Engine coolant temperature: 70 °C
//!         println!("{}: {} {}", parameter.name, parameter.format(number), parameter.unit);
//!     }
//! }
//! # }
//! ```

use alloc::vec::Vec;

mod messages;
mod table;

pub use messages::{Assembler, Event, Header, Message};
pub use table::{Conflict, Definition, Table, Value};

/// Active faults, DM1.
pub const ACTIVE_FAULTS: u32 = 65226;
/// Previous faults, DM2.
pub const PREVIOUS_FAULTS: u32 = 65227;

/// State of a lamp that comes with the faults.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Lamp {
    /// It is off.
    Off,
    /// It is on.
    On,
    /// The device says that it does not work.
    Error,
    /// The device does not have it.
    NotAvailable,
}

/// The fault message of one device.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Faults {
    /// Names of the lamps with their state.
    pub lamps: [(&'static str, Lamp); 4],
    /// What fails. Empty if nothing does.
    pub faults: Vec<Fault>,
}

/// A fault that a device reports.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Fault {
    /// Which parameter has the problem.
    pub spn: u32,
    /// What the problem is.
    pub fmi: u8,
    /// Missing if the device does not count.
    pub occurrences: Option<u8>,
    /// Whether an old numbering was used, so `spn` can be another one.
    pub ambiguous_spn: bool,
}

impl Fault {
    /// What the failure mode means, from Scania's "CAN interface", issue 6.3.
    #[must_use]
    pub fn failure(&self) -> &'static str {
        match self.fmi {
            0 => "above normal (most severe)",
            1 => "below normal (most severe)",
            2 => "erratic data",
            3 => "voltage above normal",
            4 => "voltage below normal",
            5 => "current below normal",
            6 => "current above normal",
            7 => "the mechanical system does not respond",
            8 => "abnormal frequency",
            9 => "abnormal update rate",
            10 => "abnormal rate of change",
            11 => "unknown cause",
            12 => "bad intelligent device",
            13 => "out of calibration",
            14 => "special instructions",
            15 => "above normal (least severe)",
            16 => "above normal (moderately severe)",
            17 => "below normal (least severe)",
            18 => "below normal (moderately severe)",
            19 => "wrong data received from the network",
            20 => "data drifted high",
            21 => "data drifted low",
            31 => "the condition exists",
            _ => "reserved code",
        }
    }
}

/// Reads a complete DM1 or DM2. Nothing if its size is wrong.
#[must_use]
pub fn faults(data: &[u8]) -> Option<Faults> {
    let (lamps, codes) = data.split_first_chunk::<2>()?;
    // A single frame has one code and two bytes without use.
    let codes = if data.len() == 8 { &codes[..4] } else { codes };
    if codes.is_empty() || codes.len() % 4 != 0 {
        return None;
    }
    let lamp = |shift: u8| match lamps[0] >> shift & 3 {
        0 => Lamp::Off,
        1 => Lamp::On,
        2 => Lamp::Error,
        _ => Lamp::NotAvailable,
    };
    let fault = |code: &[u8; 4]| {
        let spn = u32::from(code[0]) | u32::from(code[1]) << 8 | u32::from(code[2] >> 5) << 16;
        let fmi = code[2] & 0x1f;
        // Zeros mean that there are no faults, and ones that nothing is known.
        let empty = (spn == 0 && fmi == 0) || *code == [0xff; 4];
        (!empty).then_some(Fault {
            spn,
            fmi,
            occurrences: Some(code[3] & 0x7f).filter(|count| *count != 0x7f),
            ambiguous_spn: code[3] & 0x80 != 0,
        })
    };
    Some(Faults {
        lamps: [
            ("malfunction", lamp(6)),
            ("red stop", lamp(4)),
            ("amber warning", lamp(2)),
            ("protection", lamp(0)),
        ],
        faults: codes.as_chunks().0.iter().filter_map(fault).collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_single_fault_and_its_lamps_are_read() {
        // SPN 110, coolant temperature, FMI 0, three times, with the amber lamp.
        let message = faults(&[0x04, 0xff, 110, 0, 0, 3, 0xff, 0xff]).expect("it is valid");
        assert_eq!(message.lamps[2], ("amber warning", Lamp::On));
        assert_eq!(message.lamps[1], ("red stop", Lamp::Off));
        let fault = message.faults[0];
        assert_eq!((fault.spn, fault.fmi, fault.occurrences), (110, 0, Some(3)));
        assert_eq!(fault.failure(), "above normal (most severe)");
        assert!(!fault.ambiguous_spn);
    }

    #[test]
    fn an_spn_uses_its_19_bits() {
        // SPN 520192 is 0x7f000.
        let message = faults(&[0, 0, 0x00, 0xf0, 0xe4, 0xff, 0, 0]).expect("it is valid");
        let fault = message.faults[0];
        assert_eq!((fault.spn, fault.fmi), (0x7_f000, 4));
        assert_eq!((fault.occurrences, fault.ambiguous_spn), (None, true));
    }

    #[test]
    fn no_faults_is_not_a_fault() {
        for data in [
            [0x00, 0xff, 0, 0, 0, 0, 0xff, 0xff],
            [0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff],
        ] {
            assert_eq!(faults(&data).expect("it is valid").faults, []);
        }
        for wrong in [&[][..], &[0], &[0, 0], &[0, 0, 1, 2, 3], &[0; 9]] {
            assert_eq!(faults(wrong), None);
        }
    }
}
