// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Second barrier, after file permissions: a node is accepted only if it hangs
//! from a known USB bridge.

use std::{
    fmt,
    fs::{self, File, OpenOptions},
    io,
    os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
};

use rustix::fs::{OFlags, major, minor};

use crate::{
    bridges::{self, Analyzer, Bridge, I2cClock, Protocol},
    onewire,
};

/// Why a node cannot be used.
#[derive(Debug, Eq, PartialEq)]
pub enum Refusal {
    /// It does not hang from a USB device, so it belongs to the computer.
    Internal,
    /// Its USB device is not in the bridge table.
    UnknownBridge { vendor: u16, product: u16 },
    /// The bridge is known, but not for this protocol.
    UnexpectedProtocol(&'static str),
    /// The kernel has another driver, or none, whose facts are not the known ones.
    OtherDriver(&'static str),
    /// The kernel only offers it through files, and there nobody ends what a program starts.
    NoNode,
    /// Its information could not be read. It may have been disconnected.
    Unreadable(String),
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Internal => write!(f, "it is an internal bus of this computer"),
            Self::UnknownBridge { vendor, product } => {
                write!(
                    f,
                    "the USB device {vendor:04x}:{product:04x} is not supported"
                )
            }
            Self::UnexpectedProtocol(name) => write!(f, "{name} should not offer this bus"),
            Self::OtherDriver(driver) => write!(f, "it needs the kernel driver {driver}"),
            Self::NoNode => write!(f, "the kernel gives no device node for it"),
            Self::Unreadable(error) => write!(f, "its information could not be read: {error}"),
        }
    }
}

/// A node that passed the check. There is no other way to obtain one, so code
/// that needs a `Node` cannot reach an internal bus.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Node {
    name: String,
    protocol: Protocol,
    bridge: &'static Bridge,
    usb: PathBuf,
    sysfs: PathBuf,
}

