// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The window with the installed daemon, in the test VM. `tests/vm/cases/3-hotplug`
//! connects and disconnects the bridge each time that this says what it sees.

use crate::{Case, ENGLISH, stage::User};

/// They only exist in the VM, where something else moves the equipment.
pub const CASES: &[Case] = &[("vm_bridge_comes_and_goes", ENGLISH, hotplug)];

const TURNS: u32 = 20;

fn hotplug() {
    let user = User::of_the_system(360);
    user.expect("No equipment connected");
    println!("ready");
    for turn in 1..=TURNS {
        user.expect("MCP2221");
        println!("connected {turn}");
        user.expect("No equipment connected");
        assert!(!user.sees("MCP2221"));
        println!("disconnected {turn}");
    }
}
