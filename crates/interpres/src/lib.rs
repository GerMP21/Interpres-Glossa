// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: GPL-3.0-or-later

//! Everything the daemon does. The program only handles arguments and signals.

#[cfg(all(feature = "sim", not(debug_assertions)))]
compile_error!("simulated devices must never be part of a release build");

pub mod access;
pub mod adc;
pub mod authorization;
pub mod bridges;
#[cfg(feature = "can-listen")]
pub mod can;
pub mod devices;
pub mod discovery;
pub mod equipment;
pub mod failures;
pub mod flags;
pub mod flash;
pub mod gpio;
pub mod hardware;
pub mod i2c;
pub mod jobs;
pub mod live;
#[cfg(feature = "logic-analyzer")]
pub mod logic;
#[cfg(feature = "modbus")]
pub mod modbus;
pub mod operations;
pub mod power;
pub mod service;
pub mod sessions;
#[cfg(any(test, feature = "sim"))]
pub mod sim;
pub mod spi;
pub mod uart;
pub mod worker;
