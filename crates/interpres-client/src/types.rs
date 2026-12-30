// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Types sent over D-Bus.

use std::fmt;

use serde::{Deserialize, Serialize};
use zbus::Type;

/// Semantic version of the API.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct Version {
    /// It changes when older clients stop working.
    pub major: u16,
    /// It changes when something is added.
    pub minor: u16,
}

impl Version {
    /// Whether a client built for `self` can talk to a daemon that offers `daemon`.
    #[must_use]
    pub fn is_compatible_with(self, daemon: Version) -> bool {
        self.major == daemon.major
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.major, self.minor)
    }
}

/// What the daemon can do right now.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct Capabilities {
    /// Version of the D-Bus interface.
    pub api_version: Version,
    /// Version of the daemon.
    pub program_version: String,
    /// The bridges that are connected.
    pub bridges: Vec<Bridge>,
    /// State of every bus of those bridges.
    pub status: Vec<BusStatus>,
    /// What can be turned on or off.
    pub flags: Vec<FlagStatus>,
    /// The last ones since the daemon started, from the oldest.
    pub power_warnings: Vec<PowerWarning>,
}

/// The kernel reported overcurrent in a USB port.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct PowerWarning {
    /// Grows with each warning.
    pub number: u32,
    /// When it happened, in RFC 3339.
    pub time: String,
    /// Such as `1-2`, as in [`Bridge::port`].
    pub port: String,
    /// How many times since the last warning.
    pub events: u32,
    /// Bridges in the same hub, which may be affected. It is not known which one
    /// caused it, if any did.
    pub bridges: Vec<String>,
}

/// A bus the daemon offers.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct Bus {
    /// Stable identifier, such as `mcp2221-usb1-2/i2c`.
    pub id: String,
    /// What it speaks, such as `i2c`.
    pub protocol: String,
    /// Kernel name, which can change after reconnecting.
    pub node: String,
}

/// A connected USB bridge.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct Bridge {
    /// Stable identifier, such as `mcp2221-0001`.
    pub id: String,
    /// Its name for people.
    pub model: String,
    /// USB vendor and product, such as `04d8:00dd`.
    pub usb_id: String,
    /// Empty if the bridge has none.
    pub serial: String,
    /// USB port, such as `1-2`.
    pub port: String,
    /// What it offers.
    pub buses: Vec<Bus>,
    /// What it can and cannot do.
    pub limits: Vec<Limit>,
}

/// The limit with the GPIO lines that can never be inputs, such as `25, 26`.
pub const ONLY_OUTPUTS: &str = "gpio only outputs";

impl Bridge {
    /// Whether a GPIO line can never be an input. Its release leaves it low.
    #[must_use]
    pub fn is_only_output(&self, line: u32) -> bool {
        let mut limits = self.limits.iter().filter(|own| own.name == ONLY_OUTPUTS);
        limits.any(|own| own.value.split(", ").any(|own| own == line.to_string()))
    }
}

/// Something a bridge can or cannot do, and how we know.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct Limit {
    /// What is limited.
    pub name: String,
    /// The limit, for people.
    pub value: String,
    /// How we know it.
    pub source: LimitSource,
}

/// How a limit is known.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
#[zbus(signature = "s")]
pub enum LimitSource {
    /// The kernel driver imposes it.
    Driver,
    /// The manufacturer states it.
    Datasheet,
    /// Our bench measured it.
    Measured,
    /// Nobody has measured it yet.
    Unmeasured,
}

/// Whether a bus can be used, and who uses it.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct BusStatus {
    /// Its identifier.
    pub bus: String,
    /// Whether it can be used.
    pub state: BusState,
    /// Program that has the bus, such as `interpres-cli (PID 1234)`, or empty.
    pub client: String,
    /// Voltage of the circuit that this program declared, or 0.
    pub voltage_mv: u32,
}

/// Whether a bus can be used.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
#[zbus(signature = "s")]
pub enum BusState {
    /// Nobody has it.
    Free,
    /// A client has it.
    InUse,
    /// An operation that timed out is still blocked in the kernel.
    Degraded,
}

/// What a scan of an I2C bus found. An address that is in no list did not answer.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct I2cScan {
    /// Addresses that answered.
    pub present: Vec<u8>,
    /// A kernel driver uses them, so they were not probed.
    pub used_by_kernel: Vec<u8>,
    /// Addresses that could not be probed.
    pub failed: Vec<I2cProbeFailure>,
    /// The scan ended before reaching them.
    pub untested: Vec<u8>,
    /// Probed by reading a byte. The rest received a quick write.
    pub probed_by_reading: Vec<u8>,
    /// What the user must know to understand the result.
    pub notes: Vec<String>,
}

/// An address that could not be probed.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct I2cProbeFailure {
    /// The address, of 7 bits.
    pub address: u8,
    /// The kernel's error number, or 0.
    pub errno: i32,
    /// What the kernel said.
    pub message: String,
}

/// What to read from an I2C device.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct I2cReadRequest {
    /// The device, with 7 bits.
    pub address: u8,
    /// Where to start, unless `register_bytes` is 0.
    pub register: u16,
    /// Size of the register's number: 1, 2, or 0 to read without choosing one.
    pub register_bytes: u8,
    /// How many bytes.
    pub length: u32,
    /// Required clock, or 0 for the bridge's own.
    pub clock_hz: u32,
}

/// Messages for one device, sent without releasing the bus in between.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct I2cTransferRequest {
    /// The device, with 7 bits.
    pub address: u8,
    /// What to do, in order.
    pub messages: Vec<I2cMessage>,
    /// Required clock, or 0 for the bridge's own.
    pub clock_hz: u32,
    /// The user accepts that the device may be a memory.
    pub memory_confirmed: bool,
}

/// Either bytes to write or a number of bytes to read.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct I2cMessage {
    /// Bytes to write. Empty in a read.
    pub data: Vec<u8>,
    /// Bytes to read. 0 in a write.
    pub read_length: u32,
}

impl I2cMessage {
    /// A message that writes.
    #[must_use]
    pub fn write(data: impl Into<Vec<u8>>) -> Self {
        Self {
            data: data.into(),
            read_length: 0,
        }
    }

