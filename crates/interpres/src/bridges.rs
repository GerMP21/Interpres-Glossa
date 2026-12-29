// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! USB bridges that Interpres may use. The udev rules come from this table.

use std::fmt::Write as _;

use interpres_client::{Limit, LimitSource, ONLY_OUTPUTS, SpiTransferRequest};
use rustix::io::Errno;

/// A kind of bus, with the kernel interface that carries it.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum Protocol {
    I2c,
    Gpio,
    Adc,
    Uart,
    Can,
    Spi,
    /// A logic analyzer. Most of them have no driver in the kernel, so their node is the
    /// USB device. The one of a board is a serial port of it.
    Logic,
    /// A receiver or an emitter of infrared codes.
    Infrared,
    /// A radio receiver, whose driver of the kernel is only for television.
    Radio,
    /// A 1-Wire bus of a board, whose node is its GPIO device. The bus itself is not below
    /// the board in sysfs.
    OneWire,
    /// Signals that repeat. Only with a node, whose signals end with the program.
    Pwm,
}

impl Protocol {
    /// Whether the bridge puts its own voltage on the circuit, so its levels matter. An
    /// analyzer only listens, and `other_limits` says what its inputs accept.
    #[must_use]
    pub const fn drives(self) -> bool {
        matches!(
            self,
            Self::I2c | Self::Gpio | Self::Spi | Self::Uart | Self::OneWire | Self::Pwm
        )
    }

    pub const ALL: [Self; 11] = [
        Self::I2c,
        Self::Gpio,
        Self::Adc,
        Self::Uart,
        Self::Can,
        Self::Spi,
        Self::Logic,
        Self::Infrared,
        Self::Radio,
        Self::OneWire,
        Self::Pwm,
    ];

    /// Name used in the API.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::I2c => "i2c",
            Self::Gpio => "gpio",
            Self::Adc => "adc",
            Self::Uart => "uart",
            Self::Can => "can",
            Self::Spi => "spi",
            Self::Logic => "logic",
            Self::Infrared => "ir",
            Self::Radio => "radio",
            Self::OneWire => "onewire",
            Self::Pwm => "pwm",
        }
    }

    /// Directory of sysfs that lists every node, and the prefixes of the names.
    #[must_use]
    pub fn sysfs(self) -> (&'static str, &'static [&'static str]) {
        match self {
            Self::I2c => ("class/i2c-dev", &["i2c-"]),
            // Its chips are inside the device that has the switch of 1-Wire.
            Self::Gpio | Self::OneWire => ("bus/gpio/devices", &["gpiochip"]),
            Self::Adc => ("bus/iio/devices", &["iio:device"]),
            Self::Uart => ("class/tty", &["ttyUSB", "ttyACM"]),
            Self::Can => ("class/net", &["can"]),
            Self::Spi => ("class/spidev", &["spidev"]),
            Self::Infrared => ("class/lirc", &["lirc"]),
            Self::Pwm => ("class/pwm", &["pwmchip"]),
            // The USB device itself, whose name starts with the number of its bus.
            Self::Logic | Self::Radio => (
                "bus/usb/devices",
                &["1", "2", "3", "4", "5", "6", "7", "8", "9"],
            ),
        }
    }

    /// Whether another program uses the USB device directly, so its node is the device.
    #[must_use]
    pub fn is_whole_device(self) -> bool {
        matches!(self, Self::Logic | Self::Radio)
    }

    /// Udev subsystem of the device node. CAN interfaces and 1-Wire buses have none.
    fn udev_subsystem(self) -> Option<&'static str> {
        match self {
            Self::I2c => Some("i2c-dev"),
            Self::Gpio => Some("gpio"),
            Self::Adc => Some("iio"),
            Self::Uart => Some("tty"),
            Self::Spi => Some("spidev"),
            Self::Logic | Self::Radio => Some("usb"),
            Self::Infrared => Some("lirc"),
            Self::Pwm => Some("pwm"),
            // The kernel gives it through a socket, and not a node.
            Self::Can | Self::OneWire => None,
        }
    }
}

/// A supported bridge model.
#[derive(Debug, Eq, PartialEq)]
pub struct Bridge {
    pub name: &'static str,
    /// Start of the identifiers of its bridges and buses.
    pub slug: &'static str,
    pub vendor: u16,
    pub products: &'static [u16],
    pub protocols: &'static [Protocol],
    pub i2c: Option<I2cLimits>,
    pub spi: Option<SpiLimits>,
    /// Error its I2C driver returns when no device answers.
    pub no_answer: Option<Errno>,
    /// Whether the driver returns the same error for a stuck bus.
    pub no_answer_is_ambiguous: bool,
    pub adc: Option<AdcFacts>,
    /// Voltages of a circuit, in millivolts, that the buses which it drives accept.
    pub voltages_mv: Option<&'static [u32]>,
    /// Whether somebody counts its serial errors, with our settings. A driver can give
    /// counters that always stay at zero.
    pub serial_errors: Option<bool>,
    pub edges: Edges,
    pub analyzer: Option<Analyzer>,
    pub pwm: Option<PwmFacts>,
    /// GPIO lines that nobody may use.
    pub kept_lines: &'static [KeptLines],
    /// GPIO lines that can never be inputs. Releasing one leaves it low.
    pub only_outputs: &'static [u32],
    /// Oldest version of its firmware that works, as in `bcdDevice`.
    pub min_firmware: Option<u16>,
    /// Drivers of the kernel without which a protocol is not offered.
    pub drivers: &'static [(Protocol, &'static str)],
    /// Missing if its bench acceptance is not needed to use it.
    pub experiment: Option<Experiment>,
    /// Start of the name of each of its I2C adapters, with the end of the identifier of
    /// its bus. Empty if it only has one.
    pub i2c_buses: &'static [(&'static str, &'static str)],
    /// What its I2C driver means with some errors: what happened, and what to do.
    pub i2c_errors: &'static [(Errno, &'static str, &'static str)],
    /// The label of the chip with its GPIO lines, if the kernel can show others.
    pub gpio_label: Option<&'static str>,
    /// USB interfaces of its serial ports, if it has others that are not for the circuit.
    pub serial_ports: Option<&'static [&'static str]>,
    /// The slowest speed of its serial ports, if it changes a slower one in silence.
    pub slowest_baud: Option<u32>,
    /// End of the name of the firmware that controls the direction of RS-485, and how.
    pub rs485_firmware: Option<(&'static str, &'static str)>,
    /// Whether an SPI answer that arrives late can be taken as the next one.
    pub late_spi_answers: bool,
    /// Other things that a user must know, with their names.
    pub notes: &'static [(&'static str, &'static str)],
}

/// Whether a bridge announces the edges of its GPIO lines. One that does it must say
/// where it counts the ones that it loses.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Edges {
    /// It does not, and why.
    Missing(&'static str),
    /// The file, next to its GPIO chip, with how many times it had no room for some.
    Counted(&'static str),
}

impl Edges {
    #[must_use]
    pub fn counter(self) -> Option<&'static str> {
        match self {
            Self::Missing(_) => None,
            Self::Counted(file) => Some(file),
        }
    }
}

/// The channels of a bridge that make signals.
#[derive(Debug, Eq, PartialEq)]
pub struct PwmFacts {
    /// Their numbers, with their pins.
    pub channels: &'static [(u32, &'static str)],
    /// Channels with one counter, which can only have the same period.
    pub same_period: &'static [&'static [u32]],
    /// The shortest and the longest period, in nanoseconds.
    pub period_ns: (u64, u64),
}

