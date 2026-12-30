// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: GPL-3.0-only

//! Everything that this program can say to a board. There is no message for the mesh
//! here, and nothing else writes to the port.

use crate::frames::frame;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Order {
    /// The board answers with its state, and with this number at the end of it.
    State(u32),
    /// Without anything for 15 minutes, the board stops talking. It has no number on
    /// purpose: with 1, the firmware announces itself by radio.
    KeepConnection,
}

impl Order {
    /// The bytes for the port: a `ToRadio` with `want_config_id`, or with an empty
    /// `heartbeat`.
    #[must_use]
    pub fn bytes(self) -> Vec<u8> {
        match self {
            Self::State(number) => {
                let mut content = vec![0x18];
                let mut rest = number;
                while rest > 0x7f {
                    content.push((rest & 0x7f) as u8 | 0x80);
                    rest >>= 7;
                }
                content.push(rest as u8);
                frame(&content)
            }
            Self::KeepConnection => frame(&[0x3a, 0x00]),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::{Value, fields};

    #[test]
    fn every_order_has_the_expected_bytes() {
        let state = [0x94, 0xc3, 0, 3, 0x18, 0xac, 0x02];
        assert_eq!(Order::State(300).bytes(), state);
        assert_eq!(Order::KeepConnection.bytes(), [0x94, 0xc3, 0, 2, 0x3a, 0]);
        for number in [1, 127, 128, u32::MAX] {
            let bytes = Order::State(number).bytes();
            // Only the field 3. The field 1 would be a packet for the mesh.
            let expected = [(3, Value::Number(number.into()))];
            assert_eq!(fields(&bytes[4..]).expect("it is whole"), expected);
        }
        // A new order has to come here.
        match Order::KeepConnection {
            Order::State(_) | Order::KeepConnection => {}
        }
    }

    /// Nothing else in the program may write to the port, nor name what transmits.
    #[test]
    fn the_program_cannot_send_a_packet() {
        let sources = [
            include_str!("board.rs"),
            include_str!("frames.rs"),
            include_str!("lib.rs"),
            include_str!("main.rs"),
            include_str!("messages.rs"),
            include_str!("wire.rs"),
        ];
        let calls: usize = sources
            .iter()
            .map(|text| text.matches("::write(port").count())
            .sum();
        assert_eq!(calls, 1);
        assert!(include_str!("main.rs").contains("order: Order"));
        for text in sources {
            // The definitions are only read: nothing in them can be encoded.
            assert!(!text.contains("fn encode") && !text.contains("AdminMessage"));
        }
    }
}