impl Node {
    /// Checks a node listed by sysfs.
    ///
    /// # Errors
    ///
    /// Explains why the node cannot be used.
    pub fn check(protocol: Protocol, entry: &Path) -> Result<Self, Refusal> {
        let unreadable = |error: io::Error| Refusal::Unreadable(error.to_string());
        let sysfs = fs::canonicalize(entry).map_err(unreadable)?;
        // The closest USB device decides: a hub further up means nothing.
        let usb = sysfs
            .ancestors()
            .find(|path| path.join("idVendor").is_file() && path.join("idProduct").is_file())
            .ok_or(Refusal::Internal)?;
        // It also lists the interfaces of each device. The analyzer of a board is a port.
        let is_port = sysfs.parent().is_some_and(|parent| parent.ends_with("tty"));
        let is_analyzer_port = protocol == Protocol::Logic && is_port;
        if protocol.is_whole_device() && usb != sysfs && !is_analyzer_port {
            return Err(Refusal::Internal);
        }
        let vendor = read_id(&usb.join("idVendor")).map_err(unreadable)?;
        let product = read_id(&usb.join("idProduct")).map_err(unreadable)?;
        let bridge =
            bridges::find(vendor, product).ok_or(Refusal::UnknownBridge { vendor, product })?;
        if !bridge.protocols.contains(&protocol) {
            return Err(Refusal::UnexpectedProtocol(bridge.name));
        }
        if protocol == Protocol::Logic {
            let port = match bridge.analyzer {
                Some(Analyzer::Board(own)) => Some(own.interface),
                _ => None,
            };
            let right = match port {
                Some(port) => is_analyzer_port && usb_interface(&sysfs) == Some(port),
                None => usb == sysfs,
            };
            if !right {
                return Err(Refusal::UnexpectedProtocol(bridge.name));
            }
        }
        // Its driver only has the file if the firmware and the kernel have 1-Wire.
        if protocol == Protocol::OneWire && !sysfs.join(onewire::SWITCH).is_file() {
            return Err(Refusal::UnexpectedProtocol(bridge.name));
        }
        // Only the chips with a node stop their signals when the program ends.
        if protocol == Protocol::Pwm && !sysfs.join("dev").is_file() {
            return Err(Refusal::NoNode);
        }
        if let Some(driver) = bridge.needed_driver(protocol)
            && !has_driver(&sysfs, usb, driver)
        {
            return Err(Refusal::OtherDriver(driver));
        }
        if protocol == Protocol::Uart
            && let Some(ports) = bridge.serial_ports
            && !usb_interface(&sysfs).is_some_and(|own| ports.contains(&own))
        {
            return Err(Refusal::UnexpectedProtocol(bridge.name));
        }
        let name = entry
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| Refusal::Unreadable("its name is not text".into()))?;
        Ok(Self {
            name: name.into(),
            protocol,
            bridge,
            usb: usb.into(),
            sysfs: sysfs.clone(),
        })
    }

    /// Kernel name, such as `i2c-9`. It can change after reconnecting.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    #[must_use]
    pub fn protocol(&self) -> Protocol {
        self.protocol
    }

    #[must_use]
    pub fn bridge(&self) -> &'static Bridge {
        self.bridge
    }

    /// Sysfs directory of the node.
    #[must_use]
    pub fn sysfs(&self) -> &Path {
        &self.sysfs
    }

    /// Sysfs directory of the USB device.
    #[must_use]
    pub fn usb(&self) -> &Path {
        &self.usb
    }

    /// Version of the firmware of the bridge, if it can be read.
    #[must_use]
    pub fn firmware(&self) -> Option<u16> {
        read_id(&self.usb.join("bcdDevice")).ok()
    }

    /// The name that the bridge gives to itself, if it can be read.
    #[must_use]
    pub fn product(&self) -> Option<String> {
        let text = fs::read_to_string(self.usb.join("product")).ok()?;
        Some(text.trim().into())
    }

    /// Whether another program uses its USB device, whose number changes with its firmware.
    #[must_use]
    pub fn is_usb_analyzer(&self) -> bool {
        self.protocol == Protocol::Logic && self.sysfs == self.usb
    }

    /// Number of its USB interface.
    #[must_use]
    pub fn interface(&self) -> Option<&str> {
        usb_interface(&self.sysfs)
    }

    /// The adapter of an I2C bus is `i2c-9`, and its node is `i2c-9/i2c-dev/i2c-9`.
    fn adapter(&self) -> Option<&Path> {
        self.sysfs.parent()?.parent()
    }

    /// The name that the driver gives to the adapter of an I2C bus.
    #[must_use]
    pub fn adapter_name(&self) -> Option<String> {
        let text = fs::read_to_string(self.adapter()?.join("name")).ok()?;
        Some(text.trim().into())
    }

    /// The clock that an I2C bus has now, if it is known.
    #[must_use]
    pub fn i2c_clock(&self) -> Option<u32> {
        match self.bridge.i2c.as_ref()?.clock {
            I2cClock::Fixed(hz) => Some(hz),
            I2cClock::Range { .. } => {
                let text = fs::read_to_string(self.adapter()?.join("bus_frequency")).ok()?;
                text.trim().parse().ok()
            }
        }
    }

    /// Opens the device node, making sure it is still the one that was checked.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be opened or if its number now belongs to another device.
    pub fn open(&self) -> io::Result<File> {
        self.open_in(Path::new("/dev"), true)
    }

    /// The same, without permission to write.
    ///
    /// # Errors
    ///
    /// The same as [`Self::open`].
    pub fn open_to_read(&self) -> io::Result<File> {
        self.open_in(Path::new("/dev"), false)
    }

    fn open_in(&self, dev: &Path, write: bool) -> io::Result<File> {
        let file = OpenOptions::new()
            .read(true)
            .write(write)
            .custom_flags((OFlags::NOFOLLOW | OFlags::NOCTTY | OFlags::NONBLOCK).bits() as i32)
            .open(dev.join(&self.name))?;
        self.check_number(&file.metadata()?)?;
        Ok(file)
    }

    /// Its path, for a program that opens it by itself.
    ///
    /// # Errors
    ///
    /// Fails if it does not exist or its number now belongs to another device.
    pub fn path(&self) -> io::Result<PathBuf> {
        let path = Path::new("/dev").join(&self.name);
        self.check_number(&fs::symlink_metadata(&path)?)?;
        Ok(path)
    }

    /// Kernel numbers are reused, so the node may have changed since the check.
    fn check_number(&self, metadata: &fs::Metadata) -> io::Result<()> {
        let number = format!("{}:{}", major(metadata.rdev()), minor(metadata.rdev()));
        let expected = fs::read_to_string(self.sysfs.join("dev"))?;
        if !metadata.file_type().is_char_device() || number != expected.trim() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("{} now belongs to another device", self.name),
            ));
        }
        Ok(())
    }
}