impl PwmFacts {
    /// Its pin, if the bridge has it.
    #[must_use]
    pub fn pin(&self, channel: u32) -> Option<&'static str> {
        let mut channels = self.channels.iter();
        channels.find(|(own, _)| *own == channel).map(|own| own.1)
    }

    /// Other channels that can only have the same period.
    pub fn shares(&self, channel: u32) -> impl Iterator<Item = u32> {
        let groups = self.same_period.iter();
        let own = groups.filter(move |group| group.contains(&channel));
        own.flat_map(|group| group.iter().copied())
            .filter(move |other| *other != channel)
    }
}

/// How `sigrok-cli` reaches a logic analyzer.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Analyzer {
    /// Directly through USB, with a firmware that it gives to it.
    Fx2,
    /// Through a serial port that is not for the circuit.
    Board(&'static BoardAnalyzer),
}

/// An analyzer that captures to its own memory, and sends it at the end. Its driver says
/// that it can do more, and then waits forever.
#[derive(Debug, Eq, PartialEq)]
pub struct BoardAnalyzer {
    /// USB interface of its port.
    pub interface: &'static str,
    /// Its channels, as `sigrok-cli` calls them, are the numbers from 0.
    pub channels: usize,
    /// Its rates are this one divided by an integer.
    pub clock_hz: u64,
    pub lowest_hz: u64,
    /// Bytes that fit. A sample takes one for each group of eight channels.
    pub memory: u64,
    /// The highest rate with a trigger, divided by the groups of channels.
    pub trigger_hz: u64,
}

impl BoardAnalyzer {
    /// The rates that it makes exactly.
    #[must_use]
    pub fn rates(&self) -> Vec<u64> {
        let dividers = 1..=self.clock_hz / self.lowest_hz;
        let exact = dividers.filter(|divider| self.clock_hz.is_multiple_of(*divider));
        let mut rates: Vec<_> = exact.map(|divider| self.clock_hz / divider).collect();
        rates.reverse();
        rates
    }
}

/// A bridge that is off until somebody turns on its flag.
#[derive(Debug, Eq, PartialEq)]
pub struct Experiment {
    pub flag: &'static str,
    /// Whether its serial ports work without the flag.
    pub keeps_serial: bool,
    /// Where its kernel module is explained.
    pub module: &'static str,
}

/// A bridge with nothing known about it, which is not the same as knowing that it lacks
/// something. `None` in a fact means that no source says it.
const UNKNOWN: Bridge = Bridge {
    name: "",
    slug: "",
    vendor: 0,
    products: &[],
    protocols: &[],
    i2c: None,
    spi: None,
    no_answer: None,
    no_answer_is_ambiguous: false,
    adc: None,
    voltages_mv: None,
    serial_errors: None,
    edges: Edges::Missing("This bridge's driver has no interrupts, so it cannot announce edges"),
    analyzer: None,
    pwm: None,
    kept_lines: &[],
    only_outputs: &[],
    min_firmware: None,
    drivers: &[],
    experiment: None,
    i2c_buses: &[],
    i2c_errors: &[],
    gpio_label: None,
    serial_ports: None,
    slowest_baud: None,
    rs485_firmware: None,
    late_spi_answers: false,
    notes: &[],
};

/// The limit that says whether a bridge offers its signals.
pub const PWM_LIMIT: &str = "pwm signals";

/// What is missing if the kernel gives no node for them.
pub const PWM_MISSING: &str = "not offered: it needs Linux 6.17 or newer, and the module `pico-io` \
                               of 2026-12-28 or newer. Without them, a signal would go on after the \
                               program ends";

/// The voltages that a circuit can usually have.
pub const USUAL_MV: &[u32] = &[3300, 5000];

/// GPIO lines that the bridge needs for something else.
#[derive(Debug, Eq, PartialEq)]
pub struct KeptLines {
    pub lines: &'static [u32],
    /// Who uses them, for people.
    pub used_by: &'static str,
}

/// How the converter of a bridge works.
#[derive(Debug, PartialEq)]
pub struct AdcFacts {
    /// Lowest and highest values that it can give.
    pub raw: (i32, i32),
    /// Lowest and highest references that it can have, in millivolts.
    pub references_mv: (u32, u32),
    pub scale: AdcScale,
    /// What the reference that the kernel reports is.
    pub reference: &'static str,
    /// The first pin that can be analog, if the channels only follow the order of the
    /// configured ones.
    pub first_pin: Option<&'static str>,
    /// The channels that reach the circuit, with their pins, if it has others.
    pub channels: Option<&'static [(u32, &'static str)]>,
}

// The only value that is not an integer is one that the driver gives exactly.
impl Eq for AdcFacts {}

/// What the scale of the kernel is worth.
#[derive(Debug, PartialEq)]
pub enum AdcScale {
    Kernel,
    /// This exact value means several things, for the reason that follows.
    KernelExcept(f64, &'static str),
    /// The driver gives a wrong one, for this reason.
    Ignored(&'static str),
}

impl AdcFacts {
    /// Steps between zero and the reference.
    #[must_use]
    pub fn steps(&self) -> f64 {
        f64::from(self.raw.1) + 1.0
    }

    /// Whether a channel measures the circuit and not the bridge itself.
    #[must_use]
    pub fn has_channel(&self, channel: u32) -> bool {
        self.channels
            .is_none_or(|known| known.iter().any(|(own, _)| *own == channel))
    }

    /// The pin of a channel, if it is always the same one.
    #[must_use]
    pub fn pin(&self, channel: u32) -> Option<&'static str> {
        let (_, pin) = self.channels?.iter().find(|(own, _)| *own == channel)?;
        Some(pin)
    }

    /// Checks a reference that the user declares.
    ///
    /// # Errors
    ///
    /// Explains which ones are possible.
    pub fn check_reference(&self, millivolts: u32) -> Result<(), String> {
        let (low, high) = self.references_mv;
        if (low..=high).contains(&millivolts) {
            return Ok(());
        }
        let volts = |millivolts| f64::from(millivolts) / 1000.0;
        Err(if low == high {
            format!("The reference of this bridge is {} V", volts(low))
        } else {
            let (low, high) = (volts(low), volts(high));
            format!("The reference must be between {low} V and {high} V")
        })
    }

    fn resolution(&self) -> String {
        format!("from {} to {}", self.raw.0, self.raw.1)
    }
}

/// What a bridge can do on I2C. Every value was read in its kernel driver.
#[derive(Debug, Eq, PartialEq)]
pub struct I2cLimits {
    pub clock: I2cClock,
    pub max_write: usize,
    pub max_read: usize,
    /// Bytes written before a read without releasing the bus.
    pub max_write_before_read: usize,
}

/// The clock of an I2C bus, in hertz. Interpres never changes it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum I2cClock {
    Fixed(u32),
    /// The administrator can choose it, and the kernel says which one it is.
    Range {
        lowest: u32,
        highest: u32,
    },
}

fn kilohertz(hz: u32) -> f64 {
    f64::from(hz) / 1000.0
}

impl std::fmt::Display for I2cClock {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match *self {
            Self::Fixed(hz) => write!(f, "{} kHz, fixed", kilohertz(hz)),
            Self::Range { lowest, highest } => write!(
                f,
                "from {} to {} kHz, chosen by the administrator",
                kilohertz(lowest),
                kilohertz(highest)
            ),
        }
    }
}