    /// A message that reads.
    #[must_use]
    pub fn read(length: u32) -> Self {
        Self {
            data: Vec::new(),
            read_length: length,
        }
    }
}

/// What an I2C device answered.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct I2cData {
    /// The bytes, of every read in order.
    pub data: Vec<u8>,
    /// How it was done.
    pub method: I2cMethod,
}

/// Which of the kernel's interfaces was used.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
#[zbus(signature = "s")]
pub enum I2cMethod {
    /// Whole messages, as in `I2C_RDWR`.
    Raw,
    /// SMBus commands, for the bridges that only have those.
    Smbus,
}

/// Bytes to send over SPI. The same number of bytes is received meanwhile.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct SpiTransferRequest {
    /// The bytes to send.
    pub data: Vec<u8>,
    /// From 0 to 3.
    pub mode: u8,
    /// Highest clock, or 0 for the bridge's own.
    pub clock_hz: u32,
    /// Whether the chip is selected with a high level instead of a low one.
    pub cs_high: bool,
    /// The user measured the voltage of the signals. Some bridges need it, because
    /// they can drive more than the declared voltage.
    pub signals_checked: bool,
}

/// What an SPI transfer received. SPI has no acknowledgment, so it does not prove
/// that a chip answered.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct SpiData {
    /// The bytes that arrived while the others were sent.
    pub data: Vec<u8>,
    /// The clock of the request, or 0 if it asked for none.
    pub requested_hz: u32,
    /// The clock that the driver accepted, or 0 if it does not say.
    pub accepted_hz: u32,
    /// What our bench knows about the real clock.
    pub effective_clock: LimitSource,
}

/// How to talk to a flash memory.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct FlashSettings {
    /// Highest clock, or 0 for the bridge's own.
    pub clock_hz: u32,
    /// The user measured the voltage of the signals, as in [`SpiTransferRequest`].
    pub signals_checked: bool,
}

/// Which flash memory answered.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct FlashIdentity {
    /// The three bytes of its JEDEC ID.
    pub jedec_id: Vec<u8>,
    /// Empty if its code is not known.
    pub manufacturer: String,
    /// Empty if the memory is not known, which does not prevent a copy.
    pub name: String,
    /// In bytes, or 0 if it is not known.
    pub capacity: u64,
    /// How the capacity is known.
    pub capacity_source: CapacitySource,
    /// What the memory says about itself: `found`, `missing` or `damaged`.
    pub sfdp: SfdpState,
    /// Command that reads all of it, or 0 if none is known.
    pub read_command: u8,
    /// Whether it was erasing or programming, which something else asked for.
    pub busy: bool,
}

/// How the capacity of a memory is known.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
#[zbus(signature = "s")]
pub enum CapacitySource {
    /// The memory says it.
    Sfdp,
    /// The datasheet of a memory with this identity says it.
    Datasheet,
    /// The user declared it.
    User,
    /// Nobody knows it.
    Unknown,
}

/// The parameters that a memory has about itself.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
#[zbus(signature = "s")]
pub enum SfdpState {
    /// It has them, and they are valid.
    Found,
    /// It does not have them.
    Missing,
    /// It has something that is not valid.
    Damaged,
}

/// What to copy of a flash memory.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct FlashDumpRequest {
    /// How to talk to it.
    pub settings: FlashSettings,
    /// Capacity in bytes that the user declares, or 0. It is only for a memory whose
    /// capacity is not known.
    pub capacity: u64,
    /// Read it only once, without a comparison.
    pub once: bool,
}

/// What a logic analyzer has.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct LogicDevice {
    /// Its name for people.
    pub model: String,
    /// Names of its channels, in order.
    pub channels: Vec<String>,
    /// Samples per second that it can take, or empty if it can take any in a range.
    pub rates_hz: Vec<u64>,
    /// The lowest rate.
    pub lowest_hz: u64,
    /// The highest rate.
    pub highest_hz: u64,
    /// Between two rates of the range, or 0 with a list.
    pub step_hz: u64,
    /// The program that uses it, with its version.
    pub program: String,
    /// Bytes of samples that fit in the analyzer, which only sends them at the end. A
    /// sample takes one for each group of eight channels that the capture uses. It is 0 if
    /// they are sent during the capture.
    pub memory: u64,
    /// Whether a capture can wait for some levels.
    pub triggers: bool,
}

impl LogicDevice {
    /// The most samples that fit with some channels, if its memory limits them.
    #[must_use]
    pub fn most_samples(&self, channels: &[String]) -> Option<u64> {
        let wanted = |(place, name)| {
            let is_wanted = channels.is_empty() || channels.contains(name);
            is_wanted.then_some(place / 8)
        };
        let groups: std::collections::BTreeSet<usize> = self
            .channels
            .iter()
            .enumerate()
            .filter_map(wanted)
            .collect();
        (self.memory > 0).then(|| self.memory / groups.len().max(1) as u64)
    }
}

/// What a radio receiver has. It cannot transmit.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct RadioReceiver {
    /// Its tuner, such as `Fitipower FC0013`.
    pub tuner: String,
    /// Lowest and highest frequencies that this tuner usually reaches, or empty if they
    /// are not known. Some tuners have a gap.
    pub ranges_hz: Vec<(u64, u64)>,
    /// Its gains, in tenths of a decibel.
    pub gains_tenths: Vec<i32>,
    /// The program that measures.
    pub program: String,
    /// SHA-256 of that program, which does not say its version.
    pub program_sha256: String,
}

impl RadioReceiver {
    /// Whether the range of its tuner is known.
    #[must_use]
    pub fn is_range_known(&self) -> bool {
        !self.ranges_hz.is_empty()
    }

    /// Whether its tuner can reach a whole range. An unknown tuner may.
    #[must_use]
    pub fn reaches(&self, low_hz: u64, high_hz: u64) -> bool {
        let mut ranges = self.ranges_hz.iter();
        !self.is_range_known() || ranges.any(|(low, high)| *low <= low_hz && high_hz <= *high)
    }
}

/// Which frequencies to measure, and how.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct SpectrumRequest {
    /// Start of the range.
    pub low_hz: u64,
    /// End of the range.
    pub high_hz: u64,
    /// Largest distance between two levels. The real one can be smaller.
    pub step_hz: u32,
    /// Let the receiver choose the gain, so that its levels cannot be compared with
    /// those of another capture.
    pub automatic_gain: bool,
    /// One of the gains of the receiver, unless it is automatic.
    pub gain_tenths: i32,
    /// How long to measure.
    pub seconds: u32,
}

