// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Types sent over D-Bus.

use std::fmt;

use serde::{Deserialize, Serialize};
use zbus::Type;

/// Semantic version of the API.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct Version {
    pub major: u16,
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
    pub api_version: Version,
    pub program_version: String,
    pub bridges: Vec<Bridge>,
    /// State of every bus of those bridges.
    pub status: Vec<BusStatus>,
    pub flags: Vec<FlagStatus>,
    /// The last ones since the daemon started, from the oldest.
    pub power_warnings: Vec<PowerWarning>,
}

/// The kernel reported overcurrent in a USB port.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct PowerWarning {
    /// Grows with each warning.
    pub number: u32,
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
    pub protocol: String,
    /// Kernel name, which can change after reconnecting.
    pub node: String,
}

/// A connected USB bridge.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct Bridge {
    pub id: String,
    pub model: String,
    /// USB vendor and product, such as `04d8:00dd`.
    pub usb_id: String,
    /// Empty if the bridge has none.
    pub serial: String,
    /// USB port, such as `1-2`.
    pub port: String,
    pub buses: Vec<Bus>,
    pub limits: Vec<Limit>,
}

/// Something a bridge can or cannot do, and how we know.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct Limit {
    pub name: String,
    pub value: String,
    pub source: LimitSource,
}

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
    pub bus: String,
    pub state: BusState,
    /// Program that has the bus, such as `interpres-cli (PID 1234)`, or empty.
    pub client: String,
    /// Voltage of the circuit that this program declared, or 0.
    pub voltage_mv: u32,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
#[zbus(signature = "s")]
pub enum BusState {
    Free,
    InUse,
    /// An operation that timed out is still blocked in the kernel.
    Degraded,
}

/// What a scan of an I2C bus found. An address that is in no list did not answer.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct I2cScan {
    pub present: Vec<u8>,
    /// A kernel driver uses them, so they were not probed.
    pub used_by_kernel: Vec<u8>,
    pub failed: Vec<I2cProbeFailure>,
    /// The scan ended before reaching them.
    pub untested: Vec<u8>,
    /// Probed by reading a byte. The rest received a quick write.
    pub probed_by_reading: Vec<u8>,
    /// What the user must know to understand the result.
    pub notes: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct I2cProbeFailure {
    pub address: u8,
    /// The kernel's error number, or 0.
    pub errno: i32,
    pub message: String,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct I2cReadRequest {
    pub address: u8,
    pub register: u16,
    /// Size of the register's number: 1, 2, or 0 to read without choosing one.
    pub register_bytes: u8,
    pub length: u32,
    /// Required clock, or 0 for the bridge's own.
    pub clock_hz: u32,
}

/// Messages for one device, sent without releasing the bus in between.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct I2cTransferRequest {
    pub address: u8,
    pub messages: Vec<I2cMessage>,
    /// Required clock, or 0 for the bridge's own.
    pub clock_hz: u32,
    /// The user accepts that the device may be a memory.
    pub memory_confirmed: bool,
}

/// Either bytes to write or a number of bytes to read.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct I2cMessage {
    pub data: Vec<u8>,
    pub read_length: u32,
}

impl I2cMessage {
    #[must_use]
    pub fn write(data: impl Into<Vec<u8>>) -> Self {
        Self {
            data: data.into(),
            read_length: 0,
        }
    }

    #[must_use]
    pub fn read(length: u32) -> Self {
        Self {
            data: Vec::new(),
            read_length: length,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct I2cData {
    pub data: Vec<u8>,
    pub method: I2cMethod,
}

/// Which of the kernel's interfaces was used.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
#[zbus(signature = "s")]
pub enum I2cMethod {
    Raw,
    Smbus,
}

/// Bytes to send over SPI. The same number of bytes is received meanwhile.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct SpiTransferRequest {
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
    Unknown,
}

/// The parameters that a memory has about itself.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
#[zbus(signature = "s")]
pub enum SfdpState {
    Found,
    Missing,
    /// It has something that is not valid.
    Damaged,
}

/// What to copy of a flash memory.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct FlashDumpRequest {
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
    pub model: String,
    pub channels: Vec<String>,
    /// Samples per second that it can take, or empty if it can take any in a range.
    pub rates_hz: Vec<u64>,
    pub lowest_hz: u64,
    pub highest_hz: u64,
    /// Between two rates of the range, or 0 with a list.
    pub step_hz: u64,
    /// The program that uses it, with its version.
    pub program: String,
}

/// Whether a radio of this computer can be used. Interpres never turns it on.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
#[zbus(signature = "s")]
pub enum RadioState {
    On,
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
    pub interface: String,
    pub address: String,
    pub tunnel: bool,
}

/// Whether other computers can look at this one.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct SharingState {
    pub active: bool,
    /// Address and port where it listens, or empty.
    pub address: String,
    pub interface: String,
    /// Whether the interface is a tunnel, which can lead to any other network.
    pub tunnel: bool,
    /// The only session that is shown, or empty for the ones that are active meanwhile.
    pub session: String,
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
    pub age_known: bool,
    /// Measured by the driver. It means nothing without `signal_known`.
    pub signal_dbm: i16,
    pub signal_age_ms: u32,
    pub signal_known: bool,
    pub connected: bool,
}

