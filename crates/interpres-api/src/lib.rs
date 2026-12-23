// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: GPL-3.0-or-later

//! API types, version and client library shared by every Interpres client.

mod client;
mod error;
mod stream;
mod types;

pub use client::{Client, Watch};
pub use error::{ApiError, ErrorCode};
pub use stream::{
    LiveStream, Losses, MAX_DATA, MAX_PACKET, ReceptionErrors, STREAM_VERSION, StreamKind,
    StreamRecord, decode_packet,
};
pub use types::{
    AdcReading, Bridge, BridgeChange, Bus, BusState, BusStatus, CanActivity, CanPort,
    CanStatistics, Capabilities, ChangeKind, ExportedSession, FlagState, FlagStatus, GpioDirection,
    GpioLine, I2cData, I2cMessage, I2cMethod, I2cProbeFailure, I2cReadRequest, I2cScan,
    I2cTransferRequest, Limit, LimitSource, ModbusData, ModbusRequest, RS232_MV, RS485_MV,
    SessionInfo, SessionState, TimeSource, UartCandidate, UartDetection, UartParity, UartPort,
    UartSettings, Version, VoltageCheck,
};

/// D-Bus name of the daemon.
///
/// Provisional until the project has a domain. The `zbus` macros and the files
/// in `packaging/` need their own copy, and the `names_agree` test fails if any
/// of them differs.
pub const BUS_NAME: &str = "eco.interpres";
/// Path of the daemon's main object.
pub const OBJECT_PATH: &str = "/eco/interpres";
/// Interface with the daemon's version and capabilities.
pub const DAEMON_INTERFACE: &str = "eco.interpres.Daemon";

/// Version of this API, independent from the program version.
///
/// From the first release, the major part changes when existing clients would stop
/// working, which includes any change to the fields of a type sent over D-Bus.
pub const API_VERSION: Version = Version { major: 1, minor: 0 };