/// A spectrum that is being captured.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct SpectrumStarted {
    /// Where it is.
    pub session: String,
    /// Its name in the session.
    pub file: String,
    /// What measures it.
    pub receiver: RadioReceiver,
    /// Seconds between two sweeps, at least.
    pub interval_s: u32,
}

/// A frequency that stood out.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize, Type)]
pub struct SpectrumPeak {
    /// Where its level was the highest.
    pub hz: u64,
    /// Its highest level, in decibels that are relative and not calibrated.
    pub level_db: f64,
    /// Whether the receiver itself can have produced it.
    pub doubtful: bool,
}

/// How the capture of a spectrum ended, complete or not.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize, Type)]
pub struct SpectrumCapture {
    /// Where it is.
    pub session: String,
    /// Its name in the session, or empty if there are no sweeps.
    pub file: String,
    /// What measured it.
    pub receiver: RadioReceiver,
    /// What was asked for.
    pub request: SpectrumRequest,
    /// Sweeps in the file. The first one does not count for the peaks.
    pub sweeps: u32,
    /// Sweeps that were cut and discarded.
    pub cut: u32,
    /// Sweeps that could not wait for the disk.
    pub not_stored: u32,
    /// Whether it lasted as long as requested.
    pub complete: bool,
    /// Median of the highest levels, in the same decibels as the peaks.
    pub floor_db: f64,
    /// What stood out over it, from the strongest.
    pub peaks: Vec<SpectrumPeak>,
    /// SHA-256 of the file, in hexadecimal, or empty.
    pub sha256: String,
    /// Why it ended early, or empty.
    pub problem: String,
    /// What to do about it, or empty.
    pub action: String,
}

/// What tells a radio sensor from the others of its model. None of it proves which one
/// it is: it can be repeated, and in many models it changes with the battery.
#[derive(
    Clone, Debug, Default, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Type,
)]
pub struct SensorKey {
    /// As `rtl_433` calls it.
    pub model: String,
    /// Its identifier, or empty if it sends none.
    pub id: String,
    /// Its channel, or empty if it sends none.
    pub channel: String,
}

/// Where to listen to radio sensors, and which ones to save.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct SensorsRequest {
    /// Center of what the receiver listens to.
    pub frequency_hz: u64,
    /// Let the receiver choose the gain.
    pub automatic_gain: bool,
    /// One of the gains of the receiver, unless it is automatic.
    pub gain_tenths: i32,
    /// How long to listen.
    pub seconds: u32,
    /// Sensors that are saved from the start. No other one is, until it is chosen.
    pub saved: Vec<SensorKey>,
}

/// A reception of radio sensors that started.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct SensorsStarted {
    /// Where the chosen ones are saved.
    pub session: String,
    /// Name of the file in the session. It disappears if nothing is saved.
    pub file: String,
    /// What receives them.
    pub receiver: RadioReceiver,
}

/// Something that a radio sensor measured.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize, Type)]
pub struct SensorValue {
    /// What it is, such as `temperature`.
    pub name: String,
    /// Its value, in the unit.
    pub value: f64,
    /// Such as `°C`.
    pub unit: String,
}

/// The messages of one chosen sensor in a reception.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize, Type)]
pub struct SensorSummary {
    /// Which one.
    pub key: SensorKey,
    /// How many of its messages were saved.
    pub messages: u32,
    /// How many of them have no check of their content.
    pub unverified: u32,
    /// The first value of each measurement.
    pub first: Vec<SensorValue>,
    /// The last ones.
    pub last: Vec<SensorValue>,
    /// The lowest ones.
    pub lowest: Vec<SensorValue>,
    /// The highest ones.
    pub highest: Vec<SensorValue>,
}

/// How a reception of radio sensors ended, complete or not.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize, Type)]
pub struct SensorsCapture {
    /// Where it is.
    pub session: String,
    /// Its name in the session, or empty if nothing was saved.
    pub file: String,
    /// What received it.
    pub receiver: RadioReceiver,
    /// What was asked for, with the sensors that were being saved at the end.
    pub request: SensorsRequest,
    /// Each sensor that has something in the file.
    pub sensors: Vec<SensorSummary>,
    /// Messages in the file.
    pub saved: u32,
    /// Messages of sensors that nobody chose. Nothing else is kept of them.
    pub not_chosen: u32,
    /// Messages of what is not a sensor, such as a remote control.
    pub others: u32,
    /// Lines that were not understood and were discarded.
    pub not_understood: u32,
    /// Messages of chosen sensors that could not wait for the disk.
    pub not_stored: u32,
    /// Whether it lasted as long as requested.
    pub complete: bool,
    /// SHA-256 of the file, in hexadecimal, or empty.
    pub sha256: String,
    /// Why it ended early, or empty.
    pub problem: String,
    /// What to do about it, or empty.
    pub action: String,
}

/// Whether a LoRa board can transmit by itself, as its settings say.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
#[zbus(signature = "s")]
pub enum LoraTransmission {
    /// It takes part in the mesh.
    On,
    /// Its transmission is off, or it has no region yet.
    Off,
    /// It did not say it.
    #[default]
    Unknown,
}

/// What a LoRa board with the Meshtastic firmware says about itself. A text is empty,
/// and a number is 0, if it did not say it.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize, Type)]
pub struct LoraBoard {
    /// Its identifier in the mesh, such as `!a1b2c3d4`.
    pub node: String,
    /// Version of its firmware.
    pub firmware: String,
    /// What it does for the mesh, such as `CLIENT_MUTE`.
    pub role: String,
    /// Region whose rules it follows. Without one it does not transmit.
    pub region: String,
    /// Usual settings of the radio, such as `LONG_FAST`, or empty if the next three were
    /// chosen by hand.
    pub preset: String,
    /// Width of the signal.
    pub bandwidth_khz: u32,
    /// From 5 to 12.
    pub spread_factor: u32,
    /// The second number of 4/5 to 4/8.
    pub coding_rate: u32,
    /// Which of the frequencies of the region, or 0 if it depends on its channel.
    pub slot: u32,
    /// Frequency chosen by hand instead.
    pub frequency_mhz: f64,
    /// Whether it can transmit by itself.
    pub transmission: LoraTransmission,
}

