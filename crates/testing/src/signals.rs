// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Draws the lines of a bus as a logic analyzer sees them: one byte for each sample,
//! with a channel in each bit.

/// Samples of up to 8 lines.
pub struct Signals {
    pub samples: Vec<u8>,
    levels: u8,
}

impl Signals {
    /// Lines that have these levels for some time.
    #[must_use]
    pub fn new(levels: u8, count: usize) -> Self {
        Self {
            samples: vec![levels; count],
            levels,
        }
    }

    pub fn wait(&mut self, count: usize) {
        self.samples.extend(std::iter::repeat_n(self.levels, count));
    }

    pub fn set(&mut self, channel: u8, high: bool) {
        self.levels = self.levels & !(1 << channel) | u8::from(high) << channel;
    }

    /// A start of I2C, with SCL in the channel 0 and SDA in the 1. A cycle of the clock
    /// has `cycle` samples, which must be a multiple of 4.
    pub fn i2c_start(&mut self, cycle: usize) {
        self.set(1, true);
        self.wait(cycle / 2);
        self.set(0, true);
        self.wait(cycle / 2);
        self.set(1, false);
        self.wait(cycle / 2);
        self.set(0, false);
        self.wait(cycle / 4);
    }

    pub fn i2c_byte(&mut self, value: u8, acknowledged: bool, cycle: usize) {
        for bit in (0..8)
            .rev()
            .map(|bit| value >> bit & 1 == 1)
            .chain([!acknowledged])
        {
            self.set(1, bit);
            self.wait(cycle / 4);
            self.set(0, true);
            self.wait(cycle / 2);
            self.set(0, false);
            self.wait(cycle / 4);
        }
    }

    pub fn i2c_stop(&mut self, cycle: usize) {
        self.set(1, false);
        self.wait(cycle / 4);
        self.set(0, true);
        self.wait(cycle / 2);
        self.set(1, true);
        self.wait(cycle);
    }

    /// A transfer in mode 0, with the clock in the channel 0, MOSI in the 1, MISO in the
    /// 2 and CS in the 3. Each byte is the one of MOSI and the one of MISO.
    pub fn spi(&mut self, bytes: &[(u8, u8)], cycle: usize) {
        self.set(3, false);
        self.wait(cycle);
        for (mosi, miso) in bytes {
            for bit in (0..8).rev() {
                self.set(1, mosi >> bit & 1 == 1);
                self.set(2, miso >> bit & 1 == 1);
                self.wait(cycle / 2);
                self.set(0, true);
                self.wait(cycle / 2);
                self.set(0, false);
            }
        }
        self.wait(cycle);
        self.set(3, true);
        self.wait(cycle);
    }

    /// Bytes of a serial port with 8 bits, no parity and one stop bit, in the channel 0.
    pub fn uart(&mut self, bytes: &[u8], bit: usize) {
        for byte in bytes {
            let frame = u16::from(*byte) << 1 | 1 << 9;
            for place in 0..10 {
                self.set(0, frame >> place & 1 == 1);
                self.wait(bit);
            }
        }
    }
}
