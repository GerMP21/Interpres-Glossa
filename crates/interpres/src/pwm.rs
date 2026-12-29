// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! PWM signals, through `/dev/pwmchip`. A signal belongs to a client and stops with it.
//! The kernel does the same if the daemon dies, so it is not offered without that node.

use std::{collections::BTreeSet, fs::File, io, time::Duration};

use interpres_client::{ApiError, ErrorCode, PwmChannel, PwmSignal};
use rustix::{
    io::Errno,
    ioctl::{self, Opcode},
};
use serde_json::{Value, json};

use crate::{
    authorization::WritePermit,
    bridges::{Bridge, PwmFacts},
    devices::Node,
    operations::Recorded,
};

/// Limit of an operation.
pub const LIMIT: Duration = Duration::from_secs(5);

/// A period and the pulse at its start, in nanoseconds.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Waveform {
    pub period_ns: u64,
    pub pulse_ns: u64,
}

/// A chip that makes signals.
pub trait Adapter: Send {
    /// What the bridge makes if this is asked. The signal does not change, and a channel
    /// that was free is free again afterwards.
    ///
    /// # Errors
    ///
    /// Passes on the kernel's error. `EBUSY` means that something else has the pin.
    fn round(&mut self, channel: u32, wanted: Waveform) -> io::Result<Waveform>;

    /// Starts or changes a signal and keeps it. If a new one fails, its channel is free.
    ///
    /// # Errors
    ///
    /// Passes on the kernel's error.
    fn set(&mut self, channel: u32, wanted: Waveform, permit: &WritePermit) -> io::Result<()>;

    /// What a channel that is kept makes, as its driver says.
    ///
    /// # Errors
    ///
    /// Passes on the kernel's error.
    fn get(&mut self, channel: u32) -> io::Result<Waveform>;

    /// Channels that are kept.
    fn kept(&self) -> Vec<u32>;

    /// Stops a signal by giving its channel back, and never with a period of 0, which can
    /// leave the pin high.
    ///
    /// # Errors
    ///
    /// Passes on the kernel's error. The signal may still be on.
    fn release(&mut self, channel: u32) -> io::Result<()>;
}

/// `struct pwmchip_waveform` of `linux/pwm.h`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Raw {
    channel: u32,
    /// The kernel refuses it if it is not 0.
    zero: u32,
    period_ns: u64,
    pulse_ns: u64,
    offset_ns: u64,
}

const REQUEST: Opcode = ioctl::opcode::none(b'u', 1);
const FREE: Opcode = ioctl::opcode::none(b'u', 2);
const ROUND: Opcode = ioctl::opcode::read_write::<Raw>(b'u', 3);
const GET: Opcode = ioctl::opcode::read_write::<Raw>(b'u', 4);
/// It rounds as `ROUND`. The exact one does not accept almost any useful period.
const SET_ROUNDED: Opcode = ioctl::opcode::write::<Raw>(b'u', 5);

/// A chip of this computer, already checked to belong to a bridge.
pub struct KernelAdapter {
    node: Node,
    /// Closing it stops every signal, also if the daemon is killed.
    chip: Option<File>,
    kept: BTreeSet<u32>,
}

impl KernelAdapter {
    #[must_use]
    pub fn new(node: &Node) -> Self {
        Self {
            node: node.clone(),
            chip: None,
            kept: BTreeSet::new(),
        }
    }

    fn chip(&mut self) -> io::Result<&File> {
        if self.chip.is_none() {
            self.chip = Some(self.node.open()?);
        }
        self.chip.as_ref().ok_or_else(|| Errno::NODEV.into())
    }

    /// Passes a channel by its number.
    fn channel<const OPCODE: Opcode>(&mut self, channel: u32) -> io::Result<()> {
        let chip = self.chip()?;
        // SAFETY: these two requests take the number of a channel, and the kernel checks it.
        unsafe {
            let request = ioctl::IntegerSetter::<OPCODE>::new_usize(channel as usize);
            ioctl::ioctl(chip, request)?;
        }
        Ok(())
    }

    /// Asks something about a waveform, which the kernel changes.
    fn ask<const OPCODE: Opcode>(&mut self, mut raw: Raw) -> io::Result<Waveform> {
        let chip = self.chip()?;
        // SAFETY: both requests read and write this structure.
        unsafe {
            ioctl::ioctl(chip, ioctl::Updater::<OPCODE, Raw>::new(&mut raw))?;
        }
        if raw.offset_ns != 0 {
            return Err(io::Error::other(
                "the driver says that its pulse does not start with the period",
            ));
        }
        Ok(Waveform {
            period_ns: raw.period_ns,
            pulse_ns: raw.pulse_ns,
        })
    }

    /// Gives a channel back. Without any other one, the node is closed too.
    fn free(&mut self, channel: u32) -> io::Result<()> {
        let freed = self.channel::<FREE>(channel);
        if self.kept.iter().all(|own| *own == channel) {
            // This frees it in any case.
            self.chip = None;
            return Ok(());
        }
        freed
    }
}