/// Whether a node depends on a driver, somewhere between it and its USB device.
fn has_driver(node: &Path, usb: &Path, driver: &str) -> bool {
    node.ancestors()
        .take_while(|path| *path != usb)
        .filter_map(|path| fs::read_link(path.join("driver")).ok())
        .any(|link| link.file_name().is_some_and(|name| name == driver))
}

/// The number in a component such as `1-2:1.0`.
fn usb_interface(node: &Path) -> Option<&str> {
    node.components()
        .filter_map(|part| part.as_os_str().to_str())
        .find_map(|part| part.split_once(':')?.1.strip_prefix("1."))
}

fn read_id(path: &Path) -> io::Result<u16> {
    let text = fs::read_to_string(path)?;
    u16::from_str_radix(text.trim(), 16)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

/// Adds the usable nodes of a protocol, from the directory of another one or its own.
fn list(sysfs: &Path, protocol: Protocol, listed_by: Protocol, nodes: &mut Vec<Node>) {
    let (directory, prefixes) = listed_by.sysfs();
    // Missing when the kernel has no driver of that kind loaded.
    let Ok(entries) = fs::read_dir(sysfs.join(directory)) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let known = name
            .to_str()
            .is_some_and(|name| prefixes.iter().any(|prefix| name.starts_with(prefix)));
        if !known {
            continue;
        }
        let path = if protocol == Protocol::OneWire {
            let chip = fs::canonicalize(entry.path()).ok();
            chip.as_deref().and_then(Path::parent).map(Path::to_owned)
        } else {
            Some(entry.path())
        };
        // Two chips can be inside the same device.
        if let Some(path) = path
            && let Ok(node) = Node::check(protocol, &path)
            && !nodes.contains(&node)
        {
            nodes.push(node);
        }
    }
}

/// Lists the usable nodes. `sysfs` is `/sys` except in tests.
#[must_use]
pub fn scan(sysfs: &Path) -> Vec<Node> {
    let mut nodes = Vec::new();
    for protocol in Protocol::ALL {
        list(sysfs, protocol, protocol, &mut nodes);
    }
    // The analyzers that are a port of a board.
    list(sysfs, Protocol::Logic, Protocol::Uart, &mut nodes);
    nodes.sort_by(|a, b| (&a.usb, a.protocol, &a.name).cmp(&(&b.usb, b.protocol, &b.name)));
    nodes
}

#[cfg(test)]
mod tests {
    use interpres_testing::Sysfs;

    use super::*;

    fn i2c(tree: &Sysfs, path: &str) -> PathBuf {
        tree.node(Protocol::I2c.sysfs().0, path)
    }

    #[test]
    fn known_bridges_are_accepted() {
        let tree = Sysfs::new();
        tree.plug_mcp2221("1-2", None, 8);
        tree.plug_cp2112("1-3", None, 9);
        let nodes = scan(tree.path());
        let found: Vec<_> = nodes
            .iter()
            .map(|node| (node.bridge().name, node.name()))
            .collect();
        assert_eq!(
            found,
            [
                ("MCP2221", "i2c-8"),
                ("MCP2221", "gpiochip8"),
                ("MCP2221", "iio:device8"),
                ("MCP2221", "ttyACM8"),
                ("CP2112", "i2c-9"),
                ("CP2112", "gpiochip9"),
            ]
        );
        assert!(nodes[0].usb().ends_with("usb1/1-2"));
    }