/// How long to receive what LoRa nodes measure, and which ones to save.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct LoraRequest {
    /// How long to listen.
    pub seconds: u32,
    /// Identifiers of the nodes that are saved from the start. No other one is, until it
    /// is chosen.
    pub saved: Vec<String>,
}

/// A reception of LoRa nodes that started.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize, Type)]
pub struct LoraStarted {
    /// Where the chosen ones are saved.
    pub session: String,
    /// Name of the file in the session. It disappears if nothing is saved.
    pub file: String,
    /// What receives them.
    pub board: LoraBoard,
}

/// The messages of one chosen node in a reception.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize, Type)]
pub struct LoraSummary {
    /// Its identifier.
    pub node: String,
    /// The last name that it gave, or empty.
    pub name: String,
    /// How many of its messages were saved.
    pub messages: u32,
    /// How many of them came through another node.
    pub repeated: u32,
    /// The first value of each measurement.
    pub first: Vec<SensorValue>,
    /// The last ones.
    pub last: Vec<SensorValue>,
    /// The lowest ones.
    pub lowest: Vec<SensorValue>,
    /// The highest ones.
    pub highest: Vec<SensorValue>,
}

/// How a reception of LoRa nodes ended, complete or not.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize, Type)]
pub struct LoraCapture {
    /// Where it is.
    pub session: String,
    /// Its name in the session, or empty if nothing was saved.
    pub file: String,
    /// What received it, as it was at the end.
    pub board: LoraBoard,
    /// What was asked for, with the nodes that were being saved at the end.
    pub request: LoraRequest,
    /// Each node that has something in the file.
    pub nodes: Vec<LoraSummary>,
    /// Messages in the file.
    pub saved: u32,
    /// Telemetry of nodes that nobody chose. Nothing else is kept of it.
    pub not_chosen: u32,
    /// Other messages of the mesh, such as those between people.
    pub others: u32,
    /// Messages that were not whole and were discarded.
    pub damaged: u32,
    /// Messages of chosen nodes that could not wait for the disk.
    pub not_stored: u32,
    /// Whether it lasted as long as requested.
    pub complete: bool,
    /// SHA-256 of the file, in hexadecimal, or empty.
    pub sha256: String,
    /// Why it ended early, or empty.
    pub problem: String,
    /// What to do about it, or empty.
    pub action: String,
}

/// Whether a radio of this computer can be used. Interpres never turns it on.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
#[zbus(signature = "s")]
pub enum RadioState {
    /// It can be used.
    On,
    /// Somebody turned it off with a program.
    Off,
    /// A switch, a key or airplane mode keeps it off.
    Blocked,
    /// The computer has none, or its driver did not start.
    #[default]
    Missing,
    /// The service of the system that controls it is not running.
    NoService,
}

/// One code to look at this computer, which one other computer can use at a time.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct SharingGuest {
    /// Identifies it, to revoke it.
    pub number: u32,
    /// When the code stops being valid.
    pub expires: String,
    /// Address of the computer that is connected, or empty.
    pub address: String,
    /// When it connected, or empty.
    pub since: String,
}

/// An interface of this computer that can be shared.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct SharingPlace {
    /// Its name, such as `wlan0`.
    pub interface: String,
    /// Its address in that network.
    pub address: String,
    /// Whether it is a tunnel, which can lead to any other network.
    pub tunnel: bool,
}

/// Whether other computers can look at this one.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct SharingState {
    /// Whether it listens.
    pub active: bool,
    /// Address and port where it listens, or empty.
    pub address: String,
    /// Its name, or empty.
    pub interface: String,
    /// Whether the interface is a tunnel, which can lead to any other network.
    pub tunnel: bool,
    /// The only session that is shown, or empty for the ones that are active meanwhile.
    pub session: String,
    /// The codes that are still valid.
    pub guests: Vec<SharingGuest>,
    /// Connections that were refused.
    pub refused: u32,
}

/// An open network port or connection.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct NetworkPort {
    /// Its identifier, to send, to close it and in the sessions.
    pub bus: String,
    /// Address and port of this computer.
    pub local: String,
    /// Addresses where a listener can be reached, with their interface if it uses all
    /// of them.
    pub exposed: Vec<String>,
}

/// An access point.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct WifiNetwork {
    /// Name of the network, which may be repeated. Empty if it is hidden.
    pub name: String,
    /// The bytes of the name in hexadecimal, since any byte is valid.
    pub ssid: String,
    /// Address of the access point.
    pub bssid: String,
    /// The frequency of its channel, in MHz.
    pub frequency_mhz: u32,
    /// 0 if the frequency is not a known one.
    pub channel: u16,
    /// `2.4 GHz`, `5 GHz`, `6 GHz`, or empty.
    pub band: String,
    /// Such as `open`, `WPA2` or `WPA2, WPA3`.
    pub security: String,
    /// Quality that `NetworkManager` calculates. It is not a measurement.
    pub strength_percent: u8,
    /// Seconds since it was heard in a scan. It means nothing without `age_known`.
    pub age_s: u32,
    /// Whether the age is known.
    pub age_known: bool,
    /// Measured by the driver. It means nothing without `signal_known`.
    pub signal_dbm: i16,
    /// Milliseconds since the driver measured it.
    pub signal_age_ms: u32,
    /// Whether the driver says the signal.
    pub signal_known: bool,
    /// Whether this computer uses it.
    pub connected: bool,
}

/// A `WiFi` interface of this computer.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct WifiStatus {
    /// Its identifier in the sessions, such as `wifi-wlan0/wifi`, or empty.
    pub bus: String,
    /// Such as `wlan0`, or empty if there is none.
    pub interface: String,
    /// Whether it can be used.
    pub state: RadioState,
    /// What to do to use it, or empty if it is on.
    pub action: String,
    /// Whether it uses an access point.
    pub connected: bool,
    /// The access point in use, if there is one.
    pub network: WifiNetwork,
    /// Speed of the link that the driver says, in kbit/s.
    pub bitrate_kbps: u32,
}