fn raw(channel: u32, wanted: Waveform) -> Raw {
    Raw {
        channel,
        period_ns: wanted.period_ns,
        pulse_ns: wanted.pulse_ns,
        ..Raw::default()
    }
}

impl Adapter for KernelAdapter {
    fn round(&mut self, channel: u32, wanted: Waveform) -> io::Result<Waveform> {
        let own = self.kept.contains(&channel);
        if !own {
            self.channel::<REQUEST>(channel)?;
        }
        let real = self.ask::<ROUND>(raw(channel, wanted));
        if !own {
            self.free(channel)?;
        }
        real
    }

    fn set(&mut self, channel: u32, wanted: Waveform, _: &WritePermit) -> io::Result<()> {
        let own = self.kept.contains(&channel);
        if !own {
            self.channel::<REQUEST>(channel)?;
        }
        let chip = self.chip()?;
        // SAFETY: the request reads this structure.
        let set = unsafe {
            let raw = raw(channel, wanted);
            ioctl::ioctl(chip, ioctl::Setter::<SET_ROUNDED, Raw>::new(raw))
        };
        match set {
            Ok(()) => {
                self.kept.insert(channel);
                Ok(())
            }
            Err(error) => {
                if !own {
                    self.free(channel)?;
                }
                Err(error.into())
            }
        }
    }

    fn get(&mut self, channel: u32) -> io::Result<Waveform> {
        self.ask::<GET>(Raw {
            channel,
            ..Raw::default()
        })
    }

    fn kept(&self) -> Vec<u32> {
        self.kept.iter().copied().collect()
    }

    fn release(&mut self, channel: u32) -> io::Result<()> {
        if self.kept.contains(&channel) {
            self.free(channel)?;
            self.kept.remove(&channel);
        }
        Ok(())
    }
}

/// Checks what does not need the bridge.
///
/// # Errors
///
/// Explains what the bridge cannot make.
pub fn check(facts: &PwmFacts, channel: u32, wanted: Waveform) -> Result<(), String> {
    if facts.pin(channel).is_none() {
        let known: Vec<_> = facts.channels.iter().map(|own| own.0.to_string()).collect();
        return Err(format!(
            "There is no channel {channel}, only {}",
            known.join(", ")
        ));
    }
    let (lowest, highest) = facts.period_ns;
    if !(lowest..=highest).contains(&wanted.period_ns) {
        return Err(format!(
            "The period goes from {lowest} ns to {highest} ns, and not {} ns",
            wanted.period_ns
        ));
    }
    if wanted.pulse_ns == 0 {
        return Err("The pulse cannot be 0. Turn the channel off instead".into());
    }
    if wanted.pulse_ns > wanted.period_ns {
        return Err(format!(
            "The pulse, of {} ns, is longer than its period, of {} ns",
            wanted.pulse_ns, wanted.period_ns
        ));
    }
    Ok(())
}

fn refused(message: impl Into<String>, action: &str) -> io::Error {
    io::Error::other(ApiError::new(ErrorCode::Unsupported, message, action))
}

/// What a bridge would make, without making it.
///
/// # Errors
///
/// Says which other channel prevents it, or who has the pin, or passes on the kernel's error.
pub fn round(
    adapter: &mut dyn Adapter,
    facts: &PwmFacts,
    channel: u32,
    wanted: Waveform,
) -> io::Result<PwmSignal> {
    let real = adapter
        .round(channel, wanted)
        .map_err(|error| taken(facts, channel, error))?;
    if real.pulse_ns == 0 {
        return Err(refused(
            "The pulse is shorter than what the bridge can make with this period, so there \
             would be no signal",
            "Use a longer pulse, or a shorter period.",
        ));
    }
    for other in facts.shares(channel) {
        if adapter.kept().contains(&other) && adapter.get(other)?.period_ns != real.period_ns {
            return Err(refused(
                format!(
                    "Channel {channel} shares its period with channel {other}, which is on with \
                     another one. Nothing changed"
                ),
                "Use the same period, or turn the other channel off first.",
            ));
        }
    }
    Ok(signal(channel, real))
}

fn signal(channel: u32, real: Waveform) -> PwmSignal {
    PwmSignal {
        channel,
        period_ns: real.period_ns,
        pulse_ns: real.pulse_ns,
    }
}

/// Without another channel of ours that explains it, somebody else has the pin.
fn taken(facts: &PwmFacts, channel: u32, error: io::Error) -> io::Error {
    if Errno::from_io_error(&error) != Some(Errno::BUSY) {
        return error;
    }
    let pin = facts.pin(channel).unwrap_or_default();
    let mut explained = ApiError::new(
        ErrorCode::Busy,
        format!("The pin of channel {channel}, {pin}, is in use ({error})"),
        "Release it if it is a GPIO output. Another program or the firmware for RS-485 can also \
         have it.",
    );
    explained.errno = error.raw_os_error();
    io::Error::other(explained)
}

