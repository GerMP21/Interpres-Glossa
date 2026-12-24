// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: GPL-3.0-or-later

//! A copy of the parts of sysfs that matter, where bridges can be plugged in.

use std::{
    fs,
    os::unix::fs::symlink,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU32, Ordering},
};

use tempfile::TempDir;

const ROOT_HUB: &str = "devices/pci0000:00/0000:00:14.0/usb1";
/// Every directory that lists nodes.
const LISTS: [&str; 5] = [
    "class/i2c-dev",
    "bus/gpio/devices",
    "bus/iio/devices",
    "class/tty",
    "class/net",
];

pub struct Sysfs {
    directory: TempDir,
    connections: AtomicU32,
}

#[allow(clippy::missing_panics_doc, reason = "tests fail by panicking")]
impl Sysfs {
    /// Starts with a root hub, which is also a USB device and must never count.
    #[must_use]
    #[allow(clippy::new_without_default, reason = "it creates files")]
    pub fn new() -> Self {
        let sysfs = Self {
            directory: tempfile::tempdir().expect("a temporary directory"),
            connections: AtomicU32::new(1),
        };
        sysfs.write(ROOT_HUB, "idVendor", "1d6b");
        sysfs.write(ROOT_HUB, "idProduct", "0002");
        for list in LISTS {
            fs::create_dir_all(sysfs.path().join(list)).expect("it is created");
        }
        sysfs
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        self.directory.path()
    }

    /// Writes a sysfs attribute, creating its directory.
    pub fn write(&self, directory: &str, name: &str, value: &str) {
        let directory = self.path().join(directory);
        fs::create_dir_all(&directory).expect("it is created");
        fs::write(directory.join(name), format!("{value}\n")).expect("it is written");
    }

    /// Connects a USB device to a port such as `1-2` and returns its path.
    pub fn plug(&self, port: &str, vendor: &str, product: &str, serial: Option<&str>) -> String {
        let path = format!("{ROOT_HUB}/{port}");
        self.write(&path, "idVendor", vendor);
        self.write(&path, "idProduct", product);
        let number = self.connections.fetch_add(1, Ordering::Relaxed);
        self.write(&path, "devnum", &number.to_string());
        if let Some(serial) = serial {
            self.write(&path, "serial", serial);
        }
        path
    }

    /// Creates a node and returns its entry in `list`, such as `class/tty`.
    pub fn node(&self, list: &str, path: &str) -> PathBuf {
        self.write(path, "dev", "1:3");
        let target = self.path().join(path);
        let entry = self
            .path()
            .join(list)
            .join(target.file_name().expect("it has a name"));
        symlink(&target, &entry).expect("it is linked");
        entry
    }

    /// Says how many times a port of a hub, such as `usb1` or `1-4`, had overcurrent.
    pub fn overcurrent(&self, hub: &str, port: u32, count: u32) {
        let interface = match hub.strip_prefix("usb") {
            Some(bus) => format!("{bus}-0:1.0"),
            None => format!("{hub}:1.0"),
        };
        let port = format!("bus/usb/devices/{interface}/{hub}-port{port}");
        self.write(&port, "over_current_count", &count.to_string());
    }

    /// Removes a hub that [`Sysfs::overcurrent`] created.
    pub fn remove_hub(&self, hub: &str) {
        let interface = self.path().join(format!("bus/usb/devices/{hub}:1.0"));
        fs::remove_dir_all(interface).expect("it was connected");
    }

    /// Disconnects the device at a port, with all its nodes.
    pub fn unplug(&self, port: &str) {
        let device = self.path().join(ROOT_HUB).join(port);
        for list in LISTS {
            for entry in fs::read_dir(self.path().join(list))
                .expect("the list exists")
                .flatten()
            {
                if fs::read_link(entry.path()).is_ok_and(|target| target.starts_with(&device)) {
                    fs::remove_file(entry.path()).expect("the link is removed");
                }
            }
        }
        fs::remove_dir_all(device).expect("it was connected");
    }

    /// Connects an MCP2221 with all its nodes. `number` makes their names unique.
    pub fn plug_mcp2221(&self, port: &str, serial: Option<&str>, number: u32) {
        let usb = self.plug(port, "04d8", "00dd", serial);
        let hid = format!("{usb}/{port}:1.2/0003:04D8:00DD.{number:04}");
        self.node("class/tty", &format!("{usb}/{port}:1.0/tty/ttyACM{number}"));
        self.node(
            "class/i2c-dev",
            &format!("{hid}/i2c-{number}/i2c-dev/i2c-{number}"),
        );
        self.node("bus/gpio/devices", &format!("{hid}/gpiochip{number}"));
        self.node("bus/iio/devices", &format!("{hid}/iio:device{number}"));
    }

    /// Connects a candleLight adapter with one CAN interface.
    pub fn plug_can(&self, port: &str, serial: Option<&str>, number: u32) {
        let usb = self.plug(port, "1d50", "606f", serial);
        let node = format!("{usb}/{port}:1.0/net/can{number}");
        self.write(&node, "dev_port", "0");
        self.node("class/net", &node);
    }

    /// Connects a CP2112 with all its nodes.
    pub fn plug_cp2112(&self, port: &str, serial: Option<&str>, number: u32) {
        let usb = self.plug(port, "10c4", "ea90", serial);
        let hid = format!("{usb}/{port}:1.0/0003:10C4:EA90.{number:04}");
        self.node(
            "class/i2c-dev",
            &format!("{hid}/i2c-{number}/i2c-dev/i2c-{number}"),
        );
        self.node("bus/gpio/devices", &format!("{hid}/gpiochip{number}"));
    }
}
