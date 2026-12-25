// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Infrared codes as the times of their pulses, through `/dev/lirc`. A code is
//! repeated as it was measured, without understanding it.

use std::{
    fs::{self, File},
    io::{self, Read, Write},
    ops::RangeInclusive,
    time::{Duration, Instant},
};

use interpres_client::{ApiError, ErrorCode, IrCode, IrDevice};
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    io::Errno,
    ioctl::{self, Opcode},
};
use serde_json::{Value, json};

use crate::{authorization::WritePermit, devices::Node, operations::Recorded};

/// How long a recording can wait for a code.
pub const WAIT_SECONDS: RangeInclusive<u32> = 1..=30;

/// Limit of a sending, which blocks until the driver finishes.
pub const SEND_LIMIT: Duration = Duration::from_secs(5);

/// What the kernel takes: an odd number of times, of 1 s together.
const MAX_TIMES: usize = 1023;
const MAX_US: u32 = 1_000_000;

/// Almost every remote control uses it.
const USUAL_CARRIER_HZ: u32 = 38_000;
const CARRIERS_HZ: RangeInclusive<u32> = 20_000..=60_000;

/// Less than this is noise, a repetition mark or a piece. The shortest usual codes
/// have more.
const MIN_PULSES: usize = 7;

// Numbers of `linux/lirc.h`, the interface that the kernel publishes for programs.
const KIND: u32 = 0xff00_0000;
const SPACE: u32 = 0x0000_0000;
const PULSE: u32 = 0x0100_0000;
const FREQUENCY: u32 = 0x0200_0000;
const TIMEOUT: u32 = 0x0300_0000;
const OVERFLOW: u32 = 0x0400_0000;
const MODE_PULSE: u32 = 0x02;
const MODE_MODE2: u32 = 0x04;
const CAN_SEND_PULSE: u32 = MODE_PULSE;
const CAN_SET_SEND_CARRIER: u32 = 0x100;
const CAN_RECEIVE_MODE2: u32 = MODE_MODE2 << 16;
const GET_FEATURES: Opcode = ioctl::opcode::read::<u32>(b'i', 0x00);
const SET_SEND_MODE: Opcode = ioctl::opcode::write::<u32>(b'i', 0x11);
const SET_RECEIVE_MODE: Opcode = ioctl::opcode::write::<u32>(b'i', 0x12);
const SET_SEND_CARRIER: Opcode = ioctl::opcode::write::<u32>(b'i', 0x13);

impl Recorded for IrDevice {
    fn details(&self) -> Value {
        json!(self)
    }
}

impl Recorded for IrCode {
    fn details(&self) -> Value {
        json!(self)
    }
}

/// A receiver, an emitter or both.
pub trait Adapter: Send {
    /// What it can do.
    ///
    /// # Errors
    ///
    /// Passes on the kernel's error.
    fn describe(&mut self) -> io::Result<IrDevice>;

    /// Waits for one code.
    ///
    /// # Errors
    ///
    /// Fails if nothing arrived, or passes on the kernel's error.
    fn record(&mut self, wait: Duration) -> io::Result<IrCode>;

    /// Sends a code once. `carrier_hz` is never 0.
    ///
    /// # Errors
    ///
    /// Passes on the kernel's error. It may have been sent in part.
    fn send(&mut self, times: &[u32], carrier_hz: u32, permit: &WritePermit) -> io::Result<()>;
}

/// Puts together a code from what the kernel gives.
#[derive(Debug, Default)]
pub struct Assembler {
    times: Vec<u32>,
    carrier_hz: u32,
    lost: bool,
    long: bool,
}

impl Assembler {
    /// Takes one value. It returns the code when it ended.
    pub fn add(&mut self, value: u32) -> Option<IrCode> {
        let time = value & !KIND;
        match value & KIND {
            PULSE | SPACE => {
                let pulse = value & KIND == PULSE;
                // The silence before a code is not part of it.
                if self.times.is_empty() && !pulse {
                    return None;
                }
                let expected = self.times.len().is_multiple_of(2);
                if pulse == expected {
                    self.times.push(time);
                } else if let Some(last) = self.times.last_mut() {
                    // The driver divided a long one.
                    *last = last.saturating_add(time);
                }
                let total = self
                    .times
                    .iter()
                    .fold(0, |sum: u32, t| sum.saturating_add(*t));
                if self.times.len() > MAX_TIMES || total > MAX_US {
                    self.long = true;
                    return self.finish(true);
                }
                None
            }
            FREQUENCY => {
                self.carrier_hz = time;
                None
            }
            OVERFLOW => {
                self.lost = true;
                None
            }
            TIMEOUT if !self.times.is_empty() => self.finish(true),
            _ => None,
        }
    }

