// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Decides which packets belong to the chosen device and can be saved. It only does
//! calculations, so that all of it can be tested.
//!
//! The packets are those of the Bluetooth Core Specification 5.4, volume 4, part E, and
//! volume 3, part A. The numbers of the monitor are those of `btsnoop(7)`.
//!
//! What is not known is not saved. A list of what to remove would let through whatever
//! nobody thought of.

use std::collections::HashMap;

/// An address in the order in which people write it.
pub type Address = [u8; 6];

/// Kinds of packets of the monitor, from `btsnoop(7)`.
mod kind {
    pub const NEW_INDEX: u16 = 0;
    pub const DELETED_INDEX: u16 = 1;
    pub const COMMAND: u16 = 2;
    pub const EVENT: u16 = 3;
    pub const ACL_SENT: u16 = 4;
    pub const ACL_RECEIVED: u16 = 5;
    pub const OPEN_INDEX: u16 = 8;
    pub const CLOSE_INDEX: u16 = 9;
    pub const INDEX_INFO: u16 = 10;
}

/// What to do with a packet.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Verdict {
    Keep,
    /// It belongs to another device, or nobody can tell.
    Other,
    /// It is of the chosen device, and can carry keys.
    Key,
}

/// The channel of L2CAP that a direction of a connection is using now.
#[derive(Clone, Copy)]
struct Message {
    /// Bytes that are still to come in other packets.
    left: usize,
    verdict: Verdict,
}

/// What is known since the capture started.
pub struct Filter {
    address: Address,
    /// Connections of the chosen device: radio and number.
    connections: HashMap<(u16, u16), [Option<Message>; 2]>,
    /// Whether the last command of each kind was kept, since its status does not say
    /// whose it is.
    commands: HashMap<(u16, u16), bool>,
}

impl Filter {
    #[must_use]
    pub fn new(address: Address) -> Self {
        Self {
            address,
            connections: HashMap::new(),
            commands: HashMap::new(),
        }
    }

    /// Looks at one packet, in the order in which they happened.
    pub fn look(&mut self, kind: u16, radio: u16, data: &[u8]) -> Verdict {
        match kind {
            kind::NEW_INDEX | kind::OPEN_INDEX | kind::INDEX_INFO => Verdict::Keep,
            // Its connections do not exist any more, and their numbers are reused.
            kind::DELETED_INDEX | kind::CLOSE_INDEX => {
                self.connections.retain(|(own, _), _| *own != radio);
                self.commands.retain(|(own, _), _| *own != radio);
                Verdict::Keep
            }
            kind::COMMAND => self.command(radio, data).unwrap_or(Verdict::Other),
            kind::EVENT => self.event(radio, data).unwrap_or(Verdict::Other),
            kind::ACL_SENT => self.message(radio, 0, data).unwrap_or(Verdict::Other),
            kind::ACL_RECEIVED => self.message(radio, 1, data).unwrap_or(Verdict::Other),
            // Audio, other programs, the control of the system, whose messages have
            // keys, and what does not exist yet.
            _ => Verdict::Other,
        }
    }

    /// Whether 6 bytes are the chosen address. It is sent backwards.
    fn is_chosen(&self, address: &[u8]) -> bool {
        address.iter().rev().eq(&self.address)
    }

    fn is_own(&self, radio: u16, handle: Option<u16>) -> Option<bool> {
        Some(self.connections.contains_key(&(radio, handle? & 0x0fff)))
    }

    fn command(&mut self, radio: u16, data: &[u8]) -> Option<Verdict> {
        let opcode = number(data, 0)?;
        let parameters = data.get(3..)?;
        if parameters.len() != usize::from(data[2]) {
            return None;
        }
        let keep = match opcode {
            // Reset, and starting and stopping scans: they only change the radio.
            0x0c03 | 0x200c | 0x2042 => true,
            // Disconnect, read the signal, the power, the version or the features, and
            // change the parameters, the length or the speed of a connection.
            0x0406 | 0x1405 | 0x0c2d | 0x041d | 0x2013 | 0x2016 | 0x2020 | 0x2021 | 0x2022
            | 0x2030 | 0x2032 => self.is_own(radio, number(parameters, 0))?,
            // Create a connection. With a list of devices, the address means nothing.
            0x200d => parameters.get(4)? == &0 && self.is_chosen(parameters.get(6..12)?),
            0x2043 => parameters.first()? == &0 && self.is_chosen(parameters.get(3..9)?),
            // Among the rest are the ones that carry keys, such as 0x2019.
            _ => false,
        };
        self.commands.insert((radio, opcode), keep);
        keep.then_some(Verdict::Keep)
    }

