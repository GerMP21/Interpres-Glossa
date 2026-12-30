// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: GPL-3.0-only

//! Reads what a Meshtastic board says through its serial port, and gives only what
//! other programs may know: the state of the board and what the nodes measure.
//!
//! It cannot ask the board to transmit. See [`orders`].

pub mod board;
pub mod frames;
pub mod messages;
pub mod orders;
pub mod wire;