impl I2cLimits {
    /// Checks a requested clock against the one that the bus has now, if it is known.
    ///
    /// # Errors
    ///
    /// Explains which clock the bridge has.
    pub fn check_clock(&self, hz: u32, now: Option<u32>) -> Result<(), String> {
        if now == Some(hz) {
            return Ok(());
        }
        let wanted = format!("{} kHz is not available", kilohertz(hz));
        Err(match (self.clock, now) {
            (I2cClock::Fixed(fixed), _) => {
                format!("{wanted}: the bridge is fixed at {} kHz", kilohertz(fixed))
            }
            (clock, Some(now)) => format!(
                "{wanted}: the bus is at {} kHz, and the bridge goes {clock}",
                kilohertz(now)
            ),
            (_, None) => format!("{wanted}: the kernel does not say the clock of the bus"),
        })
    }

    /// Checks a transfer: a write, a read, or a write followed by a read.
    ///
    /// # Errors
    ///
    /// Explains the limit that the transfer exceeds.
    pub fn check_transfer(&self, write: usize, read: usize) -> Result<(), String> {
        let max_write = if read > 0 {
            self.max_write_before_read
        } else {
            self.max_write
        };
        if write == 0 && read == 0 {
            return Err("The transfer is empty".into());
        }
        if read > self.max_read {
            return Err(format!(
                "{read} bytes were requested, but the bridge reads at most {} at once",
                self.max_read
            ));
        }
        if write > max_write {
            let when = if read > 0 { " before a read" } else { "" };
            return Err(format!(
                "{write} bytes were given, but the bridge writes at most {max_write} at once{when}"
            ));
        }
        Ok(())
    }
}

/// What a bridge can do on SPI. Every value was read in its kernel driver.
#[derive(Debug, Eq, PartialEq)]
pub struct SpiLimits {
    pub modes: &'static [u8],
    /// Lowest and highest clock, or none if the driver cannot change it.
    pub clock_hz: Option<(u32, u32)>,
    /// Whether a chip can be selected with a high level.
    pub cs_high: bool,
    /// Bytes that can be sent without releasing CS.
    pub max_transfer: usize,
    /// Bytes that the driver moves in one piece. Longer transfers go in several,
    /// without releasing CS.
    pub max_segment: usize,
}

impl SpiLimits {
    /// Checks a transfer before CS is activated.
    ///
    /// # Errors
    ///
    /// Explains the limit that the request exceeds.
    pub fn check(&self, request: &SpiTransferRequest) -> Result<(), String> {
        if !self.modes.contains(&request.mode) {
            return Err(format!(
                "Mode {} is not available: the bridge has {}",
                request.mode,
                self.modes_text()
            ));
        }
        if request.cs_high && !self.cs_high {
            return Err("The bridge can only select a chip with a low level".into());
        }
        match (request.clock_hz, self.clock_hz) {
            (0, _) => {}
            (_, None) => {
                return Err("The driver of this bridge cannot change its clock".into());
            }
            (hz, Some((low, high))) if !(low..=high).contains(&hz) => {
                return Err(format!(
                    "{} is not available: the clock goes from {} to {}",
                    megahertz(hz),
                    megahertz(low),
                    megahertz(high)
                ));
            }
            _ => {}
        }
        if request.data.is_empty() {
            return Err("The transfer is empty".into());
        }
        if request.data.len() > self.max_transfer {
            return Err(format!(
                "{} bytes were given, but the bridge sends at most {} without releasing CS",
                request.data.len(),
                self.max_transfer
            ));
        }
        Ok(())
    }

    fn modes_text(&self) -> String {
        let modes: Vec<_> = self.modes.iter().map(u8::to_string).collect();
        match &modes[..] {
            [only] => format!("only mode {only}"),
            modes => format!("modes {}", modes.join(", ")),
        }
    }

    fn clock_text(&self) -> String {
        match self.clock_hz {
            Some((low, high)) => format!("from {} to {}", megahertz(low), megahertz(high)),
            None => "not adjustable".into(),
        }
    }
}

/// Such as `3.3 V or 5 V`.
fn volts(millivolts: &[u32]) -> String {
    let texts: Vec<_> = millivolts
        .iter()
        .map(|value| format!("{} V", f64::from(*value) / 1000.0))
        .collect();
    texts.join(" or ")
}

fn megahertz(hz: u32) -> String {
    format!("{} MHz", f64::from(hz) / 1e6)
}

/// A version of `bcdDevice`, such as 0.14.
fn version(bcd: u16) -> String {
    format!("{:x}.{:02x}", bcd >> 8, bcd & 0xff)
}

impl Bridge {
    /// Checks the voltage of a circuit. The bridge may have no known ones.
    ///
    /// # Errors
    ///
    /// Explains which ones it supports.
    pub fn check_voltage(&self, millivolts: u32) -> Result<(), String> {
        let refused = self
            .voltages_mv
            .filter(|known| !known.contains(&millivolts));
        refused.map_or(Ok(()), |known| {
            Err(format!(
                "This bridge does not support {} V, but only {}",
                f64::from(millivolts) / 1000.0,
                volts(known)
            ))
        })
    }

    /// Checks the version of the firmware, which is `None` if it could not be read.
    ///
    /// # Errors
    ///
    /// Says which version it needs.
    pub fn check_firmware(&self, found: Option<u16>) -> Result<(), String> {
        let Some(needed) = self.min_firmware else {
            return Ok(());
        };
        let has = match found {
            Some(found) if found >= needed => return Ok(()),
            Some(found) => format!("it has {}", version(found)),
            None => "its version could not be read".into(),
        };
        let needed = version(needed);
        Err(format!("It needs firmware {needed} or newer, and {has}"))
    }

