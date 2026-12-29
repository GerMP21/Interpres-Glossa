// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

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
const LISTS: [&str; 10] = [
    "class/i2c-dev",
    "bus/gpio/devices",
    "bus/iio/devices",
    "class/tty",
    "class/lirc",
    "class/net",
    "class/spidev",
    "bus/usb/devices",
    "bus/w1/devices",
    "class/pwm",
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
        self.write(&path, "busnum", "1");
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

    /// Connects a serial cable with one port.
    pub fn plug_cable(&self, port: &str, vendor: &str, product: &str, number: u32) {
        let usb = self.plug(port, vendor, product, None);
        let name = format!("ttyUSB{number}");
        self.node("class/tty", &format!("{usb}/{port}:1.0/{name}/tty/{name}"));
    }

    /// Connects the simulated board, with a version of its firmware and the driver that has
    /// its I2C bus, if any.
    pub fn plug_board(&self, port: &str, firmware: &str, driver: Option<&str>, number: u32) {
        let usb = self.plug(port, "1209", "0002", None);
        self.write(&usb, "bcdDevice", firmware);
        self.node("class/tty", &format!("{usb}/{port}:1.0/tty/ttyACM{number}"));
        let functions = format!("{usb}/{port}:1.2");
        let i2c = format!("{functions}/board-i2c.1.auto");
        self.node(
            "class/i2c-dev",
            &format!("{i2c}/i2c-{number}/i2c-dev/i2c-{number}"),
        );
        self.node("bus/gpio/devices", &format!("{functions}/gpiochip{number}"));
        self.node(
            "bus/iio/devices",
            &format!("{functions}/iio:device{number}"),
        );
        if let Some(driver) = driver {
            self.bind(&i2c, driver);
        }
    }

    /// Connects a Pico, whose nodes that need its kernel module are still missing. The fifth
    /// serial port is its logic analyzer.
    pub fn plug_pico(&self, port: &str, firmware: &str, number: u32) -> String {
        let usb = self.plug(port, "1d50", "6170", Some("E660"));
        self.write(&usb, "bcdDevice", firmware);
        self.write(&usb, "product", "Pico USB I/O Board");
        for (index, interface) in [1, 3, 5, 7, 9].into_iter().enumerate() {
            let tty = number as usize + index;
            let node = format!("{usb}/{port}:1.{interface}/tty/ttyACM{tty}");
            self.node("class/tty", &node);
        }
        usb
    }

    /// Adds what the drivers create for a connected Pico: I2C, SPI, GPIO and the ADC. The
    /// names of the drivers can be those of Linux or those of its module.
    pub fn load_pico(&self, port: &str, drivers: [&str; 4], number: u32) {
        let functions = format!("{ROOT_HUB}/{port}/{port}:1.0");
        let [i2c, spi, gpio, adc] = drivers;
        for (function, driver) in [
            ("dln2-i2c", i2c),
            ("dln2-spi", spi),
            ("dln2-gpio", gpio),
            ("dln2-adc", adc),
        ] {
            self.write(&format!("{functions}/{function}.1.auto"), "uevent", "");
            self.bind(&format!("{functions}/{function}.1.auto"), driver);
        }
        self.pico_i2c(port, "pico-i2c-1-2", number);
        self.pico_spi(port, number, 0);
        self.pico_gpio(port, "pico-gpio", number);
        let adc = format!("{functions}/dln2-adc.1.auto/iio:device{number}");
        self.node("bus/iio/devices", &adc);
    }

    /// An I2C bus of a Pico, with the name of its adapter.
    pub fn pico_i2c(&self, port: &str, name: &str, number: u32) {
        let adapter = format!("{ROOT_HUB}/{port}/{port}:1.0/dln2-i2c.1.auto/i2c-{number}");
        self.write(&adapter, "name", name);
        self.write(&adapter, "bus_frequency", "100000");
        self.node("class/i2c-dev", &format!("{adapter}/i2c-dev/i2c-{number}"));
    }

    /// A chip select of a Pico.
    pub fn pico_spi(&self, port: &str, number: u32, select: u32) {
        let host = format!("{ROOT_HUB}/{port}/{port}:1.0/dln2-spi.1.auto/spi_master");
        let chip = format!("{host}/spi{number}/spi{number}.{select}");
        let node = format!("{chip}/spidev/spidev{number}.{select}");
        self.node("class/spidev", &node);
    }

    /// A GPIO chip of a Pico. Without a label, it cannot be read yet.
    pub fn pico_gpio(&self, port: &str, label: &str, number: u32) {
        let functions = format!("{ROOT_HUB}/{port}/{port}:1.0/dln2-gpio.1.auto");
        let chip = format!("{functions}/gpiochip{number}");
        if !label.is_empty() {
            self.label_gpio(&chip, label);
        }
        self.node("bus/gpio/devices", &chip);
    }

    /// The 1-Wire bus of a Pico, which can be off or have a number.
    pub fn pico_onewire(&self, port: &str, master: Option<u32>) {
        let gpio = format!("{ROOT_HUB}/{port}/{port}:1.0/dln2-gpio.1.auto");
        let name = master.map(|number| format!("w1_bus_master{number}"));
        self.write(&gpio, "onewire", if name.is_some() { "1" } else { "0" });
        self.write(&gpio, "onewire_master", &name.unwrap_or_default());
    }

    /// The signals of a Pico. Older kernels and modules give no node for them.
    pub fn pico_pwm(&self, port: &str, node: bool) {
        let gpio = format!("{ROOT_HUB}/{port}/{port}:1.0/dln2-gpio.1.auto");
        let chip = format!("{gpio}/pwm/pwmchip0");
        self.node("class/pwm", &chip);
        if !node {
            fs::remove_file(self.path().join(chip).join("dev")).expect("it had one");
        }
    }

    /// Writes how many times a Pico lost edges, which older drivers do not say.
    pub fn pico_edges(&self, port: &str, times: u64) {
        let gpio = format!("{ROOT_HUB}/{port}/{port}:1.0/dln2-gpio.1.auto");
        self.write(&gpio, "edges_lost", &times.to_string());
    }

    /// Writes the label of a GPIO chip, which the kernel only says through its node.
    pub fn label_gpio(&self, chip: &str, label: &str) {
        fs::create_dir_all(self.path().join(chip)).expect("it is created");
        fs::write(self.path().join(chip).join("label"), label).expect("it is written");
    }

    /// Gives a device to a driver.
    pub fn bind(&self, device: &str, driver: &str) {
        let target = self.path().join("bus/platform/drivers").join(driver);
        fs::create_dir_all(&target).expect("it is created");
        symlink(target, self.path().join(device).join("driver")).expect("it is linked");
    }

    /// Connects a candleLight adapter with one CAN interface.
    pub fn plug_can(&self, port: &str, serial: Option<&str>, number: u32) {
        let usb = self.plug(port, "1d50", "606f", serial);
        let node = format!("{usb}/{port}:1.0/net/can{number}");
        self.write(&node, "dev_port", "0");
        self.node("class/net", &node);
    }

    /// Connects the simulated SPI bridge, with one node for each chip select.
    pub fn plug_spi(&self, port: &str, serial: Option<&str>, number: u32, selects: u32) {
        let usb = self.plug(port, "1209", "0001", serial);
        self.spi_nodes(&usb, port, number, selects);
    }

    /// Connects a CH341A in the mode for programmers.
    pub fn plug_ch341a(&self, port: &str, number: u32) {
        let usb = self.plug(port, "1a86", "5512", None);
        self.spi_nodes(&usb, port, number, 1);
    }

    /// Connects a CH347T in mode 1, which has SPI, or 3. Without a number, its kernel
    /// module is not loaded. The shape comes from the code of the module.
    pub fn plug_ch347(&self, port: &str, mode_1: bool, number: Option<u32>) {
        let product = if mode_1 { "55db" } else { "55dd" };
        let usb = self.plug(port, "1a86", product, None);
        self.node("class/tty", &format!("{usb}/{port}:1.0/tty/ttyACM0"));
        if let Some(number) = number {
            self.load_ch347(port, mode_1, number);
        }
    }

    /// Adds what the module creates for a connected CH347T.
    pub fn load_ch347(&self, port: &str, mode_1: bool, number: u32) {
        let interface = format!("{ROOT_HUB}/{port}/{port}:1.2");
        let i2c = format!("ch347-i2c.2.auto/i2c-{number}/i2c-dev/i2c-{number}");
        self.node("class/i2c-dev", &format!("{interface}/{i2c}"));
        let gpio = format!("ch347-gpio.1.auto/gpiochip{number}");
        self.node("bus/gpio/devices", &format!("{interface}/{gpio}"));
        for select in (0..2).filter(|_| mode_1) {
            let chip = format!("ch347-spi.3.auto/spi{number}/spi{number}.{select}");
            let node = format!("{interface}/{chip}/spidev/spidev{number}.{select}");
            self.node("class/spidev", &node);
        }
    }

    fn spi_nodes(&self, usb: &str, port: &str, number: u32, selects: u32) {
        for select in 0..selects {
            let chip = format!("spi{number}/spi{number}.{select}");
            let node = format!("{usb}/{port}:1.0/{chip}/spidev/spidev{number}.{select}");
            self.node("class/spidev", &node);
        }
    }

    /// Connects a logic analyzer, with or without the firmware of sigrok.
    pub fn plug_analyzer(&self, port: &str, loaded: bool) {
        let (vendor, product) = if loaded {
            ("1d50", "608c")
        } else {
            ("0925", "3881")
        };
        let usb = self.plug(port, vendor, product, None);
        self.node("bus/usb/devices", &usb);
        self.node("bus/usb/devices", &format!("{usb}/{port}:1.0"));
    }

    /// Connects a radio receiver, with the driver that has it, if any.
    pub fn plug_receiver(&self, port: &str, serial: &str, driver: Option<&str>) {
        let usb = self.plug(port, "0bda", "2832", Some(serial));
        self.node("bus/usb/devices", &usb);
        let interface = format!("{usb}/{port}:1.0");
        self.node("bus/usb/devices", &interface);
        if let Some(driver) = driver {
            let target = self.path().join("bus/usb/drivers").join(driver);
            std::fs::create_dir_all(&target).expect("it is created");
            symlink(target, self.path().join(interface).join("driver")).expect("it is linked");
        }
    }

    /// Connects an infrared transceiver.
    pub fn plug_infrared(&self, port: &str, serial: Option<&str>, number: u32) {
        let usb = self.plug(port, "0471", "0815", serial);
        let node = format!("{usb}/{port}:1.0/rc/rc{number}/lirc{number}");
        self.node("class/lirc", &node);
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
