// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Everything the daemon does. The program only handles arguments and signals.

#[cfg(all(feature = "sim", not(debug_assertions)))]
compile_error!("simulated devices must never be part of a release build");

pub mod access;
pub mod adc;
pub mod authorization;
#[cfg(feature = "ble")]
pub mod ble;
pub mod bridges;
#[cfg(feature = "can-listen")]
pub mod can;
pub mod devices;
pub mod discovery;
pub mod edges;
pub mod equipment;
pub mod failures;
pub mod flags;
pub mod flash;
pub mod gpio;
pub mod hardware;
pub mod i2c;
#[cfg(feature = "infrared")]
pub mod infrared;
pub mod jobs;
pub mod live;
#[cfg(feature = "logic-analyzer")]
pub mod logic;
#[cfg(feature = "lora-sensors")]
pub mod lora;
mod losses;
#[cfg(feature = "modbus")]
pub mod modbus;
#[cfg(feature = "modbus")]
pub mod modbus_tcp;
pub mod network;
pub mod onewire;
pub mod operations;
pub mod power;
#[cfg(any(feature = "logic-analyzer", feature = "radio-spectrum"))]
mod program;
mod properties;
pub mod pwm;
#[cfg(feature = "radio-spectrum")]
pub mod radio;
#[cfg(feature = "net-api")]
pub mod remote;
pub mod service;
pub mod sessions;
#[cfg(any(test, feature = "sim"))]
pub mod sim;
pub mod spi;
#[cfg(feature = "ble-capture")]
pub mod traffic;
pub mod uart;
pub mod wifi;
pub mod worker;
