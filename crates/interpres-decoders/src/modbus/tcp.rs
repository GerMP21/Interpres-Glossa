// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Requests that read over the network, and their answers. They are made from a
//! [`ReadRequest`], so nothing here can build a write either.

use alloc::{format, string::String, vec::Vec};

use super::{Event, ReadRequest, crc, read_response};

/// Bytes before the unit: transaction, protocol and length.
pub const TCP_START: usize = 6;
/// The unit of a device that is directly on the network.
pub const DIRECT_UNIT: u8 = 255;
/// Most bytes after the start: the unit, the function and 252 more.
const LONGEST: usize = 254;

/// A request to read for a unit of a network device.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TcpRequest {
    unit: u8,
    request: ReadRequest,
}

impl TcpRequest {
    /// The same reading, for a unit of the network instead of a device of a line.
    ///
    /// # Errors
    ///
    /// Fails with a reserved unit.
    pub fn new(unit: u8, request: ReadRequest) -> Result<Self, String> {
        if (248..DIRECT_UNIT).contains(&unit) {
            return Err(format!(
                "The unit must be from 0 to 247, or {DIRECT_UNIT} for a device that is directly \
                 on the network"
            ));
        }
        Ok(Self { unit, request })
    }

    /// The device behind the address.
    #[must_use]
    pub fn unit(&self) -> u8 {
        self.unit
    }

    /// What it reads. Its device means nothing here.
    #[must_use]
    pub fn request(&self) -> &ReadRequest {
        &self.request
    }

    /// The whole message.
    #[must_use]
    pub fn bytes(&self, transaction: u16) -> [u8; 12] {
        let [high, low] = transaction.to_be_bytes();
        let [_, a, b, c, d, e, ..] = self.request.bytes();
        [high, low, 0, 0, 0, 6, self.unit, a, b, c, d, e]
    }

    /// Validates a whole answer. It is a response or an exception, with the bytes of
    /// the network without its start.
    ///
    /// # Errors
    ///
    /// Says what is wrong.
    pub fn read(&self, message: &TcpMessage) -> Result<Event, String> {
        if message.unit != self.unit {
            return Err(format!("it comes from unit {}", message.unit));
        }
        // As it would be on a line, whose check the network does not have.
        let mut line = Vec::with_capacity(message.content.len() + 3);
        line.push(self.request.device());
        line.extend_from_slice(&message.content);
        let [low, high] = crc(&line);
        line.extend([low, high]);
        read_response(&self.request.frame(0), &line)
    }
}

/// A message of the network that arrived whole.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TcpMessage {
    /// The number that the question had.
    pub transaction: u16,
    /// The device that answers.
    pub unit: u8,
    /// The function and what follows.
    pub content: Vec<u8>,
}

impl TcpMessage {
    /// As it travelled, with its start.
    #[must_use]
    pub fn bytes(&self) -> Vec<u8> {
        let [high, low] = self.transaction.to_be_bytes();
        // One that was taken always fits.
        let length = u16::try_from(self.content.len() + 1).unwrap_or(u16::MAX);
        let [long, short] = length.to_be_bytes();
        let mut bytes = Vec::with_capacity(TCP_START + 1 + self.content.len());
        bytes.extend([high, low, 0, 0, long, short, self.unit]);
        bytes.extend_from_slice(&self.content);
        bytes
    }
}