/// A `WiFi` interface of this computer.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct WifiStatus {
    /// Its identifier in the sessions, such as `wifi-wlan0/wifi`, or empty.
    pub bus: String,
    /// Such as `wlan0`, or empty if there is none.
    pub interface: String,
    pub state: RadioState,
    /// What to do to use it, or empty if it is on.
    pub action: String,
    pub connected: bool,
    /// The access point in use, if there is one.
    pub network: WifiNetwork,
    pub bitrate_kbps: u32,
}

/// The networks that an interface knows, from the strongest.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct WifiScan {
    pub interface: String,
    /// Whether there was a new scan. If not, look at the age of each network.
    pub fresh: bool,
    /// Why there was not, or empty.
    pub note: String,
    pub networks: Vec<WifiNetwork>,
}

/// The Bluetooth radio of this computer.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct BleRadio {
    /// Its identifier in the sessions, such as `bluetooth-hci0/ble`, or empty.
    pub bus: String,
    pub state: RadioState,
    /// What to do to use it, or empty if it is on.
    pub action: String,
    /// Whether it is scanning because a client of Interpres asked for it.
    pub scanning: bool,
}

/// A device that was heard, or that is connected.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct BleDevice {
    pub address: String,
    /// `public` or `random`. A random one can change, so two addresses may be the
    /// same device.
    pub address_type: String,
    /// Empty if the device does not publish it.
    pub name: String,
    /// The last signal in dBm. It means nothing without `rssi_known`.
    pub rssi_dbm: i16,
    pub rssi_known: bool,
    /// UUIDs that it announces.
    pub services: Vec<String>,
    /// When it was heard for the last time, or empty if this scan did not hear it.
    pub last_seen: String,
    pub connected: bool,
}

/// What a scan has heard until now.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct BleScan {
    pub radio: BleRadio,
    /// In the order in which they were heard for the first time.
    pub devices: Vec<BleDevice>,
}

/// How far a capture of Bluetooth traffic is.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct BleTrafficProgress {
    /// Whether every packet since now is accounted for.
    pub active: bool,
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
    pub progress: BleTrafficProgress,
}

/// A capture of the traffic of one BLE device that ended.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct BleTraffic {
    pub session: String,
    /// Its name in the session, or empty if nothing was saved.
    pub file: String,
    pub device: String,
    /// The same totals, at the end.
    pub progress: BleTrafficProgress,
    pub sha256: String,
    /// Whether the device was connected before. The number of that connection is not
    /// known, so its packets are among the ones that nobody can tell.
    pub was_connected: bool,
    /// Why it ended: `stopped`, `time`, `size` or `failed`.
    pub end: String,
    /// What failed, or empty.
    pub problem: String,
    pub action: String,
}

/// A service of a connected device.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct BleService {
    pub handle: u16,
    pub uuid: String,
    /// Empty if it is not a standard one.
    pub name: String,
    pub characteristics: Vec<BleCharacteristic>,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct BleCharacteristic {
    /// Identifies it in its device, since a UUID can be repeated.
    pub handle: u16,
    pub uuid: String,
    /// Empty if it is not a standard one.
    pub name: String,
    /// What the device permits, such as `read`, `notify` or `write`. Interpres never
    /// writes.
    pub operations: Vec<String>,
}

impl BleCharacteristic {
    #[must_use]
    pub fn can_read(&self) -> bool {
        self.permits(&["read"])
    }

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
    pub samples: u64,
}

/// How far a capture is, in samples.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct LogicProgress {
    pub requested: u64,
    pub captured: u64,
}

/// A capture of a logic analyzer, complete or not.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct LogicCapture {
    pub session: String,
    /// Its name in the session, or empty if there are no samples.
    pub file: String,
    pub rate_hz: u64,
    pub channels: Vec<String>,
    pub requested: u64,
    /// Samples in the file.
    pub samples: u64,
    pub sha256: String,
    /// Why it ended early, or empty.
    pub problem: String,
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
    pub capacity: u64,
    pub read: u64,
    /// Read again and compared.
    pub compared: u64,
}

/// A copy of a flash memory, complete or not.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct FlashDump {
    pub session: String,
    /// Its name in the session.
    pub file: String,
    pub identity: FlashIdentity,
    /// In bytes. It can come from the user.
    pub capacity: u64,
    pub capacity_source: CapacitySource,
    /// Bytes in the file. If they are fewer than the capacity, the copy is partial.
    pub valid_bytes: u64,
    /// SHA-256 of the file, in hexadecimal.
    pub sha256: String,
    pub comparison: FlashComparison,
    /// Address of the first difference between both readings, if there was one.
    pub first_difference: u64,
    pub different_bytes: u64,
    /// Why it ended early. Empty if it did not.
    pub problem: String,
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
    Identical,
    /// The copy is unreliable.
    Different,
    /// The second reading was not done, or did not end.
    NotDone,
}