    /// Who keeps a GPIO line, if the user cannot have it.
    #[must_use]
    pub fn keeper(&self, line: u32) -> Option<&'static str> {
        let mut kept = self.kept_lines.iter();
        let kept = kept.find(|kept| kept.lines.contains(&line))?;
        Some(kept.used_by)
    }

    /// The driver without which it does not offer a protocol.
    #[must_use]
    pub fn needed_driver(&self, protocol: Protocol) -> Option<&'static str> {
        let mut drivers = self.drivers.iter();
        drivers.find(|(own, _)| *own == protocol).map(|own| own.1)
    }

    /// The facts that decide which results can be trusted, also when nobody knows them.
    #[must_use]
    pub fn facts(&self) -> Vec<(&'static str, String)> {
        let has = |protocol| self.protocols.contains(&protocol);
        let mut facts = Vec::new();
        if self.protocols.iter().any(|protocol| protocol.drives()) {
            let known = self.voltages_mv.map(volts);
            facts.push((
                "circuit voltage",
                known.unwrap_or_else(|| "not known".into()),
            ));
        }
        if let Some(adc) = &self.adc {
            facts.push(("adc raw values", adc.resolution()));
            if let Some(channels) = adc.channels {
                let pins: Vec<_> = channels
                    .iter()
                    .map(|(channel, pin)| format!("{channel} is {pin}"))
                    .collect();
                facts.push(("adc channels", pins.join(", ")));
            }
        }
        if has(Protocol::Gpio) {
            let edges = match self.edges {
                Edges::Missing(reason) => format!("not announced. {reason}"),
                Edges::Counted(_) => "announced, in order, and the bridge says when it lost \
                                      some with the next one that arrives"
                    .into(),
            };
            facts.push(("gpio edges", edges));
        }
        if let Some(pwm) = &self.pwm {
            let pins = pwm.channels.iter();
            let pins: Vec<_> = pins.map(|(own, pin)| format!("{own} is {pin}")).collect();
            facts.push(("pwm channels", pins.join(", ")));
            for group in pwm.same_period {
                let group: Vec<_> = group.iter().map(u32::to_string).collect();
                let text = format!("{} can only have the same one", group.join(" and "));
                facts.push(("pwm period of the channels", text));
            }
            let (lowest, highest) = pwm.period_ns;
            facts.push(("pwm period", format!("from {lowest} ns to {highest} ns")));
        }
        for kept in self.kept_lines {
            let lines: Vec<_> = kept.lines.iter().map(u32::to_string).collect();
            let text = format!("{}, by {}", lines.join(", "), kept.used_by);
            facts.push(("gpio kept lines", text));
        }
        if !self.only_outputs.is_empty() {
            let lines: Vec<_> = self.only_outputs.iter().map(u32::to_string).collect();
            facts.push((ONLY_OUTPUTS, lines.join(", ")));
        }
        if has(Protocol::Uart) {
            let counted = match self.serial_errors {
                Some(true) => "counted",
                Some(false) => "not counted by its driver",
                None => "not known if they are counted",
            };
            facts.push(("serial errors", counted.into()));
        }
        if let Some(baud) = self.slowest_baud {
            facts.push(("serial slowest speed", format!("{baud} baud")));
        }
        if let Some(needed) = self.min_firmware {
            facts.push(("firmware", format!("{} or newer", version(needed))));
        }
        for (protocol, driver) in self.drivers {
            let text = format!("{} only with `{driver}`", protocol.as_str());
            facts.push(("kernel driver", text));
        }
        facts
    }

    /// Limits that are not a number, from the PRD table (RF-02) and the drivers.
    #[must_use]
    pub fn other_limits(&self) -> Vec<(&'static str, &'static str)> {
        let mut limits = Vec::new();
        if self.i2c.is_some() {
            limits.push(("i2c transfer", "one message, or a write followed by a read"));
        }
        if self.slug == "mcp2221" {
            limits.push((
                "gpio and adc",
                "share four pins, and the ones of the ADC are not GPIO",
            ));
        }
        if self.name == "CH347T mode 3" {
            limits.push((
                "spi",
                "not in this mode; mode 1 has it, chosen with pins at power-up",
            ));
        }
        if self.slug == "ftdi" {
            limits.push((
                "i2c and spi",
                "none, only its serial ports, also in an FT232H",
            ));
        }
        if self.protocols.contains(&Protocol::Uart) {
            limits.push((
                "rs485 direction",
                if self.rs485_firmware.is_some() {
                    "only with its firmware for RS-485; with this one, use an adapter that \
                     changes it by itself"
                } else if self.slug == "maxlinear" {
                    "the driver can control it, but Interpres does not; use an adapter that \
                     changes it by itself"
                } else {
                    "not controlled; use an adapter that changes it by itself"
                },
            ));
        }
        if self.unsafe_signals() {
            limits.push((
                "spi signals",
                "some programmers drive 5 V, which can destroy a 3.3 V chip; measure them first",
            ));
        }
        if self.protocols.contains(&Protocol::Logic) {
            let (inputs, driver) = match self.analyzer {
                Some(Analyzer::Board(_)) => (
                    "GP0 to GP15, also while other buses use them; more than 3.3 V destroys the \
                     board",
                    "the one of its serial port, which sigrok uses",
                ),
                _ => (
                    "a circuit of 3.3 V or 5 V; more than that destroys the analyzer",
                    "none in the kernel; sigrok uses its USB directly",
                ),
            };
            limits.push(("logic inputs", inputs));
            limits.push(("logic driver", driver));
        }
        if self.protocols.contains(&Protocol::Radio) {
            limits.push((
                "radio",
                "only receives; its levels are relative and not calibrated",
            ));
            limits.push((
                "radio driver",
                "none of the kernel; `rtl_power` or `rtl_433` uses its USB directly",
            ));
        }
        if self.protocols.contains(&Protocol::Can) {
            limits.push((
                "can mode",
                "listen-only, and only if the firmware announces it",
            ));
        }
        if self.protocols.contains(&Protocol::OneWire) {
            limits.push((
                "1-wire",
                "off until the administrator of the computer turns it on, since its pin is GPIO; \
                 the devices need their supply wire",
            ));
        }
        if self.protocols.contains(&Protocol::Pwm) {
            limits.push((
                PWM_LIMIT,
                "only with a kernel and a module that stop the signals when the program ends; \
                 they go on while the computer sleeps",
            ));
        }
        if self.protocols.contains(&Protocol::Infrared) {
            limits.push((
                "ir code",
                "up to 1023 times and 1 s; nobody confirms that a device obeyed",
            ));
        }
        limits.extend(self.notes);
        limits
    }

    /// The flag that it needs, if it is experimental.
    #[must_use]
    pub fn experimental_flag(&self) -> Option<&'static str> {
        self.experiment.as_ref().map(|experiment| experiment.flag)
    }

    /// Whether a bus of this kind works without the flag of the bridge.
    #[must_use]
    pub fn works_without_flag(&self, protocol: Protocol) -> bool {
        let experiment = self.experiment.as_ref();
        experiment.is_none_or(|own| own.keeps_serial && protocol == Protocol::Uart)
    }

    /// What the user must know about an experimental bridge before using it.
    #[must_use]
    pub fn experimental_limit(&self, enabled: bool, driven: bool) -> Option<Limit> {
        let experiment = self.experiment.as_ref()?;
        let flag = experiment.flag;
        let value = if !enabled {
            let state = if experiment.keeps_serial {
                "only its serial port is on; to try the rest"
            } else {
                "it is off; to try it"
            };
            format!(
                "{state}, write `{flag} = true` in /etc/interpres/flags.toml and restart the \
                 service"
            )
        } else if driven {
            "never tested on our bench; do not trust its results without another tool".into()
        } else {
            let serial = if experiment.keeps_serial {
                "its serial port"
            } else {
                "its serial ports and its logic analyzer"
            };
            format!(
                "its kernel module is not loaded, so it only has {serial}; see {}",
                experiment.module
            )
        };
        Some(Limit {
            name: "experimental".into(),
            value,
            source: LimitSource::Unmeasured,
        })
    }

    /// Whether some models drive a voltage that can destroy the circuit, so the user
    /// must measure it before using them.
    #[must_use]
    pub fn unsafe_signals(&self) -> bool {
        self.slug == "ch341a"
    }

    /// Limits as shown to the user. Only the bench can provide a real speed.
    #[must_use]
    pub fn limits(&self) -> Vec<Limit> {
        let limit = |name: &str, value: String, source| Limit {
            name: name.into(),
            value,
            source,
        };
        let mut limits = Vec::new();
        if let Some(i2c) = &self.i2c {
            limits.push(limit(
                "i2c clock",
                i2c.clock.to_string(),
                LimitSource::Driver,
            ));
            for (name, bytes) in [
                ("i2c longest write", i2c.max_write),
                ("i2c longest read", i2c.max_read),
                ("i2c longest write before a read", i2c.max_write_before_read),
            ] {
                limits.push(limit(name, format!("{bytes} bytes"), LimitSource::Driver));
            }
        }
        if let Some(spi) = &self.spi {
            for (name, value) in [
                ("spi modes", spi.modes_text()),
                ("spi clock", spi.clock_text()),
                (
                    "spi longest transfer",
                    format!("{} bytes", spi.max_transfer),
                ),
            ] {
                limits.push(limit(name, value, LimitSource::Driver));
            }
        }
        for (name, value) in self.other_limits() {
            limits.push(limit(name, value.into(), LimitSource::Driver));
        }
        for (name, value) in self.facts() {
            limits.push(limit(name, value, LimitSource::Driver));
        }
        for protocol in self.protocols {
            limits.push(limit(
                &format!("{} effective speed", protocol.as_str()),
                "unmeasured".into(),
                LimitSource::Unmeasured,
            ));
        }
        limits
    }
}

