// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What the daemon and the helper say to each other, one message in each packet of
//! their socket.

use crate::filter::Address;

/// Longest message: the longest packet of the monitor, and what this adds.
pub const LARGEST: usize = 65536 + 64;

/// What the daemon asks for. Closing the socket also ends the capture.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Order {
    Start { address: Address, seconds: u16 },
    Stop,
}

impl Order {
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        match self {
            Self::Start { address, seconds } => {
                [&[1], &address[..], &seconds.to_le_bytes()].concat()
            }
            Self::Stop => vec![2],
        }
    }

    #[must_use]
    pub fn decode(message: &[u8]) -> Option<Self> {
        match message {
            [1, a, b, c, d, e, f, low, high] => Some(Self::Start {
                address: [*a, *b, *c, *d, *e, *f],
                seconds: u16::from_le_bytes([*low, *high]),
            }),
            [2] => Some(Self::Stop),
            _ => None,
        }
    }
}

/// Packets that are not in the file.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Counts {
    /// Of other devices, or that nobody could tell.
    pub others: u64,
    /// Of the chosen device, that can carry keys.
    pub keys: u64,
    /// That the kernel had to discard before anybody saw them.
    pub lost: u64,
}

/// What the helper answers.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Reply {
    /// Every packet since this moment is accounted for.
    Started,
    Packet {
        /// Since 1970, with the clock of the kernel.
        time_ns: u64,
        kind: u16,
        radio: u16,
        data: Vec<u8>,
    },
    /// The totals until now. They always come before the end.
    Counts(Counts),
    Ended {
        /// Whether it was because of the time.
        late: bool,
    },
    Failed {
        errno: i32,
    },
}

impl Reply {
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        match self {
            Self::Started => vec![1],
            Self::Packet {
                time_ns,
                kind,
                radio,
                data,
            } => [
                &[2],
                &time_ns.to_le_bytes()[..],
                &kind.to_le_bytes(),
                &radio.to_le_bytes(),
                data,
            ]
            .concat(),
            Self::Counts(Counts { others, keys, lost }) => {
                let mut message = vec![3];
                message.extend(
                    [others, keys, lost]
                        .map(|count| count.to_le_bytes())
                        .concat(),
                );
                message
            }
            Self::Ended { late } => vec![4, u8::from(*late)],
            Self::Failed { errno } => [&[5], &errno.to_le_bytes()[..]].concat(),
        }
    }

    #[must_use]
    pub fn decode(message: &[u8]) -> Option<Self> {
        let (kind, rest) = message.split_first()?;
        let long = |at: usize| Some(u64::from_le_bytes(rest.get(at..at + 8)?.try_into().ok()?));
        let short = |at: usize| Some(u16::from_le_bytes(rest.get(at..at + 2)?.try_into().ok()?));
        Some(match (kind, rest.len()) {
            (1, 0) => Self::Started,
            (2, 12..) => Self::Packet {
                time_ns: long(0)?,
                kind: short(8)?,
                radio: short(10)?,
                data: rest[12..].into(),
            },
            (3, 24) => Self::Counts(Counts {
                others: long(0)?,
                keys: long(8)?,
                lost: long(16)?,
            }),
            (4, 1) => Self::Ended { late: rest[0] != 0 },
            (5, 4) => Self::Failed {
                errno: i32::from_le_bytes(rest.try_into().ok()?),
            },
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_message_returns_and_no_other_is_accepted() {
        let orders = [
            Order::Start {
                address: [1, 2, 3, 4, 5, 6],
                seconds: 900,
            },
            Order::Stop,
        ];
        for order in orders {
            let message = order.encode();
            assert_eq!(Order::decode(&message), Some(order));
            assert_eq!(Order::decode(&[&*message, &[0]].concat()), None);
            assert_eq!(Order::decode(&message[1..]), None);
        }
        let replies = [
            Reply::Started,
            Reply::Packet {
                time_ns: 1 << 60,
                kind: 5,
                radio: 1,
                data: vec![1, 2, 3],
            },
            Reply::Counts(Counts {
                others: 1,
                keys: 2,
                lost: 3,
            }),
            Reply::Ended { late: true },
            Reply::Failed { errno: 1 },
        ];
        for reply in replies {
            assert_eq!(Reply::decode(&reply.encode()), Some(reply));
        }
        for wrong in [&[][..], &[0], &[1, 0], &[2, 1], &[3], &[5, 1], &[6]] {
            assert_eq!(Reply::decode(wrong), None);
        }
    }
}