    fn event(&mut self, radio: u16, data: &[u8]) -> Option<Verdict> {
        let parameters = data.get(2..)?;
        if parameters.len() != usize::from(data[1]) {
            return None;
        }
        let keep = match data[0] {
            // Disconnection.
            0x05 => {
                let handle = number(parameters, 1)?;
                let own = self.is_own(radio, Some(handle))?;
                if parameters[0] == 0 {
                    self.connections.remove(&(radio, handle & 0x0fff));
                }
                own
            }
            // Encryption is on, in two versions, or has another key, which is not in the
            // event. The version of the other radio.
            0x08 | 0x59 | 0x30 | 0x0c => self.is_own(radio, number(parameters, 1))?,
            0x0e => self.completed(radio, parameters)?,
            0x0f => {
                let opcode = number(parameters, 2)?;
                self.commands.get(&(radio, opcode)).copied()?
            }
            // How many packets of each connection were sent.
            0x13 => {
                let (connections, rest) = parameters.get(1..)?.as_chunks::<4>();
                rest.is_empty()
                    && !connections.is_empty()
                    && connections.len() == usize::from(parameters[0])
                    && connections
                        .iter()
                        .all(|one| self.is_own(radio, number(one, 0)) == Some(true))
            }
            0x3e => return self.low_energy(radio, parameters),
            _ => false,
        };
        keep.then_some(Verdict::Keep)
    }

    /// The result of a command that ended.
    fn completed(&self, radio: u16, parameters: &[u8]) -> Option<bool> {
        let opcode = number(parameters, 1)?;
        match opcode {
            0x0c03 | 0x200c | 0x2042 => Some(parameters.len() == 4),
            0x1405 | 0x0c2d | 0x2020 | 0x2021 | 0x2022 | 0x2030 => {
                self.is_own(radio, number(parameters, 4))
            }
            // Such as the random numbers and the encryption that make the keys.
            _ => None,
        }
    }

    fn low_energy(&mut self, radio: u16, parameters: &[u8]) -> Option<Verdict> {
        let event = parameters.get(1..)?;
        let keep = match parameters[0] {
            // A connection, in three versions.
            version @ (0x01 | 0x0a | 0x29) => {
                let key = (radio, number(event, 1)? & 0x0fff);
                let mut own = self.is_chosen(event.get(5..11)?);
                if version != 0x01 {
                    // The address that the device is using now, if it hides its own.
                    own |= self.is_chosen(event.get(17..23)?);
                }
                if event[0] == 0 {
                    // The number may have been of another device.
                    self.connections.remove(&key);
                    if own {
                        self.connections.insert(key, [None; 2]);
                    }
                }
                own
            }
            // Announcements. Several of them can come together, which BlueZ does not ask
            // for, and then they are of several devices.
            0x02 => event.first()? == &1 && self.is_chosen(event.get(3..9)?),
            0x0d => event.first()? == &1 && self.is_chosen(event.get(4..10)?),
            // Parameters, features and speed, after their status.
            0x03 | 0x04 | 0x0c => self.is_own(radio, number(event, 1))?,
            // Request of parameters, length and the way of choosing channels.
            0x06 | 0x07 | 0x14 => self.is_own(radio, number(event, 0))?,
            // Among the rest are the ones that ask for keys, such as 0x05.
            _ => false,
        };
        keep.then_some(Verdict::Keep)
    }

