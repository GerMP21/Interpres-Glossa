// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What a session says about the computer and the bridges.

use std::{collections::BTreeMap, fs, path::Path};

use interpres_client::Bridge;
use interpres_common::session::{Computer, Equipment, UsedBridge};
use serde_json::json;

use crate::{bridges::Protocol, devices::Node, discovery::Registry};

/// The computer, without its name, which is often that of its owner.
#[must_use]
pub fn computer(sysfs: &Path) -> Computer {
    let system = rustix::system::uname();
    let text = |value: &std::ffi::CStr| Some(value.to_string_lossy().into_owned());
    Computer {
        model: model(sysfs),
        kernel: text(system.release()),
        architecture: text(system.machine()),
    }
}

/// From the firmware of a PC, or from the device tree of a phone.
fn model(sysfs: &Path) -> Option<String> {
    let read = |name: &str| {
        let text = fs::read_to_string(sysfs.join(name)).ok()?;
        let text = text.trim_matches(['\0', '\n', ' ']).to_owned();
        (!text.is_empty()).then_some(text)
    };
    let parts = ["sys_vendor", "product_name"].map(|name| read(&format!("class/dmi/id/{name}")));
    let parts: Vec<_> = parts.into_iter().flatten().collect();
    if parts.is_empty() {
        return read("firmware/devicetree/base/model");
    }
    Some(parts.join(" "))
}

/// What is known about some bridges before anybody uses them.
#[must_use]
pub fn describe(connected: &[Bridge], registry: &Registry) -> Equipment {
    let mut equipment = Equipment::default();
    for bridge in connected {
        let (vendor, product) = bridge.usb_id.split_once(':').unwrap_or_default();
        let known = |text: &str| (!text.is_empty()).then(|| text.to_owned());
        let used = UsedBridge {
            id: bridge.id.clone(),
            model: Some(bridge.model.clone()),
            vendor: known(vendor),
            product: known(product),
            // Empty if it has none, which is not the same as unknown.
            serial: Some(bridge.serial.clone()),
        };
        equipment.bridges.insert(bridge.id.clone(), used);
        for bus in &bridge.buses {
            // Nothing if the bus has no clock, or the kernel does not say it.
            let node = registry.node(&bus.id);
            let node = node.filter(|node| node.protocol() == Protocol::I2c);
            if let Some(clock) = node.and_then(Node::i2c_clock) {
                let settings = BTreeMap::from([("clock_hz".into(), json!(clock))]);
                equipment.settings.insert(bus.id.clone(), settings);
            }
        }
    }
    equipment
}

#[cfg(test)]
mod tests {
    use interpres_testing::Sysfs;

    use super::*;

    #[test]
    fn the_model_comes_from_the_firmware_or_the_device_tree() {
        let sysfs = Sysfs::new();
        assert_eq!(computer(sysfs.path()).model, None);
        sysfs.write("firmware/devicetree/base", "model", "OnePlus 6\0");
        let model = || computer(sysfs.path()).model;
        assert_eq!(model().as_deref(), Some("OnePlus 6"));
        sysfs.write("class/dmi/id", "sys_vendor", "LENOVO\n");
        sysfs.write("class/dmi/id", "product_name", "20L6\n");
        assert_eq!(model().as_deref(), Some("LENOVO 20L6"));
    }

    #[test]
    fn a_bridge_without_a_serial_number_says_so() {
        let sysfs = Sysfs::new();
        sysfs.plug_cp2112("1-3", None, 8);
        let mut registry = Registry::new(sysfs.path());
        registry.refresh();
        let equipment = describe(&registry.bridges(), &registry);
        let bridge = &equipment.bridges["cp2112-usb1-3"];
        assert_eq!(bridge.serial.as_deref(), Some(""));
        assert_eq!(bridge.vendor.as_deref(), Some("10c4"));
        let settings = &equipment.settings["cp2112-usb1-3/i2c"];
        assert_eq!(settings["clock_hz"], 100_000);
    }

    #[test]
    fn only_a_clock_that_the_kernel_says_is_described() {
        let sysfs = Sysfs::new();
        sysfs.plug_board("1-2", "0014", Some("simboard-i2c"), 7);
        let mut registry = Registry::new(sysfs.path());
        registry.refresh();
        let bus = "simboard-usb1-2/i2c";
        let settings = || describe(&registry.bridges(), &registry).settings;
        assert!(!settings().contains_key(bus));
        let node = registry.node(bus).expect("it is connected");
        let adapter = node.sysfs().ancestors().nth(2).expect("it has an adapter");
        fs::write(adapter.join("bus_frequency"), "400000\n").expect("it is written");
        assert_eq!(settings()[bus]["clock_hz"], 400_000);
    }
}