/// The networks that an interface knows, from the strongest.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct WifiScan {
    /// Its name, or empty if there is none.
    pub interface: String,
    /// Whether there was a new scan. If not, look at the age of each network.
    pub fresh: bool,
    /// Why there was not, or empty.
    pub note: String,
    /// Those networks.
    pub networks: Vec<WifiNetwork>,
}

/// The Bluetooth radio of this computer.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct BleRadio {
    /// Its identifier in the sessions, such as `bluetooth-hci0/ble`, or empty.
    pub bus: String,
    /// Whether it can be used.
    pub state: RadioState,
    /// What to do to use it, or empty if it is on.
    pub action: String,
    /// Whether it is scanning because a client of Interpres asked for it.
    pub scanning: bool,
}

/// A device that was heard, or that is connected.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct BleDevice {
    /// Its address, such as `AA:BB:CC:DD:EE:FF`.
    pub address: String,
    /// `public` or `random`. A random one can change, so two addresses may be the
    /// same device.
    pub address_type: String,
    /// Empty if the device does not publish it.
    pub name: String,
    /// The last signal in dBm. It means nothing without `rssi_known`.
    pub rssi_dbm: i16,
    /// Whether the signal is known.
    pub rssi_known: bool,
    /// UUIDs that it announces.
    pub services: Vec<String>,
    /// When it was heard for the last time, or empty if this scan did not hear it.
    pub last_seen: String,
    /// Whether this computer has a connection with it.
    pub connected: bool,
}

/// What a scan has heard until now.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct BleScan {
    /// The radio that listens.
    pub radio: BleRadio,
    /// In the order in which they were heard for the first time.
    pub devices: Vec<BleDevice>,
}

/// How far a capture of Bluetooth traffic is.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct BleTrafficProgress {
    /// Whether every packet since now is accounted for.
    pub active: bool,
    /// How long it has lasted.
    pub seconds: u32,
    /// Packets in the file.
    pub packets: u64,
    /// Not saved, because they are of other devices or nobody can tell.
    pub others: u64,
    /// Not saved, because they can carry keys.
    pub keys: u64,
    /// That the kernel discarded, or that did not fit.
    pub lost: u64,
}

/// The capture of Bluetooth traffic in progress, of any client.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct BleTrafficState {
    /// Address of the device, or empty if there is no capture.
    pub device: String,
    /// How far it is. It means nothing without a device.
    pub progress: BleTrafficProgress,
}

/// A capture of the traffic of one BLE device that ended.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct BleTraffic {
    /// Where it is.
    pub session: String,
    /// Its name in the session, or empty if nothing was saved.
    pub file: String,
    /// Address of the device.
    pub device: String,
    /// The same totals, at the end.
    pub progress: BleTrafficProgress,
    /// SHA-256 of the file, in hexadecimal.
    pub sha256: String,
    /// Whether the device was connected before. The number of that connection is not
    /// known, so its packets are among the ones that nobody can tell.
    pub was_connected: bool,
    /// Why it ended: `stopped`, `time`, `size` or `failed`.
    pub end: String,
    /// What failed, or empty.
    pub problem: String,
    /// What to do about it, or empty.
    pub action: String,
}

/// A service of a connected device.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct BleService {
    /// Identifies it in its device.
    pub handle: u16,
    /// Which service it is.
    pub uuid: String,
    /// Empty if it is not a standard one.
    pub name: String,
    /// What it has.
    pub characteristics: Vec<BleCharacteristic>,
}

/// A value of a device.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct BleCharacteristic {
    /// Identifies it in its device, since a UUID can be repeated.
    pub handle: u16,
    /// Which characteristic it is.
    pub uuid: String,
    /// Empty if it is not a standard one.
    pub name: String,
    /// What the device permits, such as `read`, `notify` or `write`. Interpres never
    /// writes.
    pub operations: Vec<String>,
}

impl BleCharacteristic {
    /// Whether the device lets it be read.
    #[must_use]
    pub fn can_read(&self) -> bool {
        self.permits(&["read"])
    }

    /// Whether the device announces its changes.
    #[must_use]
    pub fn can_subscribe(&self) -> bool {
        self.permits(&["notify", "indicate"])
    }

    fn permits(&self, names: &[&str]) -> bool {
        let mut operations = self.operations.iter();
        operations.any(|operation| names.contains(&operation.as_str()))
    }
}

/// What to capture with a logic analyzer.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct LogicCaptureRequest {
    /// Names from [`LogicDevice`], or empty for all of them.
    pub channels: Vec<String>,
    /// Samples per second.
    pub rate_hz: u64,
    /// How many samples to take.
    pub samples: u64,
    /// The levels that start the capture, all of them at once, or empty to start now. They
    /// are levels and not edges: if they are already there, it starts at once.
    pub trigger: Vec<LogicLevel>,
    /// Percentage of the samples from before the trigger, up to 99.
    pub before_percent: u8,
    /// Seconds to wait for the trigger, up to 3600, or 0 for 30.
    pub wait_seconds: u32,
}

/// A level of a channel.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct LogicLevel {
    /// Name from [`LogicDevice`].
    pub channel: String,
    /// Whether it is a high level.
    pub high: bool,
}

/// How far a capture is, in samples.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct LogicProgress {
    /// The ones that were asked for.
    pub requested: u64,
    /// The ones that arrived.
    pub captured: u64,
}

/// A capture of a logic analyzer, complete or not.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct LogicCapture {
    /// Where it is.
    pub session: String,
    /// Its name in the session, or empty if there are no samples.
    pub file: String,
    /// Samples per second that were used.
    pub rate_hz: u64,
    /// Names of the channels that were captured.
    pub channels: Vec<String>,
    /// Samples that were asked for.
    pub requested: u64,
    /// Samples in the file.
    pub samples: u64,
    /// SHA-256 of the file, in hexadecimal, or empty.
    pub sha256: String,
    /// Why it ended early, or empty.
    pub problem: String,
    /// What to do about it, or empty.
    pub action: String,
}

impl LogicCapture {
    /// Whether it has every sample that was requested.
    #[must_use]
    pub fn is_complete(&self) -> bool {
        self.samples == self.requested
    }
}

/// How far a copy is, in bytes.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct FlashProgress {
    /// Size of the memory.
    pub capacity: u64,
    /// Read for the first time.
    pub read: u64,
    /// Read again and compared.
    pub compared: u64,
}