    /// Data of a connection, that can be a part of a longer message.
    fn message(&mut self, radio: u16, direction: usize, data: &[u8]) -> Option<Verdict> {
        let header = number(data, 0)?;
        let content = data.get(4..)?;
        let connection = self.connections.get_mut(&(radio, header & 0x0fff))?;
        let current = &mut connection[direction];
        if content.len() != usize::from(number(data, 2)?) {
            *current = None;
            return None;
        }
        // Whether it continues the last one.
        if header >> 12 & 0b11 == 0b01 {
            let message = current.as_mut()?;
            let Some(left) = message.left.checked_sub(content.len()) else {
                *current = None;
                return None;
            };
            message.left = left;
            let verdict = message.verdict;
            if left == 0 {
                *current = None;
            }
            return Some(verdict);
        }
        *current = None;
        let (length, channel) = (number(content, 0)?, number(content, 2)?);
        let left = usize::from(length).checked_sub(content.len() - 4)?;
        let verdict = match channel {
            // Attributes, signalling, and the channels that these open.
            0x0004 | 0x0005 | 0x0040..=0x007f => Verdict::Keep,
            // The security manager, which delivers the keys.
            0x0006 | 0x0007 => Verdict::Key,
            _ => Verdict::Other,
        };
        *current = (left > 0).then_some(Message { left, verdict });
        Some(verdict)
    }
}

/// Two bytes, with the least significant first.
fn number(data: &[u8], at: usize) -> Option<u16> {
    let bytes = data.get(at..at + 2)?;
    Some(u16::from_le_bytes([bytes[0], bytes[1]]))
}

#[cfg(test)]
mod tests {
    use super::{Verdict::*, *};

    const SENSOR: Address = [0xc4, 0x11, 0x22, 0x33, 0x44, 0x55];
    const KEYBOARD: Address = [0xd0, 0, 0, 0, 0, 0x01];

    fn sent(address: Address) -> Vec<u8> {
        address.into_iter().rev().collect()
    }

    fn event(code: u8, parameters: &[u8]) -> Vec<u8> {
        [&[code, parameters.len() as u8], parameters].concat()
    }

    fn command(opcode: u16, parameters: &[u8]) -> Vec<u8> {
        let opcode = opcode.to_le_bytes();
        [&[opcode[0], opcode[1], parameters.len() as u8], parameters].concat()
    }

    fn connected(handle: u8, address: Address) -> Vec<u8> {
        let parameters = [&[0x01, 0, handle, 0, 0, 1], &*sent(address), &[0; 7]].concat();
        event(0x3e, &parameters)
    }

    /// `flags` says whether it starts (2) or continues (1) a message.
    fn data(handle: u8, flags: u8, content: &[u8]) -> Vec<u8> {
        [&[handle, flags << 4, content.len() as u8, 0], content].concat()
    }

    fn attributes(value: &[u8]) -> Vec<u8> {
        [&[value.len() as u8, 0, 4, 0], value].concat()
    }

    fn with_sensor() -> Filter {
        let mut filter = Filter::new(SENSOR);
        assert_eq!(filter.look(3, 0, &connected(0x40, SENSOR)), Keep);
        filter
    }

    #[test]
    fn only_the_announcements_of_the_chosen_device_pass() {
        let mut filter = Filter::new(SENSOR);
        let old = |address| {
            let parameters = [&[0x02, 1, 0, 1], &*sent(address), &[0, 0xc0]].concat();
            event(0x3e, &parameters)
        };
        let new = |address| {
            let parameters = [&[0x0d, 1, 0x13, 0, 1], &*sent(address), &[0; 14]].concat();
            event(0x3e, &parameters)
        };
        assert_eq!(filter.look(3, 0, &old(SENSOR)), Keep);
        assert_eq!(filter.look(3, 0, &new(SENSOR)), Keep);
        assert_eq!(filter.look(3, 0, &old(KEYBOARD)), Other);
        assert_eq!(filter.look(3, 0, &new(KEYBOARD)), Other);
        // Two together, although the first one is of the sensor.
        let mut both = old(SENSOR);
        both[3] = 2;
        assert_eq!(filter.look(3, 0, &both), Other);
    }