    /// Ends what there is, `whole` if the silence after it was seen.
    pub fn finish(&mut self, whole: bool) -> Option<IrCode> {
        let mut own = std::mem::take(self);
        if own.long {
            own.times.truncate(MAX_TIMES);
        }
        // The silence after it is not part of it either.
        if own.times.len().is_multiple_of(2) {
            own.times.pop();
        }
        if own.times.is_empty() {
            return None;
        }
        let reason = if own.lost {
            "the receiver lost a part of it"
        } else if own.long {
            "it is longer than 1 s; press the button only for a moment"
        } else if !whole {
            "the time ended before it did"
        } else if own.times.len().div_ceil(2) < MIN_PULSES {
            "it is too short to be a code; aim at the receiver and press again"
        } else {
            ""
        };
        Some(IrCode {
            times_us: own.times,
            carrier_hz: own.carrier_hz,
            complete: reason.is_empty(),
            reason: reason.into(),
        })
    }
}

/// Checks a code before anything is sent. Returns its carrier.
///
/// # Errors
///
/// Explains what is wrong.
pub fn check(code: &IrCode) -> Result<u32, String> {
    if !code.complete {
        return Err(format!(
            "The code is incomplete, so it cannot be sent: {}",
            code.reason
        ));
    }
    let times = &code.times_us;
    if times.len().is_multiple_of(2) || times.len() > MAX_TIMES || times.contains(&0) {
        return Err(format!(
            "A code has an odd number of times, from 1 to {MAX_TIMES}, and none is 0"
        ));
    }
    if times.iter().map(|time| u64::from(*time)).sum::<u64>() > MAX_US.into() {
        return Err("A code cannot be longer than 1 s".into());
    }
    let carrier = match code.carrier_hz {
        0 => USUAL_CARRIER_HZ,
        carrier => carrier,
    };
    if !CARRIERS_HZ.contains(&carrier) {
        return Err("The carrier must be between 20 and 60 kHz".into());
    }
    Ok(carrier)
}

/// What the device can do, from the features that its driver announces.
#[must_use]
pub fn capabilities(features: u32) -> IrDevice {
    let device = IrDevice {
        receives: features & CAN_RECEIVE_MODE2 != 0,
        sends: features & CAN_SEND_PULSE != 0,
        sets_carrier: features & CAN_SET_SEND_CARRIER != 0,
    };
    IrDevice {
        sets_carrier: device.sends && device.sets_carrier,
        ..device
    }
}

/// Nobody pressed a button, or it was not seen.
#[must_use]
pub fn nothing_seen(wait: Duration) -> io::Error {
    io::Error::other(ApiError::new(
        ErrorCode::NoResponse,
        format!("No code observed in {} s", wait.as_secs()),
        "Aim the remote control at the receiver from a few centimetres and press a button.",
    ))
}

/// The driver refuses what the device cannot do.
fn cannot(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::Unsupported, what)
}

/// A device of this computer, already checked to belong to a known transceiver.
pub struct KernelAdapter(Node);

impl KernelAdapter {
    #[must_use]
    pub fn new(node: &Node) -> Self {
        Self(node.clone())
    }

    fn check_there(&self) -> io::Result<()> {
        fs::exists(self.0.sysfs())?
            .then_some(())
            .ok_or_else(|| Errno::NODEV.into())
    }
}

fn features(file: &File) -> io::Result<IrDevice> {
    // SAFETY: `LIRC_GET_FEATURES` writes one `__u32`.
    let features = unsafe { ioctl::ioctl(file, ioctl::Getter::<GET_FEATURES, u32>::new()) }?;
    Ok(capabilities(features))
}

fn set<const OPCODE: Opcode>(file: &File, value: u32) -> io::Result<()> {
    // SAFETY: the `LIRC_SET_*` calls of this file read one `__u32`.
    unsafe { ioctl::ioctl(file, ioctl::Setter::<OPCODE, u32>::new(value)) }?;
    Ok(())
}

impl Adapter for KernelAdapter {
    fn describe(&mut self) -> io::Result<IrDevice> {
        self.check_there()?;
        features(&self.0.open_to_read()?)
    }