/// From the patched modules of `kernel/ch347`, which nobody has loaded yet.
const CH347_I2C: I2cLimits = I2cLimits {
    clock: I2cClock::Fixed(100_000),
    max_write: 62,
    max_read: 63,
    max_write_before_read: 62,
};
const CH347_SPI: SpiLimits = SpiLimits {
    modes: &[0, 1, 2, 3],
    clock_hz: Some((468_750, 60_000_000)),
    cs_high: false,
    // What `spidev` accepts. The driver divides it without releasing CS.
    max_transfer: 4096,
    max_segment: 4096,
};

const CH347: Experiment = Experiment {
    flag: "ch347",
    keeps_serial: true,
    module: "kernel/ch347/README.md",
};

/// Identifiers, whose sources are in `crates/SOURCES.md`.
pub const BRIDGES: [Bridge; 19] = [
    Bridge {
        name: "MCP2221",
        slug: "mcp2221",
        vendor: 0x04d8,
        products: &[0x00dd],
        protocols: &[Protocol::I2c, Protocol::Gpio, Protocol::Adc, Protocol::Uart],
        i2c: Some(I2cLimits {
            clock: I2cClock::Fixed(400_000),
            // The driver splits longer messages; `i2c-dev` accepts this much.
            max_write: 8192,
            max_read: 8192,
            max_write_before_read: 8192,
        }),
        no_answer: Some(Errno::NXIO),
        adc: Some(AdcFacts {
            raw: (0, 1023),
            references_mv: (1000, 5500),
            scale: AdcScale::KernelExcept(
                1.0,
                "the driver reports the same scale for the 1.024 V reference and for the USB \
                 supply",
            ),
            reference: "internal and nominal",
            first_pin: Some("GP1"),
            channels: None,
        }),
        voltages_mv: Some(USUAL_MV),
        ..UNKNOWN
    },
    Bridge {
        name: "CP2112",
        slug: "cp2112",
        vendor: 0x10c4,
        products: &[0xea90],
        protocols: &[Protocol::I2c, Protocol::Gpio],
        i2c: Some(I2cLimits {
            clock: I2cClock::Fixed(100_000),
            max_write: 61,
            max_read: 512,
            max_write_before_read: 16,
        }),
        no_answer: Some(Errno::TIMEDOUT),
        no_answer_is_ambiguous: true,
        voltages_mv: Some(USUAL_MV),
        edges: Edges::Missing(
            "The CP2112 has no interrupts: its driver reads the lines every few milliseconds, so \
             short pulses would be lost and the times would be wrong",
        ),
        ..UNKNOWN
    },
    Bridge {
        name: "FTDI serial",
        slug: "ftdi",
        vendor: 0x0403,
        products: &[0x6001, 0x6010, 0x6011, 0x6014, 0x6015],
        protocols: &[Protocol::Uart],
        serial_errors: Some(true),
        ..UNKNOWN
    },
    Bridge {
        name: "CP210x serial",
        slug: "cp210x",
        vendor: 0x10c4,
        products: &[0xea60, 0xea61, 0xea63, 0xea70, 0xea71, 0xea7a, 0xea7b],
        protocols: &[Protocol::Uart],
        serial_errors: Some(false),
        ..UNKNOWN
    },
    Bridge {
        name: "CH340 serial",
        slug: "ch340",
        vendor: 0x1a86,
        products: &[0x5523, 0x7522, 0x7523],
        protocols: &[Protocol::Uart],
        serial_errors: Some(false),
        ..UNKNOWN
    },
    // A CH343, with the driver of every standard serial port.
    Bridge {
        name: "CH340 serial",
        slug: "ch340",
        vendor: 0x1a86,
        products: &[0x55d3],
        protocols: &[Protocol::Uart],
        ..UNKNOWN
    },
    // Only the mode for programmers. As a serial port it has another identifier.
    Bridge {
        name: "CH341A",
        slug: "ch341a",
        vendor: 0x1a86,
        products: &[0x5512],
        protocols: &[Protocol::Spi],
        spi: Some(SpiLimits {
            // The driver also accepts mode 1, but moves the clock as in mode 0.
            modes: &[0],
            clock_hz: None,
            cs_high: false,
            // `spidev` accepts 4096 bytes, which it fills with aligned segments.
            max_transfer: 960,
            // The driver silently cuts longer ones, and Linux 6.18 also writes one
            // byte out of its memory with 31.
            max_segment: 30,
        }),
        ..UNKNOWN
    },
    // The chip chooses its mode with pins, and each mode has its identifier.
    Bridge {
        name: "CH347T mode 1",
        slug: "ch347",
        vendor: 0x1a86,
        products: &[0x55db],
        protocols: &[Protocol::Spi, Protocol::I2c, Protocol::Gpio, Protocol::Uart],
        i2c: Some(CH347_I2C),
        spi: Some(CH347_SPI),
        no_answer: Some(Errno::NXIO),
        experiment: Some(CH347),
        ..UNKNOWN
    },
    Bridge {
        name: "CH347T mode 3",
        slug: "ch347",
        vendor: 0x1a86,
        products: &[0x55dd],
        protocols: &[Protocol::I2c, Protocol::Gpio, Protocol::Uart],
        i2c: Some(CH347_I2C),
        no_answer: Some(Errno::NXIO),
        experiment: Some(CH347),
        ..UNKNOWN
    },
    Bridge {
        name: "MaxLinear serial",
        slug: "maxlinear",
        vendor: 0x04e2,
        products: &[
            0x1400, 0x1401, 0x1402, 0x1403, 0x1410, 0x1411, 0x1412, 0x1414, 0x1420, 0x1422, 0x1424,
        ],
        protocols: &[Protocol::Uart],
        serial_errors: Some(false),
        ..UNKNOWN
    },
    Bridge {
        name: "candleLight CAN",
        slug: "candlelight",
        vendor: 0x1d50,
        products: &[0x606f],
        protocols: &[Protocol::Can],
        ..UNKNOWN
    },
    Bridge {
        name: "candleLight CAN",
        slug: "candlelight",
        vendor: 0x1209,
        products: &[0x2323],
        protocols: &[Protocol::Can],
        ..UNKNOWN
    },
    Bridge {
        name: "CANnectivity CAN",
        slug: "cannectivity",
        vendor: 0x1209,
        products: &[0xca01],
        protocols: &[Protocol::Can],
        ..UNKNOWN
    },
    // The first two are identifiers of other products that the clones have until they
    // receive the firmware of sigrok, which has its own one. The identifier of the empty
    // chip, 04b4:8613, is not here because many other boards have it.
    Bridge {
        name: "FX2 logic analyzer",
        slug: "fx2",
        vendor: 0x0925,
        products: &[0x3881],
        protocols: &[Protocol::Logic],
        analyzer: Some(Analyzer::Fx2),
        ..UNKNOWN
    },
    Bridge {
        name: "FX2 logic analyzer",
        slug: "fx2",
        vendor: 0x08a9,
        products: &[0x0014],
        protocols: &[Protocol::Logic],
        analyzer: Some(Analyzer::Fx2),
        ..UNKNOWN
    },
    Bridge {
        name: "FX2 logic analyzer",
        slug: "fx2",
        vendor: 0x1d50,
        products: &[0x608c, 0x608d],
        protocols: &[Protocol::Logic],
        analyzer: Some(Analyzer::Fx2),
        ..UNKNOWN
    },
    // Provisional. `op6-407` says which one is bought, and nobody has tried it.
    Bridge {
        name: "eHome infrared",
        slug: "mceusb",
        vendor: 0x0471,
        products: &[0x0815],
        protocols: &[Protocol::Infrared],
        ..UNKNOWN
    },
    // Never the whole manufacturer: it also makes card readers and network adapters.
    Bridge {
        name: "RTL-SDR",
        slug: "rtlsdr",
        vendor: 0x0bda,
        products: &[0x2832, 0x2838],
        protocols: &[Protocol::Radio],
        ..UNKNOWN
    },
    // A Raspberry Pi Pico with the firmware of ADR 0017. Nobody has tried one here.
    Bridge {
        name: "Pico USB I/O Board",
        slug: "pico",
        vendor: 0x1d50,
        products: &[0x6170],
        protocols: &[
            Protocol::I2c,
            Protocol::Spi,
            Protocol::Gpio,
            Protocol::Adc,
            Protocol::Uart,
            Protocol::Logic,
            Protocol::OneWire,
            Protocol::Pwm,
        ],
        i2c: Some(I2cLimits {
            clock: I2cClock::Range {
                lowest: 50_000,
                highest: 1_000_000,
            },
            max_write: 256,
            max_read: 256,
            max_write_before_read: 256,
        }),
        spi: Some(SpiLimits {
            modes: &[0, 1, 2, 3],
            clock_hz: Some((20_000, 50_000_000)),
            cs_high: false,
            // What `spidev` accepts. The driver divides it without releasing CS.
            max_transfer: 4096,
            max_segment: 4096,
        }),
        no_answer: Some(Errno::NXIO),
        adc: Some(AdcFacts {
            raw: (0, 4095),
            references_mv: (3300, 3300),
            scale: AdcScale::Kernel,
            reference: "the nominal supply of the board",
            first_pin: None,
            channels: Some(&[(0, "GP26"), (1, "GP27"), (2, "GP28")]),
        }),
        voltages_mv: Some(&[3300]),
        serial_errors: Some(true),
        edges: Edges::Counted("edges_lost"),
        analyzer: Some(Analyzer::Board(&BoardAnalyzer {
            interface: "9",
            channels: 16,
            clock_hz: 100_000_000,
            lowest_hz: 50,
            memory: 221_760,
            trigger_hz: 20_000_000,
        })),
        pwm: Some(PwmFacts {
            channels: &[(0, "GP2"), (1, "GP3"), (2, "GP10")],
            same_period: &[&[0, 1]],
            period_ns: (20, 167_114_250),
        }),
        kept_lines: &[
            KeptLines {
                lines: &[4, 5],
                used_by: "the I2C bus",
            },
            KeptLines {
                lines: &[16, 17, 18, 19],
                used_by: "the SPI bus",
            },
            // A port whose pin is GPIO opens, and moves nothing without any error.
            KeptLines {
                lines: &[0, 1, 8, 9, 12, 13, 14, 15],
                used_by: "the serial ports",
            },
            KeptLines {
                lines: &[23, 24],
                used_by: "the Pico itself",
            },
        ],
        // Its LED.
        only_outputs: &[25],
        min_firmware: Some(0x0015),
        drivers: &[
            (Protocol::I2c, "pico-i2c"),
            (Protocol::Spi, "dln2-spi"),
            (Protocol::Gpio, "pico-gpio"),
            (Protocol::Adc, "pico-adc"),
            (Protocol::OneWire, "pico-gpio"),
            (Protocol::Pwm, "pico-gpio"),
        ],
        experiment: Some(Experiment {
            flag: "pico",
            keeps_serial: false,
            module: "https://github.com/GerMP21/pico-io-bridge",
        }),
        i2c_buses: &[("pico-i2c-", ""), ("pico-i2c2-", "2")],
        i2c_errors: &[
            (
                Errno::IO,
                "The device answered at its address, but refused a byte",
                "Check the register and the length. A memory also refuses them while it writes.",
            ),
            (
                Errno::TIMEDOUT,
                "Something holds the bus, so the outcome is unknown",
                "Check that no device holds the lines low, and the pull-up resistors.",
            ),
            (
                Errno::AGAIN,
                "Another master used the bus at the same time, and won it",
                "Leave only one master on the bus. Interpres did not repeat the operation.",
            ),
        ],
        gpio_label: Some("pico-gpio"),
        // The last one, 9, is its logic analyzer.
        serial_ports: Some(&["1", "3", "5", "7"]),
        slowest_baud: Some(96),
        rs485_firmware: Some((
            "RS-485",
            "controlled by the board in uart1 with GP2, and in uart3 with GP10",
        )),
        late_spi_answers: true,
        notes: &[
            (
                "i2c second bus",
                "only if the administrator turns it on; it takes GP6 and GP7 from GPIO",
            ),
            (
                "spi more chips",
                "only if the administrator turns them on; they take GP20, GP21 and GP22 from GPIO",
            ),
            (
                "gpio inputs",
                "have a pull-down of about 50 kΩ, which loads the circuit",
            ),
            (
                "gpio outputs",
                "stay on while the computer sleeps, if the USB port keeps its power",
            ),
        ],
        ..UNKNOWN
    },
];