    #[test]
    fn connections_are_followed_by_their_number() {
        let mut filter = Filter::new(SENSOR);
        let typed = data(0x40, 2, &attributes(&[0x1b, 9, 0, 0, 0, 4]));
        // It was connected before the capture, so nobody knows whose it is.
        assert_eq!(filter.look(5, 0, &typed), Other);
        assert_eq!(filter.look(3, 0, &connected(0x40, KEYBOARD)), Other);
        assert_eq!(filter.look(3, 0, &connected(0x41, SENSOR)), Keep);
        assert_eq!(filter.look(5, 0, &typed), Other);
        let notified = data(0x41, 2, &attributes(&[0x1b, 9, 0, 1]));
        assert_eq!(filter.look(5, 0, &notified), Keep);
        // Another radio has its own numbers.
        assert_eq!(filter.look(5, 1, &notified), Other);
        // How many were sent, of one and of both.
        assert_eq!(filter.look(3, 0, &event(0x13, &[1, 0x41, 0, 1, 0])), Keep);
        let both = event(0x13, &[2, 0x41, 0, 1, 0, 0x40, 0, 1, 0]);
        assert_eq!(filter.look(3, 0, &both), Other);
    }

    #[test]
    fn a_reused_number_belongs_to_its_new_device() {
        let mut filter = with_sensor();
        let message = data(0x40, 2, &attributes(&[1]));
        assert_eq!(filter.look(3, 0, &event(0x05, &[0, 0x40, 0, 0x13])), Keep);
        assert_eq!(filter.look(5, 0, &message), Other);
        assert_eq!(filter.look(3, 0, &connected(0x40, KEYBOARD)), Other);
        assert_eq!(filter.look(5, 0, &message), Other);

        // Also when the end was lost, or the radio closed.
        let mut filter = with_sensor();
        filter.look(3, 0, &connected(0x40, KEYBOARD));
        assert_eq!(filter.look(5, 0, &message), Other);
        let mut filter = with_sensor();
        assert_eq!(filter.look(9, 0, &[]), Keep);
        assert_eq!(filter.look(5, 0, &message), Other);
        // A disconnection that failed changes nothing.
        let mut filter = with_sensor();
        filter.look(3, 0, &event(0x05, &[0x0c, 0x40, 0, 0]));
        assert_eq!(filter.look(5, 0, &message), Keep);
    }

    #[test]
    fn a_device_that_hides_its_address_is_found() {
        let mut filter = Filter::new(SENSOR);
        let hidden = |known: Address, now: Address| {
            let start = [&[0x0a, 0, 0x40, 0, 0, 1], &*sent(known), &[0; 6]].concat();
            event(0x3e, &[&*start, &sent(now), &[0; 7]].concat())
        };
        assert_eq!(filter.look(3, 0, &hidden(SENSOR, KEYBOARD)), Keep);
        assert_eq!(filter.look(3, 0, &hidden(KEYBOARD, SENSOR)), Keep);
        assert_eq!(filter.look(3, 0, &hidden(KEYBOARD, KEYBOARD)), Other);
    }