/// A copy of a flash memory, complete or not.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct FlashDump {
    /// Where it is.
    pub session: String,
    /// Its name in the session.
    pub file: String,
    /// The memory that answered.
    pub identity: FlashIdentity,
    /// In bytes. It can come from the user.
    pub capacity: u64,
    /// How the capacity is known.
    pub capacity_source: CapacitySource,
    /// Bytes in the file. If they are fewer than the capacity, the copy is partial.
    pub valid_bytes: u64,
    /// SHA-256 of the file, in hexadecimal.
    pub sha256: String,
    /// Whether a second reading was the same.
    pub comparison: FlashComparison,
    /// Address of the first difference between both readings, if there was one.
    pub first_difference: u64,
    /// How many bytes were different.
    pub different_bytes: u64,
    /// Why it ended early. Empty if it did not.
    pub problem: String,
    /// What to do about it, or empty.
    pub action: String,
}

impl FlashDump {
    /// Whether the whole memory is in the file.
    #[must_use]
    pub fn is_complete(&self) -> bool {
        self.valid_bytes == self.capacity
    }

    /// Whether it is complete and a second reading was the same.
    #[must_use]
    pub fn is_verified(&self) -> bool {
        self.is_complete() && self.comparison == FlashComparison::Identical
    }
}

/// The result of reading a memory twice.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
#[zbus(signature = "s")]
pub enum FlashComparison {
    /// Both readings are the same.
    Identical,
    /// The copy is unreliable.
    Different,
    /// The second reading was not done, or did not end.
    NotDone,
}

/// A line of a GPIO chip.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct GpioLine {
    /// Its number in the chip.
    pub line: u32,
    /// Name given by the driver, or empty.
    pub name: String,
    /// Whether it is an input or an output.
    pub direction: GpioDirection,
    /// Program or driver that uses it, or empty.
    pub used_by: String,
}

/// What a GPIO line does.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
#[zbus(signature = "s")]
pub enum GpioDirection {
    /// It is read.
    Input,
    /// It drives the circuit.
    Output,
}

/// Which edges to watch.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
#[zbus(signature = "s")]
pub enum GpioEdge {
    /// From low to high.
    Rising,
    /// From high to low.
    Falling,
    /// All of them.
    Both,
}

/// Some lines that are being watched.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct EdgesStarted {
    /// Where the edges are recorded.
    pub session: String,
    /// Name of the file in the session. It disappears if nothing arrives.
    pub file: String,
}

/// An analog reading and where its volts come from.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize, Type)]
pub struct AdcReading {
    /// Its number.
    pub channel: u32,
    /// What the converter gave.
    pub raw: i32,
    /// The lowest value that it can give, which is negative if it measures both signs.
    /// Older sessions do not have it.
    #[serde(default)]
    pub min_raw: i32,
    /// The highest value that it can give.
    pub max_raw: i32,
    /// Without a scale, `scale_mv` and `millivolts` mean nothing.
    pub scale_known: bool,
    /// Millivolts of each step.
    pub scale_mv: f64,
    /// The voltage.
    pub millivolts: f64,
    /// What the voltage is compared with, for people.
    pub reference: String,
    /// Whether it is at an end of its range, so the real voltage can be beyond it.
    pub saturated: bool,
    /// What the user must know to understand the reading.
    pub notes: Vec<String>,
}

/// What an infrared device can do.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct IrDevice {
    /// Whether it records codes.
    pub receives: bool,
    /// Whether it sends codes.
    pub sends: bool,
    /// Whether it can send with a carrier that is not the usual one.
    pub sets_carrier: bool,
}

/// An infrared code, as the times that the light was on and off.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct IrCode {
    /// Microseconds of light and of darkness in turn. It starts and ends with light.
    pub times_us: Vec<u32>,
    /// Frequency of the light, or 0 if the receiver did not measure it. The usual one,
    /// 38 kHz, is sent then.
    pub carrier_hz: u32,
    /// Whether all of it arrived. An incomplete one is never sent.
    pub complete: bool,
    /// Why it is incomplete, for people, or empty.
    pub reason: String,
}

/// A channel of a bridge that makes signals, and what it makes for the caller.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct PwmChannel {
    /// Its number.
    pub channel: u32,
    /// Its pin, such as `GP2`.
    pub pin: String,
    /// Other channels that can only have the same period.
    pub shares_period_with: Vec<u32>,
    /// Whether the caller has a signal in it.
    pub on: bool,
    /// The period that the driver announces, in nanoseconds, or 0. Nobody measured it.
    pub period_ns: u64,
    /// The time that the pin is high in each period, as announced, or 0.
    pub pulse_ns: u64,
}

/// The signal that a bridge makes, as its driver announces it. Nobody measured it.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct PwmSignal {
    /// Number of its channel.
    pub channel: u32,
    /// In nanoseconds.
    pub period_ns: u64,
    /// The time that the pin is high in each period, in nanoseconds.
    pub pulse_ns: u64,
}

/// The state of a 1-Wire bus.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct OneWireStatus {
    /// Whether the bridge uses its pin for 1-Wire. If not, it is GPIO.
    pub on: bool,
    /// File where the administrator of the computer writes `1` to turn it on.
    pub switch: String,
    /// Why it cannot be used although it is on, for people, or empty.
    pub problem: String,
}

/// A device that answered in a 1-Wire bus.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct OneWireDevice {
    /// Its number as Linux writes it, such as `28-0403020164ff`.
    pub number: String,
    /// The kind of device, which is also at the start of the number.
    pub family: u8,
    /// Whether the CRC of the number is right.
    pub valid: bool,
    /// Its model, which can be read, or empty if the family is not a known one.
    pub model: String,
}

/// What a search found in a 1-Wire bus.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct OneWireSearch {
    /// Without any, no response was observed. That does not say why.
    pub devices: Vec<OneWireDevice>,
}

/// What a DS18B20 measured.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize, Type)]
pub struct OneWireTemperature {
    /// The number of the thermometer.
    pub number: String,
    /// Degrees Celsius.
    pub celsius: f64,
    /// Bits that it measures with, from 9 to 12.
    pub resolution_bits: u8,
    /// Whether it is exactly 85 °C, which is also what the thermometer has before its
    /// first measurement.
    pub may_be_initial: bool,
    /// The nine bytes of its answer.
    pub memory: Vec<u8>,
}

