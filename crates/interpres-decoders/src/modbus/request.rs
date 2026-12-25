// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The only requests that this program can send. Nothing here can build a write.

use super::{Frame, crc};
use alloc::{format, string::String};

/// Last address of a device. 0 is for everybody, and nobody answers it.
const LAST_DEVICE: u8 = 247;

/// What can be read. There is no variant for anything else, on purpose.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum ReadFunction {
    /// 01: outputs of one bit.
    Coils,
    /// 02: inputs of one bit.
    DiscreteInputs,
    /// 03: registers that can be changed.
    HoldingRegisters,
    /// 04: registers that can only be read.
    InputRegisters,
}

impl ReadFunction {
    /// Its number in the protocol, from 1 to 4.
    #[must_use]
    pub fn code(self) -> u8 {
        match self {
            Self::Coils => 1,
            Self::DiscreteInputs => 2,
            Self::HoldingRegisters => 3,
            Self::InputRegisters => 4,
        }
    }

    /// Most values in one request.
    #[must_use]
    pub fn limit(self) -> u16 {
        match self {
            Self::Coils | Self::DiscreteInputs => 2000,
            Self::HoldingRegisters | Self::InputRegisters => 125,
        }
    }
}

impl TryFrom<u8> for ReadFunction {
    type Error = String;

    fn try_from(code: u8) -> Result<Self, String> {
        match code {
            1 => Ok(Self::Coils),
            2 => Ok(Self::DiscreteInputs),
            3 => Ok(Self::HoldingRegisters),
            4 => Ok(Self::InputRegisters),
            _ => Err(format!(
                "Function {code} is not a read. Only functions 1 to 4 can be sent"
            )),
        }
    }
}

/// A valid request to read.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReadRequest {
    device: u8,
    function: ReadFunction,
    start: u16,
    count: u16,
}

impl ReadRequest {
    /// # Errors
    ///
    /// Fails if the protocol does not allow it.
    pub fn new(device: u8, function: ReadFunction, start: u16, count: u16) -> Result<Self, String> {
        if !(1..=LAST_DEVICE).contains(&device) {
            return Err(format!("The device must be from 1 to {LAST_DEVICE}"));
        }
        let limit = function.limit();
        if !(1..=limit).contains(&count) {
            return Err(format!("Read from 1 to {limit} values at once"));
        }
        if u32::from(start) + u32::from(count) > 0x1_0000 {
            return Err("There is nothing after address 65535".into());
        }
        Ok(Self {
            device,
            function,
            start,
            count,
        })
    }

    /// Its address.
    #[must_use]
    pub fn device(&self) -> u8 {
        self.device
    }

    /// What it reads.
    #[must_use]
    pub fn function(&self) -> ReadFunction {
        self.function
    }

    /// The first address, from 0.
    #[must_use]
    pub fn start(&self) -> u16 {
        self.start
    }

    /// How many addresses.
    #[must_use]
    pub fn count(&self) -> u16 {
        self.count
    }

    /// The whole frame.
    #[must_use]
    pub fn bytes(&self) -> [u8; 8] {
        let [start_high, start_low] = self.start.to_be_bytes();
        let [count_high, count_low] = self.count.to_be_bytes();
        let content = [
            self.device,
            self.function.code(),
            start_high,
            start_low,
            count_high,
            count_low,
        ];
        let [low, high] = crc(&content);
        let [a, b, c, d, e, f] = content;
        [a, b, c, d, e, f, low, high]
    }

    /// The bytes to send, as if they had been heard at a time in nanoseconds.
    #[must_use]
    pub fn frame(&self, time_ns: u64) -> Frame {
        Frame {
            time_ns,
            bytes: self.bytes().into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_four_functions_exist() {
        for code in 0..=u8::MAX {
            let function = ReadFunction::try_from(code);
            assert_eq!(function.is_ok(), (1..=4).contains(&code), "{code}");
            if let Ok(function) = function {
                assert_eq!(function.code(), code);
                let request = ReadRequest::new(1, function, 0, 1).expect("it is valid");
                assert_eq!(request.bytes()[1], code);
            }
        }
    }

    #[test]
    fn requests_have_the_bytes_of_the_specification() {
        let holding = ReadFunction::HoldingRegisters;
        let request = ReadRequest::new(1, holding, 0, 2).expect("it is valid");
        assert_eq!(request.bytes(), [1, 3, 0, 0, 0, 2, 0xc4, 0x0b]);
        for (device, start, count) in [(0, 0, 1), (248, 0, 1), (1, 0, 0), (1, 0, 126)] {
            assert!(ReadRequest::new(device, holding, start, count).is_err());
        }
        assert!(ReadRequest::new(1, holding, 65535, 1).is_ok());
        assert!(ReadRequest::new(1, holding, 65535, 2).is_err());
        assert!(ReadRequest::new(1, ReadFunction::Coils, 0, 2000).is_ok());
        assert!(ReadRequest::new(1, ReadFunction::Coils, 0, 2001).is_err());
    }
}