/// A line of a GPIO chip.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct GpioLine {
    pub line: u32,
    /// Name given by the driver, or empty.
    pub name: String,
    pub direction: GpioDirection,
    /// Program or driver that uses it, or empty.
    pub used_by: String,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
#[zbus(signature = "s")]
pub enum GpioDirection {
    Input,
    Output,
}

/// An analog reading and where its volts come from.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize, Type)]
pub struct AdcReading {
    pub channel: u32,
    pub raw: u32,
    pub max_raw: u32,
    /// Without a scale, `scale_mv` and `millivolts` mean nothing.
    pub scale_known: bool,
    pub scale_mv: f64,
    pub millivolts: f64,
    pub reference: String,
    pub saturated: bool,
    /// What the user must know to understand the reading.
    pub notes: Vec<String>,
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
    /// From 1 to 247.
    pub device: u8,
    /// 1 for coils, 2 for discrete inputs, 3 for holding registers or 4 for input
    /// registers. The daemon refuses any other.
    pub function: u8,
    /// First address, with the number that travels on the network.
    pub start: u16,
    pub count: u16,
    /// How long the device may take to answer.
    pub wait_ms: u32,
}

/// What a Modbus device answered. Only one of them has values.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct ModbusData {
    pub registers: Vec<u16>,
    pub bits: Vec<bool>,
}

/// How to understand a serial line.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct UartSettings {
    pub baud: u32,
    pub data_bits: u8,
    pub parity: UartParity,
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

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
#[zbus(signature = "s")]
pub enum UartParity {
    None,
    Even,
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
    pub baud: u32,
    /// From 0 to 1. It orders the candidates, and is not a probability.
    pub confidence: f64,
    /// Such as `8N1`.
    pub format: String,
    pub evidence: Vec<String>,
    /// The first bytes that arrived, without the parity bit if there is one.
    pub sample: Vec<u8>,
}

/// The declared voltage of a circuit against the measured one.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct VoltageCheck {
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
    pub size: u64,
}

/// Summary of a recorded session.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct SessionInfo {
    pub id: String,
    /// What the user called it. For an unreadable session, the reason.
    pub name: String,
    pub state: SessionState,
    pub started: String,
    /// Empty while it is open.
    pub ended: String,
    pub operations: u64,
    pub losses: u64,
}

/// What the user adds to a session, apart from what was recorded.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct SessionNotes {
    /// Replaces the name in lists. The first one is kept.
    pub name: String,
    pub text: String,
    pub edited: String,
}

/// Everything that a list or the head of a session shows.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct SessionSummary {
    pub info: SessionInfo,
    /// Empty if the user added nothing.
    pub notes: SessionNotes,
    pub bridges: Vec<String>,
    pub buses: Vec<String>,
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
    pub to: String,
}

/// Which records of a session to read.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
#[zbus(signature = "s")]
pub enum RecordFilter {
    #[default]
    All,
    /// Writes with their results.
    Writes,
    /// Failures, unknown results, reception errors and losses.
    Problems,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
#[zbus(signature = "s")]
pub enum SessionState {
    Open,
    Closed,
    /// The daemon stopped suddenly. Every complete record was kept.
    Interrupted,
    /// It is damaged or comes from a later version.
    Unreadable,
}

/// A change in the connected bridges.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct BridgeChange {
    pub kind: ChangeKind,
    pub bridge: Bridge,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
#[zbus(signature = "s")]
pub enum ChangeKind {
    Connected,
    /// Its list of buses changed.
    Changed,
    Disconnected,
}

/// Which clock gives the time of what arrives.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
#[zbus(signature = "s")]
pub enum TimeSource {
    /// The adapter measures the intervals, and the computer gives the date.
    Adapter,
    System,
}

/// A CAN interface in listen-only mode.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct CanPort {
    /// Name of the kernel, such as `can0`. The recording uses it.
    pub interface: String,
    /// Bits per second that the adapter uses.
    pub bitrate: u32,
    pub time_source: TimeSource,
    /// What the user must know, the first time in each session.
    pub reminder: String,
}

/// What was received on a CAN bus since the capture started.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct CanStatistics {
    /// Without counting the reports of errors.
    pub frames: u64,
    pub errors: u64,
    /// Frames that the kernel discarded.
    pub lost: u64,
    /// Frames of identifiers that did not fit in `ids`.
    pub unlisted: u64,
    pub time_source: TimeSource,
    pub ids: Vec<CanActivity>,
}

/// Activity of one identifier.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
pub struct CanActivity {
    pub id: u32,
    /// Whether the identifier has 29 bits.
    pub extended: bool,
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
    pub name: String,
    pub state: FlagState,
}

/// Effective state of a flag. Configuration cannot enable absent code.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
#[zbus(signature = "s")]
pub enum FlagState {
    On,
    Off,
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
