// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Prints the udev rules for `packaging/udev/70-interpres.rules`.

fn main() {
    print!("{}", interpres::bridges::udev_rules());
}