/// Bridges for the tests, with identifiers reserved for testing. The second one has every
/// fact that no real bridge has yet.
#[cfg(feature = "sim")]
const SIMULATED: &[Bridge] = &[
    Bridge {
        name: "Simulated SPI",
        slug: "simulated",
        vendor: 0x1209,
        products: &[0x0001],
        protocols: &[Protocol::Spi],
        spi: Some(SpiLimits {
            modes: &[0, 3],
            clock_hz: Some((100_000, 50_000_000)),
            cs_high: false,
            max_transfer: 4096,
            max_segment: 4096,
        }),
        voltages_mv: Some(USUAL_MV),
        ..UNKNOWN
    },
    Bridge {
        name: "Simulated board",
        slug: "simboard",
        vendor: 0x1209,
        products: &[0x0002],
        protocols: &[Protocol::I2c, Protocol::Gpio, Protocol::Adc, Protocol::Uart],
        i2c: Some(I2cLimits {
            clock: I2cClock::Range {
                lowest: 50_000,
                highest: 1_000_000,
            },
            max_write: 256,
            max_read: 256,
            max_write_before_read: 256,
        }),
        no_answer: Some(Errno::NXIO),
        adc: Some(AdcFacts {
            raw: (-2048, 2047),
            references_mv: (3300, 3300),
            scale: AdcScale::Kernel,
            reference: "of the board",
            first_pin: None,
            channels: None,
        }),
        voltages_mv: Some(&[3300]),
        serial_errors: Some(true),
        kept_lines: &[KeptLines {
            lines: &[1],
            used_by: "the SPI bus of the bridge",
        }],
        min_firmware: Some(0x0014),
        drivers: &[(Protocol::I2c, "simboard-i2c")],
        ..UNKNOWN
    },
];
#[cfg(not(feature = "sim"))]
const SIMULATED: &[Bridge] = &[];