    #[test]
    fn internal_and_simulated_buses_are_refused() {
        let tree = Sysfs::new();
        for path in [
            // The buses of the reference computer.
            "devices/pci0000:00/0000:00:1f.4/i2c-7/i2c-dev/i2c-7",
            "devices/pci0000:00/0000:00:15.0/i2c_designware.0/i2c-0/i2c-dev/i2c-0",
            "devices/pci0000:00/0000:00:02.0/i2c-1/i2c-dev/i2c-1",
            "devices/pci0000:00/0000:00:02.0/drm/card1/card1-eDP-1/i2c-4/i2c-dev/i2c-4",
            // What `i2c-stub` creates.
            "devices/virtual/i2c-10/i2c-dev/i2c-10",
        ] {
            let entry = i2c(&tree, path);
            assert_eq!(Node::check(Protocol::I2c, &entry), Err(Refusal::Internal));
        }
        let vcan = tree.node(Protocol::Can.sysfs().0, "devices/virtual/net/vcan0");
        assert_eq!(Node::check(Protocol::Can, &vcan), Err(Refusal::Internal));
        assert_eq!(scan(tree.path()), []);
    }

    #[test]
    fn the_analyzer_of_a_board_is_only_its_own_port() {
        let tree = Sysfs::new();
        tree.plug_pico("1-2", "0015", 0);
        tree.plug_analyzer("1-3", true);
        let of = |protocol| {
            let nodes = scan(tree.path());
            let nodes = nodes.iter().filter(|node| node.protocol() == protocol);
            nodes.map(|node| node.name().to_owned()).collect::<Vec<_>>()
        };
        assert_eq!(of(Protocol::Logic), ["ttyACM4", "1-3"]);
        assert_eq!(
            of(Protocol::Uart),
            ["ttyACM0", "ttyACM1", "ttyACM2", "ttyACM3"]
        );
        let entry = |path: &str| tree.path().join(path);
        // Neither the whole board, nor the port of an analyzer that is a USB device.
        tree.node(
            "bus/usb/devices",
            "devices/pci0000:00/0000:00:14.0/usb1/1-2",
        );
        assert!(Node::check(Protocol::Logic, &entry("bus/usb/devices/1-2")).is_err());
        assert!(Node::check(Protocol::Logic, &entry("class/tty/ttyACM0")).is_err());
        assert!(Node::check(Protocol::Logic, &entry("bus/usb/devices/1-3:1.0")).is_err());
    }

    #[test]
    fn only_the_board_has_a_1_wire_bus() {
        let tree = Sysfs::new();
        tree.plug_pico("1-2", "0015", 0);
        tree.load_pico("1-2", ["pico-i2c", "dln2-spi", "pico-gpio", "pico-adc"], 9);
        let of = || {
            let nodes = scan(tree.path());
            let nodes = nodes.into_iter();
            let nodes = nodes.filter(|node| node.protocol() == Protocol::OneWire);
            nodes.collect::<Vec<_>>()
        };
        assert_eq!(of(), [], "its driver has no 1-Wire");
        tree.pico_onewire("1-2", None);
        // Some kernels show two chips in the same device.
        tree.pico_gpio("1-2", "other", 10);
        let nodes = of();
        assert_eq!(nodes.len(), 1);
        assert_eq!(nodes[0].name(), "dln2-gpio.1.auto");
        // One of the computer, and an adapter that is not a known bridge.
        tree.plug("1-3", "04fa", "2490", None);
        for path in [
            "devices/w1_bus_master1",
            "devices/pci0000:00/0000:00:14.0/usb1/1-3/w1_bus_master2",
        ] {
            let entry = tree.node("bus/w1/devices", path);
            assert!(Node::check(Protocol::OneWire, &entry).is_err());
        }
        assert_eq!(of().len(), 1);
    }

    #[test]
    fn other_usb_devices_are_refused() {
        let tree = Sysfs::new();
        let usb = tree.plug("1-2", "04d8", "ffff", None);
        let entry = i2c(&tree, &format!("{usb}/i2c-8/i2c-dev/i2c-8"));
        assert_eq!(
            Node::check(Protocol::I2c, &entry),
            Err(Refusal::UnknownBridge {
                vendor: 0x04d8,
                product: 0xffff
            })
        );
        // A known serial cable cannot offer I2C.
        let usb = tree.plug("1-3", "0403", "6001", None);
        let entry = i2c(&tree, &format!("{usb}/i2c-9/i2c-dev/i2c-9"));
        assert_eq!(
            Node::check(Protocol::I2c, &entry),
            Err(Refusal::UnexpectedProtocol("FTDI serial"))
        );
    }

