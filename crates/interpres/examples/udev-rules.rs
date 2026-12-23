// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: GPL-3.0-or-later

//! Prints the udev rules for `packaging/udev/70-interpres.rules`.

fn main() {
    print!("{}", interpres::bridges::udev_rules());
}