    #[test]
    fn a_pairing_leaves_no_key() {
        let mut filter = with_sensor();
        // A long message of the security manager, in three parts.
        let start = [&[17, 0, 6, 0, 6], &[0xaa; 6][..]].concat();
        for direction in [4, 5] {
            assert_eq!(filter.look(direction, 0, &data(0x40, 2, &start)), Key);
            assert_eq!(filter.look(direction, 0, &data(0x40, 1, &[0xaa; 6])), Key);
            assert_eq!(filter.look(direction, 0, &data(0x40, 1, &[0xaa; 4])), Key);
            // It ended, so this one continues nothing.
            assert_eq!(filter.look(direction, 0, &data(0x40, 1, &[0xaa; 4])), Other);
        }
        let key = [0xaa; 16];
        for (opcode, start) in [
            (0x2019, vec![0x40, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
            (0x201a, vec![0x40, 0]),
            (0x2017, vec![]),
            // The list of devices with their keys.
            (0x2027, vec![1; 7]),
        ] {
            let command = command(opcode, &[&*start, &key].concat());
            assert_eq!(filter.look(2, 0, &command), Other, "{opcode:04x}");
        }
        // The answers of the calculations, and the request of a key.
        for answer in [
            event(0x0e, &[&[1, 0x17, 0x20, 0], &key[..]].concat()),
            event(0x0e, &[&[1, 0x18, 0x20, 0], &key[..8]].concat()),
            event(0x3e, &[&[0x05, 0x40, 0], &key[..10]].concat()),
            event(0x3e, &[&[0x09, 0], &key[..]].concat()),
        ] {
            assert_eq!(filter.look(3, 0, &answer), Other);
        }
        // The control of the system also has them.
        for kind in [16, 17] {
            assert_eq!(filter.look(kind, 0, &key), Other);
        }
        // That it is encrypted now is not a key.
        assert_eq!(filter.look(3, 0, &event(0x08, &[0, 0x40, 0, 1])), Keep);
    }

    #[test]
    fn commands_and_their_status_go_together() {
        let mut filter = Filter::new(SENSOR);
        let create = |policy: u8, address| {
            let parameters = [&[0, 0, 0, 0, policy, 1], &*sent(address), &[0; 13]].concat();
            command(0x200d, &parameters)
        };
        let status = event(0x0f, &[0, 1, 0x0d, 0x20]);
        assert_eq!(filter.look(3, 0, &status), Other);
        assert_eq!(filter.look(2, 0, &create(0, SENSOR)), Keep);
        assert_eq!(filter.look(3, 0, &status), Keep);
        assert_eq!(filter.look(2, 0, &create(0, KEYBOARD)), Other);
        assert_eq!(filter.look(3, 0, &status), Other);
        assert_eq!(filter.look(2, 0, &create(1, SENSOR)), Other);
        // Only the radio, and only its own connection.
        assert_eq!(filter.look(2, 0, &command(0x200c, &[1, 0])), Keep);
        assert_eq!(filter.look(3, 0, &event(0x0e, &[1, 0x0c, 0x20, 0])), Keep);
        let leave = command(0x0406, &[0x40, 0, 0x13]);
        assert_eq!(filter.look(2, 0, &leave), Other);
        filter.look(3, 0, &connected(0x40, SENSOR));
        assert_eq!(filter.look(2, 0, &leave), Keep);
    }

    #[test]
    fn what_is_cut_wrong_or_unknown_does_not_pass() {
        let whole = [
            (3, connected(0x40, SENSOR)),
            (5, data(0x40, 2, &attributes(&[1, 2, 3]))),
            (3, event(0x05, &[0x0c, 0x40, 0, 0x13])),
            (2, command(0x0406, &[0x40, 0, 0x13])),
        ];
        for (kind, packet) in &whole {
            assert_eq!(with_sensor().look(*kind, 0, packet), Keep);
            for length in 0..packet.len() {
                let verdict = with_sensor().look(*kind, 0, &packet[..length]);
                assert_eq!(verdict, Other, "{kind} with {length} bytes");
            }
            let longer = [&**packet, &[0]].concat();
            assert_eq!(with_sensor().look(*kind, 0, &longer), Other);
        }
        let mut filter = with_sensor();
        // A message that has more than it says, or that continues too much.
        assert_eq!(
            filter.look(5, 0, &data(0x40, 2, &[1, 0, 4, 0, 1, 2])),
            Other
        );
        assert_eq!(filter.look(5, 0, &data(0x40, 2, &[3, 0, 4, 0, 1])), Keep);
        assert_eq!(filter.look(5, 0, &data(0x40, 1, &[2, 3, 4])), Other);
        assert_eq!(filter.look(5, 0, &data(0x40, 1, &[2, 3])), Other);
        // Too short to know its channel.
        assert_eq!(filter.look(5, 0, &data(0x40, 2, &[1, 0, 4])), Other);
        for kind in [6, 7, 11, 12, 13, 14, 15, 18, 19, 22, 23, 99, u16::MAX] {
            assert_eq!(filter.look(kind, 0, &[0x40, 0, 0, 0]), Other, "{kind}");
        }
        assert_eq!(filter.look(3, 0, &event(0xff, &[0x40, 0])), Other);
        assert_eq!(filter.look(3, 0, &event(0x3e, &[0x7f, 0x40, 0])), Other);
    }
}