    #[test]
    fn a_device_behind_a_known_bridge_is_judged_by_itself() {
        let tree = Sysfs::new();
        tree.plug("1-2", "04d8", "00dd", None);
        let inner = tree.plug("1-2/1-2.1", "aaaa", "bbbb", None);
        let entry = i2c(&tree, &format!("{inner}/i2c-8/i2c-dev/i2c-8"));
        assert!(matches!(
            Node::check(Protocol::I2c, &entry),
            Err(Refusal::UnknownBridge { .. })
        ));
    }

    #[test]
    fn a_node_that_changed_owner_is_not_opened() {
        let tree = Sysfs::new();
        let usb = tree.plug("1-2", "04d8", "00dd", None);
        // `/dev/null` is 1:3 and `/dev/zero` is 1:5, so no hardware is involved.
        let entry = i2c(&tree, &format!("{usb}/i2c-dev/null"));
        let node = Node::check(Protocol::I2c, &entry).expect("the bridge is known");
        assert!(node.open_in(Path::new("/dev"), true).is_ok());

        fs::write(node.sysfs.join("dev"), "89:9\n").expect("it is written");
        let error = node
            .open_in(Path::new("/dev"), true)
            .expect_err("it changed");
        assert!(error.to_string().contains("another device"));
    }

    #[test]
    fn a_bus_needs_the_driver_whose_facts_are_known() {
        let tree = Sysfs::new();
        let found = || -> Vec<_> {
            let nodes = scan(tree.path());
            nodes.iter().map(|node| node.name().to_owned()).collect()
        };
        for (port, driver) in [("1-2", None), ("1-3", Some("i2c-other"))] {
            tree.plug_board(port, "0014", driver, 7);
            assert_eq!(found(), ["gpiochip7", "iio:device7", "ttyACM7"]);
            let entry = tree.path().join("class/i2c-dev/i2c-7");
            let refusal = Node::check(Protocol::I2c, &entry).expect_err("it has another driver");
            assert!(refusal.to_string().contains("simboard-i2c"), "{refusal}");
            tree.unplug(port);
        }
        tree.plug_board("1-4", "0014", Some("simboard-i2c"), 7);
        assert_eq!(found()[0], "i2c-7");
    }

    #[test]
    fn the_clock_and_the_firmware_come_from_the_kernel() {
        let tree = Sysfs::new();
        tree.plug_board("1-2", "0014", Some("simboard-i2c"), 7);
        let node = scan(tree.path()).remove(0);
        assert_eq!((node.firmware(), node.i2c_clock()), (Some(0x14), None));
        let adapter = node.sysfs().ancestors().nth(2).expect("it has an adapter");
        fs::write(adapter.join("bus_frequency"), "100000\n").expect("it is written");
        assert_eq!(node.i2c_clock(), Some(100_000));
        fs::remove_file(node.usb().join("bcdDevice")).expect("it existed");
        assert_eq!(node.firmware(), None);

        tree.plug_mcp2221("1-3", None, 8);
        let nodes = scan(tree.path());
        let mcp2221 = nodes.iter().find(|node| node.name() == "i2c-8");
        assert_eq!(mcp2221.and_then(Node::i2c_clock), Some(400_000));
    }

    /// Reads names and links only: no bus is opened.
    #[test]
    fn nothing_internal_to_this_computer_is_accepted() {
        for node in scan(Path::new("/sys")) {
            assert!(bridges::BRIDGES.contains(node.bridge()));
            assert!(node.usb().join("idVendor").is_file());
        }
        for entry in fs::read_dir("/sys/bus/i2c/devices")
            .into_iter()
            .flatten()
            .flatten()
        {
            let path = fs::canonicalize(entry.path()).expect("the link is valid");
            if !path.to_string_lossy().contains("/usb") {
                assert_eq!(
                    Node::check(Protocol::I2c, &entry.path()),
                    Err(Refusal::Internal),
                    "{}",
                    path.display()
                );
            }
        }
    }
}