/// Takes the first message from what arrived. Returns nothing if it is not whole yet.
///
/// # Errors
///
/// Fails if it is not Modbus TCP, and then nothing after it can be understood.
pub fn take_tcp(arrived: &mut Vec<u8>) -> Result<Option<TcpMessage>, String> {
    let Some(start) = arrived.first_chunk::<TCP_START>() else {
        return Ok(None);
    };
    let [a, b, c, d, e, f] = *start;
    let protocol = u16::from_be_bytes([c, d]);
    if protocol != 0 {
        return Err(format!("its protocol is {protocol}, and Modbus is 0"));
    }
    let length = usize::from(u16::from_be_bytes([e, f]));
    // The unit, the function and at least a byte.
    if !(3..=LONGEST).contains(&length) {
        return Err(format!("its length of {length} is not possible"));
    }
    let Some(rest) = arrived.get(TCP_START..TCP_START + length) else {
        return Ok(None);
    };
    let message = TcpMessage {
        transaction: u16::from_be_bytes([a, b]),
        unit: rest[0],
        content: rest[1..].into(),
    };
    arrived.drain(..TCP_START + length);
    Ok(Some(message))
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::super::{Data, ReadFunction};
    use super::*;

    fn request(unit: u8, function: ReadFunction, start: u16, count: u16) -> TcpRequest {
        let request = ReadRequest::new(1, function, start, count).expect("it is valid");
        TcpRequest::new(unit, request).expect("it is valid")
    }

    fn message(bytes: &[u8]) -> Result<Option<TcpMessage>, String> {
        take_tcp(&mut bytes.into())
    }

    /// The one of the implementation guide: register 5 of the unit 255.
    #[test]
    fn the_example_of_the_guide_is_the_same() {
        let request = request(255, ReadFunction::HoldingRegisters, 4, 1);
        assert_eq!(
            request.bytes(0x1501),
            [0x15, 1, 0, 0, 0, 6, 0xff, 3, 0, 4, 0, 1]
        );
        let answer = message(&[0x15, 1, 0, 0, 0, 5, 0xff, 3, 2, 0, 5]);
        let answer = answer.expect("it is valid").expect("it is whole");
        assert_eq!(answer.transaction, 0x1501);
        let Ok(Event::Response { data, .. }) = request.read(&answer) else {
            panic!("it is a response");
        };
        let values = vec![5];
        assert_eq!(data, Some(Data::Registers { start: 4, values }));
    }

    #[test]
    fn no_request_has_another_function() {
        let functions = (0..=u8::MAX).filter_map(|code| ReadFunction::try_from(code).ok());
        let functions: Vec<_> = functions.collect();
        assert_eq!(functions.len(), 4);
        for function in functions {
            for unit in (0..=247).chain([DIRECT_UNIT]) {
                for (start, count) in [(0, 1), (0x0610, function.limit()), (u16::MAX, 1)] {
                    let bytes = request(unit, function, start, count).bytes(0x0605);
                    assert!((1..=4).contains(&bytes[7]), "{bytes:?}");
                    assert_eq!((bytes[6], bytes.len()), (unit, 12));
                    // Its length says exactly what follows.
                    assert_eq!(usize::from(bytes[5]), bytes.len() - TCP_START);
                }
            }
        }
        let request = ReadRequest::new(1, ReadFunction::Coils, 0, 1).expect("it is valid");
        for unit in 248..255 {
            assert!(TcpRequest::new(unit, request).is_err());
        }
    }

    #[test]
    fn what_is_not_the_answer_is_rejected() {
        let request = request(7, ReadFunction::InputRegisters, 0, 1);
        for (unit, content, reason) in [
            (8, &[4, 2, 0, 5][..], "unit 8"),
            (7, &[3, 2, 0, 5], "does not match"),
            (7, &[4, 4, 0, 5, 0, 6], "does not match"),
            (7, &[4, 2, 0], "bytes"),
            (7, &[4, 2, 0, 5, 9], "bytes"),
        ] {
            let message = TcpMessage {
                transaction: 1,
                unit,
                content: content.into(),
            };
            let error = request.read(&message).expect_err("it is wrong");
            assert!(error.contains(reason), "{content:?}: {error}");
        }
        let refused = message(&[0, 1, 0, 0, 0, 3, 7, 0x84, 2]);
        let refused = refused.expect("it is valid").expect("it is whole");
        assert!(matches!(
            request.read(&refused),
            Ok(Event::Exception { code: 2, .. })
        ));
    }

    #[test]
    fn a_message_is_taken_only_when_it_is_whole() {
        let bytes = [0, 1, 0, 0, 0, 5, 7, 4, 2, 0, 5];
        for length in 0..bytes.len() {
            assert_eq!(message(&bytes[..length]), Ok(None), "{length}");
        }
        let mut both = [bytes, bytes].concat();
        let first = take_tcp(&mut both).expect("it is valid");
        assert_eq!(first.expect("it is whole").bytes(), bytes);
        assert_eq!(both, bytes);
        for (place, value) in [(3, 1), (4, 1), (5, 2), (5, 255)] {
            let mut wrong = bytes;
            wrong[place] = value;
            assert!(message(&wrong).is_err(), "{place} {value}");
        }
    }
}