    fn record(&mut self, wait: Duration) -> io::Result<IrCode> {
        self.check_there()?;
        // It cannot send anything.
        let mut file = self.0.open_to_read()?;
        if !features(&file)?.receives {
            return Err(cannot("This device only sends, so it cannot record a code"));
        }
        set::<SET_RECEIVE_MODE>(&file, MODE_MODE2)?;
        let deadline = Instant::now() + wait;
        let mut code = Assembler::default();
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let ended = |code: &mut Assembler| code.finish(false).ok_or_else(|| nothing_seen(wait));
            if left.is_zero() {
                return ended(&mut code);
            }
            let time = Timespec::try_from(left).map_err(io::Error::other)?;
            let mut waiting = [PollFd::new(&file, PollFlags::IN)];
            match poll(&mut waiting, Some(&time)) {
                Ok(0) => return ended(&mut code),
                Ok(_) => {}
                Err(Errno::INTR) => continue,
                Err(error) => return Err(error.into()),
            }
            if waiting[0]
                .revents()
                .intersects(PollFlags::HUP | PollFlags::ERR)
            {
                return Err(Errno::NODEV.into());
            }
            let mut buffer = [0; 256];
            let length = match file.read(&mut buffer) {
                Ok(length) => length,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => continue,
                Err(error) => return Err(error),
            };
            for value in buffer[..length].as_chunks().0 {
                if let Some(code) = code.add(u32::from_ne_bytes(*value)) {
                    return Ok(code);
                }
            }
        }
    }

    fn send(&mut self, times: &[u32], carrier_hz: u32, _permit: &WritePermit) -> io::Result<()> {
        self.check_there()?;
        let mut file = self.0.open()?;
        let device = features(&file)?;
        if !device.sends {
            return Err(cannot("This device only receives, so nothing was sent"));
        }
        set::<SET_SEND_MODE>(&file, MODE_PULSE)?;
        if device.sets_carrier {
            set::<SET_SEND_CARRIER>(&file, carrier_hz)?;
        } else if carrier_hz != USUAL_CARRIER_HZ {
            return Err(cannot(
                "This device cannot change its carrier, so nothing was sent",
            ));
        }
        let bytes: Vec<_> = times.iter().flat_map(|time| time.to_ne_bytes()).collect();
        // One call is one code. What is missing is never sent apart.
        let sent = file.write(&bytes)?;
        if sent == bytes.len() {
            Ok(())
        } else {
            let message = format!("only {sent} of {} bytes were taken", bytes.len());
            Err(io::Error::new(io::ErrorKind::WriteZero, message))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A code with this many pulses, as the kernel gives it.
    fn arrives(pulses: u32) -> Vec<u32> {
        let mut values = vec![SPACE | 125_000];
        for _ in 0..pulses {
            values.extend([PULSE | 560, SPACE | 1690]);
        }
        values.pop();
        values
    }

    fn assemble(values: &[u32]) -> Option<IrCode> {
        let mut code = Assembler::default();
        values.iter().find_map(|value| code.add(*value))
    }

    #[test]
    fn a_whole_code_is_what_was_between_two_silences() {
        let mut values = arrives(34);
        values.insert(3, FREQUENCY | 37_900);
        assert_eq!(assemble(&values), None, "it did not end");
        values.push(TIMEOUT | 125_000);
        let code = assemble(&values).expect("it ended");
        assert!(code.complete, "{code:?}");
        assert_eq!(code.times_us.len(), 67);
        assert_eq!(code.times_us[..3], [560, 1690, 560]);
        assert_eq!(code.carrier_hz, 37_900);
        assert_eq!(check(&code), Ok(37_900));
    }

    #[test]
    fn a_piece_of_a_code_is_never_sent() {
        let ended = |mut values: Vec<u32>| {
            values.push(TIMEOUT);
            assemble(&values).expect("something arrived")
        };
        let short = ended(arrives(2));
        let mut values = arrives(34);
        values.insert(9, OVERFLOW | 0xff_ffff);
        let lost = ended(values);
        let mut cut = Assembler::default();
        for value in arrives(20) {
            assert_eq!(cut.add(value), None);
        }
        let cut = cut.finish(false).expect("a part arrived");
        // A button that stays pressed.
        let long = assemble(&arrives(1000)).expect("it is too long");
        for (code, reason) in [
            (short, "too short"),
            (lost, "lost"),
            (cut, "time ended"),
            (long, "longer than 1 s"),
        ] {
            assert!(!code.complete && code.reason.contains(reason), "{code:?}");
            assert_eq!(code.times_us.len() % 2, 1);
            let error = check(&code).expect_err("it is incomplete");
            assert!(error.contains(reason), "{error}");
        }
    }

    #[test]
    fn silence_is_not_a_code() {
        assert_eq!(assemble(&[SPACE | 9, TIMEOUT | 9, OVERFLOW]), None);
        assert_eq!(Assembler::default().finish(true), None);
    }

    #[test]
    fn a_code_that_the_kernel_would_refuse_is_not_sent() {
        let code = |times: &[u32], carrier_hz| IrCode {
            times_us: times.into(),
            carrier_hz,
            complete: true,
            reason: String::new(),
        };
        assert_eq!(check(&code(&[560, 560, 560], 0)), Ok(38_000));
        for (wrong, text) in [
            (code(&[], 0), "odd"),
            (code(&[1, 2], 0), "odd"),
            (code(&[1, 0, 1], 0), "none is 0"),
            (code(&[1; 1025], 0), "1023"),
            (code(&[1_000_001], 0), "longer than 1 s"),
            (code(&[u32::MAX, 1, u32::MAX], 0), "longer than 1 s"),
            (code(&[560], 5), "carrier"),
        ] {
            let error = check(&wrong).expect_err("it is wrong");
            assert!(error.contains(text), "{error}");
        }
    }

    #[test]
    fn receivers_and_emitters_are_told_apart() {
        let device = |receives, sends, sets_carrier| IrDevice {
            receives,
            sends,
            sets_carrier,
        };
        assert_eq!(capabilities(0x4_0000), device(true, false, false));
        assert_eq!(capabilities(0x102), device(false, true, true));
        assert_eq!(capabilities(0x4_0002), device(true, true, false));
        // Only decoded numbers, without times, is of no use.
        assert_eq!(capabilities(0x8_0000), device(false, false, false));
    }
}