/// Finds a bridge by its USB identifiers.
#[must_use]
pub fn find(vendor: u16, product: u16) -> Option<&'static Bridge> {
    BRIDGES
        .iter()
        .chain(SIMULATED)
        .find(|bridge| bridge.vendor == vendor && bridge.products.contains(&product))
}

/// Text of the udev rules file.
#[must_use]
pub fn udev_rules() -> String {
    let mut rules = String::from(
        "\
# SPDX-FileCopyrightText: 2026 German Martinez
# SPDX-License-Identifier: MIT OR Apache-2.0

# Generated from crates/interpres/src/bridges.rs. Do not edit. To update it:
#   cargo run -p interpres --example udev-rules > packaging/udev/70-interpres.rules
#
# Gives the interpres group the nodes of known USB bridges, and nothing else.
# ModemManager must not probe serial ports, since that sends bytes to the circuit.

ACTION==\"remove\", GOTO=\"interpres_end\"
SUBSYSTEM!=\"i2c-dev|gpio|iio|lirc|pwm|tty|spi|spidev|usb\", GOTO=\"interpres_end\"
",
    );
    for bridge in &BRIDGES {
        for protocol in bridge.protocols {
            let Some(subsystem) = protocol.udev_subsystem() else {
                continue;
            };
            // It is one more of its serial ports, which have a rule.
            if *protocol == Protocol::Logic && matches!(bridge.analyzer, Some(Analyzer::Board(_))) {
                continue;
            }
            let (_, prefixes) = protocol.sysfs();
            let kernel: Vec<_> = prefixes.iter().map(|name| format!("{name}*")).collect();
            let kernel = match protocol {
                _ if protocol.is_whole_device() => "ENV{DEVTYPE}==\"usb_device\"".into(),
                _ => format!("KERNEL==\"{}\"", kernel.join("|")),
            };
            for product in bridge.products {
                let _ = write!(
                    rules,
                    "\n# {} {}\nSUBSYSTEM==\"{subsystem}\", {kernel}, \
                     ATTRS{{idVendor}}==\"{:04x}\", ATTRS{{idProduct}}==\"{product:04x}\", \
                     GROUP=\"interpres\", MODE=\"0660\"{}\n",
                    bridge.name,
                    protocol.as_str(),
                    bridge.vendor,
                    // It would send commands to whatever is connected.
                    match protocol {
                        Protocol::Uart => ", ENV{ID_MM_PORT_IGNORE}=\"1\"",
                        _ => "",
                    },
                );
            }
        }
    }
    // These drivers create devices that no other driver takes. Loading `spidev` also
    // binds them, so the order does not matter.
    for (name, product) in [("CH341A", "5512"), ("CH347T mode 1", "55db")] {
        let _ = write!(
            rules,
            "
# {name}: give its chip selects, and no other SPI device, to spidev
ACTION==\"add\", SUBSYSTEM==\"spi\", DRIVER==\"\", \\
  ATTRS{{idVendor}}==\"1a86\", ATTRS{{idProduct}}==\"{product}\", \\
  ATTR{{driver_override}}=\"spidev\", ATTR{{[subsystem/spi]drivers_probe}}=\"%k\", \\
  RUN{{builtin}}+=\"kmod load spidev\"
"
        );
    }
    rules.push_str("\nLABEL=\"interpres_end\"\n");
    rules
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn the_packaged_rules_match_the_table() {
        let packaged = include_str!("../../../packaging/udev/70-interpres.rules");
        assert!(packaged == udev_rules(), "regenerate the rules file");
    }

    #[test]
    fn requests_beyond_the_limits_are_rejected() {
        let limits = |product| {
            let bridge = BRIDGES.iter().find(|b| b.products[0] == product);
            bridge.and_then(|b| b.i2c.as_ref()).expect("it has I2C")
        };
        let (mcp2221, cp2112) = (limits(0x00dd), limits(0xea90));

        let fixed = Some(400_000);
        let error = mcp2221
            .check_clock(100_000, fixed)
            .expect_err("it is fixed");
        assert!(error.contains("fixed at 400 kHz"), "{error}");
        assert_eq!(mcp2221.check_clock(400_000, fixed), Ok(()));

        for (write, read) in [(61, 0), (0, 512), (16, 512)] {
            assert_eq!(cp2112.check_transfer(write, read), Ok(()));
        }
        for (write, read, limit) in [(62, 0, "61"), (0, 600, "512"), (17, 1, "16")] {
            let error = cp2112.check_transfer(write, read);
            assert!(error.expect_err("too long").contains(limit));
        }
        for (write, read) in [(8193, 0), (0, 8193), (0, 0)] {
            assert!(mcp2221.check_transfer(write, read).is_err());
        }
    }

    #[test]
    fn spi_requests_beyond_the_limits_are_rejected() {
        let limits = SpiLimits {
            modes: &[0],
            clock_hz: None,
            cs_high: false,
            max_transfer: 4,
            max_segment: 2,
        };
        let request = SpiTransferRequest {
            data: vec![0; 4],
            ..SpiTransferRequest::default()
        };
        assert_eq!(limits.check(&request), Ok(()));
        let change = |change: fn(&mut SpiTransferRequest)| {
            let mut request = request.clone();
            change(&mut request);
            limits.check(&request).expect_err("it is beyond a limit")
        };
        assert!(change(|r| r.mode = 3).contains("only mode 0"));
        assert!(change(|r| r.cs_high = true).contains("low level"));
        assert!(change(|r| r.clock_hz = 1).contains("cannot change its clock"));
        assert!(change(|r| r.data.push(0)).contains("at most 4"));
        assert!(change(|r| r.data.clear()).contains("empty"));

        let limits = SpiLimits {
            clock_hz: Some((100_000, 1_000_000)),
            ..limits
        };
        for (hz, valid) in [(99_999, false), (100_000, true), (1_000_001, false)] {
            let request = SpiTransferRequest {
                clock_hz: hz,
                ..request.clone()
            };
            assert_eq!(limits.check(&request).is_ok(), valid, "{hz}");
        }
    }

    /// Rows of the tables in the document.
    fn documented() -> Vec<String> {
        BRIDGES
            .iter()
            .map(|bridge| {
                let products: Vec<_> = bridge
                    .products
                    .iter()
                    .map(|product| format!("{:04x}:{product:04x}", bridge.vendor))
                    .collect();
                let protocols: Vec<_> = bridge.protocols.iter().map(|p| p.as_str()).collect();
                format!(
                    "| {} | {} | {} |",
                    bridge.name,
                    products.join(", "),
                    protocols.join(", ")
                )
            })
            .chain(BRIDGES.iter().filter_map(|bridge| {
                let i2c = bridge.i2c.as_ref()?;
                Some(format!(
                    "| {} | {} | {} | {} | {} |",
                    bridge.name, i2c.clock, i2c.max_write, i2c.max_read, i2c.max_write_before_read
                ))
            }))
            .chain(BRIDGES.iter().filter_map(|bridge| {
                let spi = bridge.spi.as_ref()?;
                Some(format!(
                    "| {} | {} | {} | {} |",
                    bridge.name,
                    spi.modes_text(),
                    spi.clock_text(),
                    spi.max_transfer
                ))
            }))
            .chain(BRIDGES.iter().flat_map(|bridge| {
                let limits = bridge.other_limits().into_iter();
                limits.map(|(name, value)| format!("| {} | {name} | {value} |", bridge.name))
            }))
            .chain(BRIDGES.iter().flat_map(|bridge| {
                let facts = bridge.facts().into_iter();
                facts.map(|(name, value)| format!("| {} | {name} | {value} |", bridge.name))
            }))
            .collect()
    }

    #[test]
    fn the_document_matches_the_table() {
        let document = include_str!("../../../docs/bridges.md");
        let mut rows = documented();
        rows.retain(|row| !document.contains(row));
        let missing = rows.join("\n");
        assert!(
            missing.is_empty(),
            "missing from docs/bridges.md:\n{missing}"
        );
    }

    #[test]
    fn every_bridge_declares_the_limits_of_the_prd() {
        let value = |slug: &str, name: &str| {
            let bridge = BRIDGES.iter().find(|bridge| bridge.slug == slug);
            let limits = bridge.expect("it exists").limits();
            let limit = limits.into_iter().find(|limit| limit.name == name)?;
            assert_eq!(limit.source, LimitSource::Driver);
            Some(limit.value)
        };
        for (slug, name, text) in [
            ("mcp2221", "i2c clock", "400 kHz, fixed"),
            ("mcp2221", "i2c transfer", "a write followed by a read"),
            ("mcp2221", "gpio and adc", "share four pins"),
            ("cp2112", "i2c longest write", "61 bytes"),
            ("cp2112", "i2c longest read", "512 bytes"),
            ("cp2112", "i2c clock", "100 kHz"),
            ("ftdi", "i2c and spi", "FT232H"),
            ("maxlinear", "rs485 direction", "the driver can control it"),
            (
                "candlelight",
                "can mode",
                "only if the firmware announces it",
            ),
            ("cannectivity", "can mode", "listen-only"),
        ] {
            let value = value(slug, name).unwrap_or_default();
            assert!(value.contains(text), "{slug}, {name}: {value}");
        }
        for slug in ["ftdi", "cp210x", "ch340", "mcp2221"] {
            let value = value(slug, "rs485 direction").unwrap_or_default();
            assert!(value.starts_with("not controlled"), "{slug}: {value}");
        }
    }

    #[test]
    fn every_speed_is_unmeasured_until_the_bench_says_otherwise() {
        for bridge in &BRIDGES {
            let limits = bridge.limits();
            for protocol in bridge.protocols {
                let name = format!("{} effective speed", protocol.as_str());
                let limit = limits.iter().find(|limit| limit.name == name);
                let limit = limit.expect("every protocol states its speed");
                assert_eq!(limit.source, LimitSource::Unmeasured);
                assert_eq!(limit.value, "unmeasured");
            }
        }
    }

    #[test]
    fn only_the_receivers_of_a_manufacturer_are_known() {
        for product in [0x2832, 0x2838] {
            assert_eq!(find(0x0bda, product).map(|b| b.name), Some("RTL-SDR"));
        }
        // Its card readers and network adapters.
        for product in [0x0129, 0x8153, 0x8179] {
            assert_eq!(find(0x0bda, product), None);
            assert!(!udev_rules().contains(&format!("\"{product:04x}\"")));
        }
    }

    #[test]
    fn a_variable_clock_is_the_one_that_the_kernel_says() {
        let board = find(0x1209, 0x0002).expect("the simulated one");
        let limits = board.i2c.as_ref().expect("it has I2C");
        assert_eq!(limits.check_clock(100_000, Some(100_000)), Ok(()));
        let error = limits.check_clock(400_000, Some(100_000));
        let error = error.expect_err("the bus has another one");
        assert!(error.contains("is at 100 kHz") && error.contains("from 50 to 1000 kHz"));
        let error = limits.check_clock(100_000, None).expect_err("unknown");
        assert!(error.contains("does not say"), "{error}");
    }

    #[test]
    fn old_and_unreadable_firmware_is_refused() {
        let board = find(0x1209, 0x0002).expect("the simulated one");
        for found in [0x0014, 0x0015, 0x0100] {
            assert_eq!(board.check_firmware(Some(found)), Ok(()));
        }
        let error = board.check_firmware(Some(0x0012)).expect_err("it is old");
        assert_eq!(error, "It needs firmware 0.14 or newer, and it has 0.12");
        assert!(board.check_firmware(None).is_err());
        // Of the real ones, only the Pico has a known minimum.
        for bridge in &BRIDGES {
            let refused = bridge.check_firmware(None).is_err();
            assert_eq!(refused, bridge.slug == "pico", "{}", bridge.name);
        }
    }

    #[test]
    fn the_facts_of_the_bridge_are_checked() {
        let board = find(0x1209, 0x0002).expect("the simulated one");
        assert_eq!(board.check_voltage(3300), Ok(()));
        let error = board.check_voltage(5000).expect_err("it is only 3.3 V");
        assert_eq!(error, "This bridge does not support 5 V, but only 3.3 V");
        let adc = board.adc.as_ref().expect("it has an ADC");
        assert!(adc.check_reference(3300).is_ok());
        assert!(
            adc.check_reference(5000)
                .expect_err("fixed")
                .contains("is 3.3 V")
        );

        let mcp2221 = find(0x04d8, 0x00dd).and_then(|b| b.adc.as_ref());
        let mcp2221 = mcp2221.expect("it has an ADC");
        for (reference, valid) in [(999, false), (1000, true), (5500, true), (5501, false)] {
            assert_eq!(mcp2221.check_reference(reference).is_ok(), valid);
        }
    }

    #[test]
    fn the_pico_only_offers_free_pins_of_3v3() {
        let pico = find(0x1d50, 0x6170).expect("it is in the table");
        let free: Vec<_> = (0..29)
            .filter(|line| pico.keeper(*line).is_none())
            .collect();
        assert_eq!(free, [2, 3, 6, 7, 10, 11, 20, 21, 22, 25, 26, 27, 28]);
        assert!(pico.check_voltage(5000).is_err() && pico.check_voltage(3300).is_ok());
        assert!(pico.check_firmware(Some(0x0014)).is_err());
        let i2c = pico.i2c.as_ref().expect("it has I2C");
        assert!(i2c.check_transfer(256, 256).is_ok());
        assert!(i2c.check_transfer(257, 0).is_err() && i2c.check_transfer(0, 257).is_err());
        let adc = pico.adc.as_ref().expect("it has an ADC");
        assert!(adc.has_channel(2) && !adc.has_channel(3));
        assert_eq!(adc.pin(0), Some("GP26"));
    }

    #[test]
    fn no_identifier_is_repeated() {
        let mut seen = HashSet::new();
        for bridge in &BRIDGES {
            for product in bridge.products {
                assert!(seen.insert((bridge.vendor, *product)), "{}", bridge.name);
            }
        }
    }

    #[test]
    fn every_rule_requires_a_usb_identifier() {
        let rules = udev_rules();
        let granting: Vec<_> = rules
            .lines()
            .filter(|line| line.contains("MODE="))
            .collect();
        assert!(!granting.is_empty());
        for rule in granting {
            assert!(rule.contains("ATTRS{idVendor}==\""), "{rule}");
            assert!(rule.contains("ATTRS{idProduct}==\""), "{rule}");
            assert!(rule.contains("MODE=\"0660\""), "{rule}");
        }
    }
}