/// Starts or changes a signal, and checks with its driver that it is the one that was
/// shown before. Nothing is repeated. After a failure it can be on, so whoever called this
/// must release the channel.
///
/// # Errors
///
/// Passes on the kernel's error, or says that it makes something else.
pub fn set(
    adapter: &mut dyn Adapter,
    facts: &PwmFacts,
    wanted: Waveform,
    shown: &PwmSignal,
    permit: &WritePermit,
) -> io::Result<PwmSignal> {
    let channel = shown.channel;
    adapter
        .set(channel, wanted, permit)
        .map_err(|error| taken(facts, channel, error))?;
    let real = signal(channel, adapter.get(channel)?);
    if real == *shown {
        return Ok(real);
    }
    Err(io::Error::other(format!(
        "its driver says that it makes {} ns every {} ns, and not what was shown",
        real.pulse_ns, real.period_ns
    )))
}

/// Stops every signal, even if some of them fail.
///
/// # Errors
///
/// Passes on the first error, after trying all of them.
pub fn release_all(adapter: &mut dyn Adapter) -> io::Result<Released> {
    let channels = adapter.kept();
    let mut failure = None;
    for channel in &channels {
        if let Err(error) = adapter.release(*channel) {
            failure.get_or_insert(error);
        }
    }
    failure.map_or(Ok(Released(channels)), Err)
}

/// Describes the channels of a bridge, with the signals that are on.
///
/// # Errors
///
/// Passes on the kernel's error.
pub fn describe(adapter: &mut dyn Adapter, facts: &PwmFacts) -> io::Result<Channels> {
    let kept = adapter.kept();
    let describe = |(channel, pin): &(u32, &str)| {
        let real = if kept.contains(channel) {
            Some(adapter.get(*channel)?)
        } else {
            None
        };
        Ok(PwmChannel {
            channel: *channel,
            pin: (*pin).into(),
            shares_period_with: facts.shares(*channel).collect(),
            on: real.is_some(),
            period_ns: real.map_or(0, |own| own.period_ns),
            pulse_ns: real.map_or(0, |own| own.pulse_ns),
        })
    };
    let channels: io::Result<Vec<_>> = facts.channels.iter().map(describe).collect();
    channels.map(Channels)
}

/// Fails if a bridge has no PWM, which its table decides.
///
/// # Errors
///
/// Says it.
pub fn facts(bridge: &'static Bridge) -> Result<&'static PwmFacts, String> {
    let facts = bridge.pwm.as_ref();
    facts.ok_or_else(|| format!("{} has no known PWM channels", bridge.name))
}

/// What the channels of a bridge do.
#[derive(Debug)]
pub struct Channels(pub Vec<PwmChannel>);

impl Recorded for Channels {
    fn details(&self) -> Value {
        json!({ "channels": self.0 })
    }
}

/// Channels that were given back.
#[derive(Debug)]
pub struct Released(pub Vec<u32>);

impl Recorded for Released {
    fn details(&self) -> Value {
        json!({ "channels": self.0 })
    }
}

impl Recorded for PwmSignal {
    fn details(&self) -> Value {
        json!({ "period_ns": self.period_ns, "pulse_ns": self.pulse_ns })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// From `linux/pwm.h` of Linux 7.3.9, with the sizes of x86-64 and aarch64.
    #[test]
    fn the_requests_are_the_ones_of_the_kernel() {
        assert_eq!(size_of::<Raw>(), 32);
        assert_eq!(std::mem::offset_of!(Raw, period_ns), 8);
        assert_eq!(std::mem::offset_of!(Raw, offset_ns), 24);
        for (own, number) in [
            (REQUEST, 0x7501),
            (FREE, 0x7502),
            (ROUND, 0xc020_7503),
            (GET, 0xc020_7504),
            (SET_ROUNDED, 0x4020_7505),
        ] {
            assert_eq!(own, number, "{number:#x}");
        }
    }

    #[test]
    fn impossible_signals_never_reach_the_bridge() {
        let facts = PwmFacts {
            channels: &[(0, "GP2"), (2, "GP10")],
            same_period: &[],
            period_ns: (20, 1_000),
        };
        let check = |channel, period_ns, pulse_ns| {
            let wanted = Waveform {
                period_ns,
                pulse_ns,
            };
            check(&facts, channel, wanted)
        };
        assert_eq!(check(0, 1_000, 1_000), Ok(()));
        assert_eq!(check(2, 20, 1), Ok(()));
        for (channel, period, pulse, reason) in [
            (1, 1_000, 500, "only 0, 2"),
            (0, 19, 5, "from 20 ns to 1000 ns"),
            (0, 1_001, 5, "from 20 ns to 1000 ns"),
            (0, 0, 0, "from 20 ns"),
            (0, 1_000, 0, "cannot be 0"),
            (0, 500, 501, "longer than its period"),
        ] {
            let error = check(channel, period, pulse).expect_err("it is impossible");
            assert!(error.contains(reason), "{error}");
        }
    }
}
