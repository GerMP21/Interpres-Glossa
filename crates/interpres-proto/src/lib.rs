// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: GPL-3.0-or-later

//! Protocol parsers and decoders. This crate performs no I/O.

pub mod can;
pub mod commands;
pub mod isobus;
pub mod j1939;
pub mod modbus;
pub mod profiles;
pub mod script;
pub mod speed;
pub mod syntax;
