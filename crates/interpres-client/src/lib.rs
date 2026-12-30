// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Types, version and D-Bus client of the Interpres daemon, for any program.
//!
//! A program that only needs the types can ignore [`Client`]. No bus is opened here:
//! the daemon does everything, and decides what is allowed.
//!
//! ```no_run
//! use interpres_client::{ApiError, Client, I2cReadRequest};
//!
//! #[tokio::main(flavor = "current_thread")]
//! async fn main() -> Result<(), ApiError> {
//!     let client = Client::connect().await?;
//!     for bridge in client.bridges().await? {
//!         println!("{}: {}", bridge.id, bridge.model);
//!     }
//!     let bus = "mcp2221-0001/i2c";
//!     client.acquire(bus).await?;
//!     let request = I2cReadRequest {
//!         address: 0x76,
//!         register: 0xd0,
//!         register_bytes: 1,
//!         length: 1,
//!         clock_hz: 0,
//!     };
//!     println!("{:02x?}", client.i2c_read(bus, request).await?.data);
//!     client.release(bus).await
//! }
//! ```

#![warn(missing_docs)]

/// Its example is a test too.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct Readme;

mod client;
mod error;
#[cfg(feature = "remote")]
mod follow;
mod lookup;
mod remote;
mod stream;
mod types;

pub use client::{Client, SharingWatch, StateWatch, Watch};
pub use error::{ApiError, ErrorCode};
#[cfg(feature = "remote")]
pub use follow::{Gap, Remote, RemoteLink, RemoteStatus};
pub use lookup::lookup;
pub use remote::{
    Invitation, REMOTE_ENDED, REMOTE_PORT, REMOTE_VERSION, RecordsRequest, RemoteCapture,
    RemoteState, SubscribeRequest, Subscribed, rpc,
};
pub use stream::{
    EdgeEvent, EdgeRecord, LiveStream, LoraMessage, LoraReading, Losses, MAX_DATA, MAX_PACKET,
    NetworkEvent, NetworkRecord, RadioMessage, ReceptionErrors, STREAM_VERSION, SensorReading,
    SpectrumPart, SpectrumSweep, StreamKind, StreamRecord, decode_packet,
};
pub use types::{
    AdcReading, BleCharacteristic, BleDevice, BleRadio, BleScan, BleService, BleTraffic,
    BleTrafficProgress, BleTrafficState, Bridge, BridgeChange, Bus, BusState, BusStatus,
    CanActivity, CanPort, CanStatistics, Capabilities, CapacitySource, ChangeKind, EdgesStarted,
    ExportedSession, FlagState, FlagStatus, FlashComparison, FlashDump, FlashDumpRequest,
    FlashIdentity, FlashProgress, FlashSettings, GpioDirection, GpioEdge, GpioLine, I2cData,
    I2cMessage, I2cMethod, I2cProbeFailure, I2cReadRequest, I2cScan, I2cTransferRequest, IrCode,
    IrDevice, Limit, LimitSource, LogicCapture, LogicCaptureRequest, LogicDevice, LogicLevel,
    LogicProgress, LoraBoard, LoraCapture, LoraRequest, LoraStarted, LoraSummary, LoraTransmission,
    ModbusData, ModbusDevice, ModbusRequest, NetworkPort, ONLY_OUTPUTS, OneWireDevice,
    OneWireSearch, OneWireStatus, OneWireTemperature, PowerWarning, PwmChannel, PwmSignal,
    RS232_MV, RS485_MV, RadioReceiver, RadioState, RecordFilter, SensorKey, SensorSummary,
    SensorValue, SensorsCapture, SensorsRequest, SensorsStarted, SessionFilter, SessionInfo,
    SessionNotes, SessionState, SessionSummary, SfdpState, SharingGuest, SharingPlace,
    SharingState, SpectrumCapture, SpectrumPeak, SpectrumRequest, SpectrumStarted, SpiData,
    SpiTransferRequest, TimeSource, UartCandidate, UartDetection, UartParity, UartPort,
    UartSettings, Version, VoltageCheck, WifiNetwork, WifiScan, WifiStatus,
};

/// D-Bus name of the daemon.
///
/// Provisional until the project has a domain. The `zbus` macros and the files
/// in `packaging/` need their own copy, and the `names_agree` test fails if any
/// of them differs.
pub const BUS_NAME: &str = "eco.interpres";
/// Path of the daemon's main object.
pub const OBJECT_PATH: &str = "/eco/interpres";
/// Path of the object of the Bluetooth radio, which exists even without a radio.
pub const BLE_PATH: &str = "/eco/interpres/Ble";
/// Path of the object of the `WiFi` interfaces, which exists even without one.
pub const WIFI_PATH: &str = "/eco/interpres/Wifi";
/// Path of the object that opens network ports and connections.
pub const NETWORK_PATH: &str = "/eco/interpres/Network";
/// Path of the object that shows this computer to others, only to look.
pub const SHARING_PATH: &str = "/eco/interpres/Sharing";
/// Path of the object of a bus. D-Bus only accepts letters, digits and `_`, so the
/// rest is written as `_` and its hexadecimal code.
#[must_use]
pub fn bus_path(bus: &str) -> String {
    use std::fmt::Write as _;

    let mut path = format!("{OBJECT_PATH}/Bus/");
    if bus.is_empty() {
        path.push('_');
    }
    for byte in bus.bytes() {
        if byte.is_ascii_alphanumeric() {
            path.push(byte.into());
        } else {
            // Writing to a `String` cannot fail.
            let _ = write!(path, "_{byte:02x}");
        }
    }
    path
}

/// Interface with the daemon's version and capabilities.
pub const DAEMON_INTERFACE: &str = "eco.interpres.Daemon";

/// Version of this API, independent from the program version.
///
/// From the first release, the major part changes when existing clients would stop
/// working, which includes any change to the fields of a type sent over D-Bus.
pub const API_VERSION: Version = Version { major: 1, minor: 0 };

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_bus_has_its_own_valid_path() {
        assert_eq!(
            bus_path("mcp2221-0001/i2c"),
            "/eco/interpres/Bus/mcp2221_2d0001_2fi2c"
        );
        assert_ne!(bus_path("a-b"), bus_path("a_b"));
        for bus in ["", "a_b", "ñ/ /..", "ftdi-usb1-2.4/uart0"] {
            assert!(zbus::ObjectPath::try_from(bus_path(bus)).is_ok());
        }
    }
}