/// What `DeclareVoltage` takes for lines with RS-232 levels, whose real voltage is
/// anywhere from 3 V to 15 V with both signs.
pub const RS232_MV: u32 = 12_000;

/// The same for RS-485, whose two wires have no single voltage. It is not a number
/// of millivolts.
pub const RS485_MV: u32 = 485;

/// What to read from a Modbus device.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct ModbusRequest {
    /// From 1 to 247. Over the network, the unit that was confirmed.
    pub device: u8,
    /// 1 for coils, 2 for discrete inputs, 3 for holding registers or 4 for input
    /// registers. The daemon refuses any other.
    pub function: u8,
    /// First address, with the number that travels on the network.
    pub start: u16,
    /// How many addresses.
    pub count: u16,
    /// How long the device may take to answer.
    pub wait_ms: u32,
}

/// A Modbus device of the network that the user confirmed.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct ModbusDevice {
    /// Its identifier, to read, to close it and in the sessions.
    pub bus: String,
    /// Address and port that are used.
    pub address: String,
    /// 255 if it is directly on the network, or the one behind a gateway.
    pub unit: u8,
}

/// What a Modbus device answered. Only one of them has values.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct ModbusData {
    /// Values of the registers, in order.
    pub registers: Vec<u16>,
    /// Values of the coils or inputs, in order.
    pub bits: Vec<bool>,
}

/// How to understand a serial line.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct UartSettings {
    /// Bits per second.
    pub baud: u32,
    /// Bits of each byte.
    pub data_bits: u8,
    /// Whether each byte has one more bit to check it.
    pub parity: UartParity,
    /// Bits between two bytes.
    pub stop_bits: u8,
}

impl UartSettings {
    /// The usual short form, such as `8N1`.
    #[must_use]
    pub fn format(&self) -> String {
        let parity = match self.parity {
            UartParity::None => 'N',
            UartParity::Even => 'E',
            UartParity::Odd => 'O',
        };
        format!("{}{parity}{}", self.data_bits, self.stop_bits)
    }
}

/// The bit that checks each byte.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
#[zbus(signature = "s")]
pub enum UartParity {
    /// There is none.
    None,
    /// The number of ones, with this bit, is even.
    Even,
    /// The number of ones, with this bit, is odd.
    Odd,
}

/// An open serial port.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct UartPort {
    /// What the driver applied, which can differ slightly from the request.
    pub baud: u32,
    /// Whether the driver counts reception errors.
    pub errors_available: bool,
    /// Whether DTR and RTS were deactivated. Otherwise the port has none.
    pub lines_inactive: bool,
}

/// What listening at several speeds suggests.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize, Type)]
pub struct UartDetection {
    /// The speed to try, or 0 if the evidence is not enough.
    pub baud: u32,
    /// Speeds where something arrived, from the most likely.
    pub candidates: Vec<UartCandidate>,
    /// Speeds that the driver does not accept.
    pub refused: Vec<u32>,
}

/// A possible speed of a serial line.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize, Type)]
pub struct UartCandidate {
    /// Bits per second.
    pub baud: u32,
    /// From 0 to 1. It orders the candidates, and is not a probability.
    pub confidence: f64,
    /// Such as `8N1`.
    pub format: String,
    /// What speaks for it, for people.
    pub evidence: Vec<String>,
    /// The first bytes that arrived, without the parity bit if there is one.
    pub sample: Vec<u8>,
}

/// The declared voltage of a circuit against the measured one.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct VoltageCheck {
    /// What the user declared, in millivolts.
    pub declared_mv: u32,
    /// 0 if the bridge cannot measure it.
    pub measured_mv: u32,
    /// What the user must check, or empty.
    pub warning: String,
}

/// A session that was written to the file of the user.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct ExportedSession {
    /// SHA-256 of the whole file, in hexadecimal.
    pub hash: String,
    /// Bytes of the file.
    pub size: u64,
}

/// Summary of a recorded session.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct SessionInfo {
    /// Its identifier, which is also the name of its directory.
    pub id: String,
    /// What the user called it. For an unreadable session, the reason.
    pub name: String,
    /// Whether it is complete.
    pub state: SessionState,
    /// When it started, in RFC 3339.
    pub started: String,
    /// Empty while it is open.
    pub ended: String,
    /// How many operations it has.
    pub operations: u64,
    /// How many losses it has.
    pub losses: u64,
}

/// What the user adds to a session, apart from what was recorded.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct SessionNotes {
    /// Replaces the name in lists. The first one is kept.
    pub name: String,
    /// Any text.
    pub text: String,
    /// When the user changed it for the last time, or empty.
    pub edited: String,
}

/// Everything that a list or the head of a session shows.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct SessionSummary {
    /// What every list has.
    pub info: SessionInfo,
    /// Empty if the user added nothing.
    pub notes: SessionNotes,
    /// Bridges that it used.
    pub bridges: Vec<String>,
    /// Buses that it used.
    pub buses: Vec<String>,
    /// How many writes it has.
    pub writes: u64,
    /// Operations that failed or whose result is unknown.
    pub errors: u64,
    /// 0 while it is open.
    pub duration_s: u64,
    /// Why data is missing, without repeating any reason.
    pub loss_reasons: Vec<String>,
    /// Size of the incomplete lines that a crash left.
    pub discarded_bytes: u64,
    /// Why its records cannot be read, or empty.
    pub problem: String,
}

/// What to look for. An empty field accepts everything.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct SessionFilter {
    /// Part of a name, a note or an identifier.
    pub text: String,
    /// Part of the identifier of a bridge, such as `cp2112`.
    pub bridge: String,
    /// Part of the identifier of a bus, such as `i2c`.
    pub bus: String,
    /// First and last day, such as `2026-12-23`.
    pub from: String,
    /// The last day, which is included.
    pub to: String,
}

/// Which records of a session to read.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
#[zbus(signature = "s")]
pub enum RecordFilter {
    /// Every record.
    #[default]
    All,
    /// Writes with their results.
    Writes,
    /// Failures, unknown results, reception errors and losses.
    Problems,
}

/// Whether a session is complete.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
#[zbus(signature = "s")]
pub enum SessionState {
    /// It is being recorded.
    Open,
    /// It ended well.
    Closed,
    /// The daemon stopped suddenly. Every complete record was kept.
    Interrupted,
    /// It is damaged or comes from a later version.
    Unreadable,
}

/// A change in the connected bridges.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct BridgeChange {
    /// What happened.
    pub kind: ChangeKind,
    /// The bridge, as it is now. If it was disconnected, as it was.
    pub bridge: Bridge,
}

/// What happened to a bridge.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
#[zbus(signature = "s")]
pub enum ChangeKind {
    /// It appeared.
    Connected,
    /// Its list of buses changed.
    Changed,
    /// It is not there any more.
    Disconnected,
}

/// Which clock gives the time of what arrives.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
#[zbus(signature = "s")]
pub enum TimeSource {
    /// The adapter measures the intervals, and the computer gives the date.
    Adapter,
    /// The computer, when the kernel received it.
    System,
}

/// A CAN interface in listen-only mode.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct CanPort {
    /// Name of the kernel, such as `can0`. The recording uses it.
    pub interface: String,
    /// Bits per second that the adapter uses.
    pub bitrate: u32,
    /// Which clock gives the time of its frames.
    pub time_source: TimeSource,
    /// What the user must know, the first time in each session.
    pub reminder: String,
}

/// What was received on a CAN bus since the capture started.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct CanStatistics {
    /// Without counting the reports of errors.
    pub frames: u64,
    /// Reports of errors.
    pub errors: u64,
    /// Frames that the kernel discarded.
    pub lost: u64,
    /// Frames of identifiers that did not fit in `ids`.
    pub unlisted: u64,
    /// Which clock gives the time.
    pub time_source: TimeSource,
    /// Activity of each identifier.
    pub ids: Vec<CanActivity>,
}

/// Activity of one identifier.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct CanActivity {
    /// The identifier.
    pub id: u32,
    /// Whether the identifier has 29 bits.
    pub extended: bool,
    /// Frames that were received.
    pub count: u64,
    /// Average, or 0 with a single frame.
    pub period_us: u64,
    /// Time since the last frame.
    pub age_us: u64,
    /// Whether the last frame was a remote request.
    pub remote: bool,
    /// Data of the last frame.
    pub data: Vec<u8>,
}

/// A feature flag and its effective state.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct FlagStatus {
    /// Its name in the configuration.
    pub name: String,
    /// Whether it is on.
    pub state: FlagState,
}

/// Effective state of a flag. Configuration cannot enable absent code.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
#[zbus(signature = "s")]
pub enum FlagState {
    /// It is on.
    On,
    /// It is in the program, but disabled.
    Off,
    /// It is not in this program.
    NotCompiled,
}

impl FlagState {
    /// Name used by the API and the sessions.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::On => "on",
            Self::Off => "off",
            Self::NotCompiled => "not_compiled",
        }
    }
}

#[cfg(test)]
mod tests {
    use zbus::Message;

    use super::*;

    fn sample() -> Capabilities {
        Capabilities {
            api_version: Version { major: 1, minor: 2 },
            program_version: "0.1.0".into(),
            bridges: vec![Bridge {
                id: "cp2112-usb1-3".into(),
                model: "CP2112".into(),
                usb_id: "10c4:ea90".into(),
                serial: String::new(),
                port: "1-3".into(),
                buses: vec![Bus {
                    id: "cp2112-usb1-3/i2c".into(),
                    protocol: "i2c".into(),
                    node: "i2c-8".into(),
                }],
                limits: vec![Limit {
                    name: "i2c clock".into(),
                    value: "100 kHz, fixed".into(),
                    source: LimitSource::Driver,
                }],
            }],
            status: vec![BusStatus {
                bus: "cp2112-usb1-3/i2c".into(),
                state: BusState::InUse,
                client: "glossa (PID 7)".into(),
                voltage_mv: 3300,
            }],
            power_warnings: vec![PowerWarning {
                number: 1,
                time: "2026-12-24T10:00:00.000000-03:00".into(),
                port: "1-3".into(),
                events: 1,
                bridges: vec!["cp2112-usb1-3".into()],
            }],
            flags: vec![FlagStatus {
                name: "ch347".into(),
                state: FlagState::NotCompiled,
            }],
        }
    }

    #[test]
    fn capabilities_survive_dbus() {
        let message = Message::method_call("/", "Test")
            .build(&sample())
            .expect("the message builds");
        let decoded: Capabilities = message.body().deserialize().expect("the body decodes");
        assert_eq!(decoded, sample());
    }

    #[test]
    fn capabilities_have_a_stable_json_form() {
        let json = serde_json::to_value(sample()).expect("it serializes");
        assert_eq!(
            json,
            serde_json::json!({
                "api_version": { "major": 1, "minor": 2 },
                "program_version": "0.1.0",
                "bridges": [{
                    "id": "cp2112-usb1-3",
                    "model": "CP2112",
                    "usb_id": "10c4:ea90",
                    "serial": "",
                    "port": "1-3",
                    "buses": [{ "id": "cp2112-usb1-3/i2c", "protocol": "i2c", "node": "i2c-8" }],
                    "limits": [
                        { "name": "i2c clock", "value": "100 kHz, fixed", "source": "driver" }
                    ],
                }],
                "status": [{
                    "bus": "cp2112-usb1-3/i2c",
                    "state": "in_use",
                    "client": "glossa (PID 7)",
                    "voltage_mv": 3300,
                }],
                "flags": [{ "name": "ch347", "state": "not_compiled" }],
                "power_warnings": [{
                    "number": 1,
                    "time": "2026-12-24T10:00:00.000000-03:00",
                    "port": "1-3",
                    "events": 1,
                    "bridges": ["cp2112-usb1-3"],
                }],
            })
        );
    }

    #[test]
    fn only_the_major_version_decides_compatibility() {
        let client = Version { major: 1, minor: 2 };
        assert!(client.is_compatible_with(Version { major: 1, minor: 0 }));
        assert!(client.is_compatible_with(Version { major: 1, minor: 9 }));
        assert!(!client.is_compatible_with(Version { major: 2, minor: 2 }));
        assert!(!client.is_compatible_with(Version { major: 0, minor: 2 }));
    }
}
