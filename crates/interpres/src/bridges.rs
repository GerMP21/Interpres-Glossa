// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: GPL-3.0-or-later

//! USB bridges that Interpres may use. The udev rules come from this table.

use std::fmt::Write as _;

use interpres_client::{Limit, LimitSource};
use rustix::io::Errno;

/// A kind of bus, with the kernel interface that carries it.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum Protocol {
    I2c,
    Gpio,
    Adc,
    Uart,
    Can,
}

impl Protocol {
    pub const ALL: [Self; 5] = [Self::I2c, Self::Gpio, Self::Adc, Self::Uart, Self::Can];

    /// Name used in the API.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::I2c => "i2c",
            Self::Gpio => "gpio",
            Self::Adc => "adc",
            Self::Uart => "uart",
            Self::Can => "can",
        }
    }

    /// Directory of sysfs that lists every node, and the prefixes of the names.
    #[must_use]
    pub fn sysfs(self) -> (&'static str, &'static [&'static str]) {
        match self {
            Self::I2c => ("class/i2c-dev", &["i2c-"]),
            Self::Gpio => ("bus/gpio/devices", &["gpiochip"]),
            Self::Adc => ("bus/iio/devices", &["iio:device"]),
            Self::Uart => ("class/tty", &["ttyUSB", "ttyACM"]),
            Self::Can => ("class/net", &["can"]),
        }
    }

    /// Udev subsystem of the device node. CAN interfaces have none.
    fn udev_subsystem(self) -> Option<&'static str> {
        match self {
            Self::I2c => Some("i2c-dev"),
            Self::Gpio => Some("gpio"),
            Self::Adc => Some("iio"),
            Self::Uart => Some("tty"),
            Self::Can => None,
        }
    }
}

/// A supported bridge model.
#[derive(Debug, Eq, PartialEq)]
pub struct Bridge {
    pub name: &'static str,
    /// Start of the identifiers of its bridges and buses.
    pub slug: &'static str,
    pub vendor: u16,
    pub products: &'static [u16],
    pub protocols: &'static [Protocol],
    pub i2c: Option<I2cLimits>,
    /// Error its I2C driver returns when no device answers.
    pub no_answer: Option<Errno>,
    /// Whether the driver returns the same error for a stuck bus.
    pub no_answer_is_ambiguous: bool,
}

/// What a bridge can do on I2C. Every value was read in its kernel driver.
#[derive(Debug, Eq, PartialEq)]
pub struct I2cLimits {
    /// Bus clock. No kernel interface can change it on these bridges.
    pub clock_hz: u32,
    pub max_write: usize,
    pub max_read: usize,
    /// Bytes written before a read without releasing the bus.
    pub max_write_before_read: usize,
}

impl I2cLimits {
    /// Checks a requested clock.
    ///
    /// # Errors
    ///
    /// Explains which clock the bridge has.
    pub fn check_clock(&self, hz: u32) -> Result<(), String> {
        if hz == self.clock_hz {
            return Ok(());
        }
        Err(format!(
            "{} kHz is not available: the bridge is fixed at {} kHz",
            f64::from(hz) / 1000.0,
            self.clock_hz / 1000
        ))
    }

    /// Checks a transfer: a write, a read, or a write followed by a read.
    ///
    /// # Errors
    ///
    /// Explains the limit that the transfer exceeds.
    pub fn check_transfer(&self, write: usize, read: usize) -> Result<(), String> {
        let max_write = if read > 0 {
            self.max_write_before_read
        } else {
            self.max_write
        };
        if write == 0 && read == 0 {
            return Err("The transfer is empty".into());
        }
        if read > self.max_read {
            return Err(format!(
                "{read} bytes were requested, but the bridge reads at most {} at once",
                self.max_read
            ));
        }
        if write > max_write {
            let when = if read > 0 { " before a read" } else { "" };
            return Err(format!(
                "{write} bytes were given, but the bridge writes at most {max_write} at once{when}"
            ));
        }
        Ok(())
    }
}

impl Bridge {
    /// Limits that are not a number, from the PRD table (RF-02) and the drivers.
    #[must_use]
    pub fn other_limits(&self) -> Vec<(&'static str, &'static str)> {
        let mut limits = Vec::new();
        if self.i2c.is_some() {
            limits.push(("i2c transfer", "one message, or a write followed by a read"));
        }
        if self.slug == "mcp2221" {
            limits.push((
                "gpio and adc",
                "share four pins, and the ones of the ADC are not GPIO",
            ));
        }
        if self.slug == "ftdi" {
            limits.push((
                "i2c and spi",
                "none, only its serial ports, also in an FT232H",
            ));
        }
        if self.protocols.contains(&Protocol::Uart) {
            limits.push((
                "rs485 direction",
                if self.slug == "maxlinear" {
                    "the driver can control it, but Interpres does not; use an adapter that \
                     changes it by itself"
                } else {
                    "not controlled; use an adapter that changes it by itself"
                },
            ));
        }
        if self.protocols.contains(&Protocol::Can) {
            limits.push((
                "can mode",
                "listen-only, and only if the firmware announces it",
            ));
        }
        limits
    }

    /// Limits as shown to the user. Only the bench can provide a real speed.
    #[must_use]
    pub fn limits(&self) -> Vec<Limit> {
        let limit = |name: &str, value: String, source| Limit {
            name: name.into(),
            value,
            source,
        };
        let mut limits = Vec::new();
        if let Some(i2c) = &self.i2c {
            limits.push(limit(
                "i2c clock",
                format!("{} kHz, fixed", i2c.clock_hz / 1000),
                LimitSource::Driver,
            ));
            for (name, bytes) in [
                ("i2c longest write", i2c.max_write),
                ("i2c longest read", i2c.max_read),
                ("i2c longest write before a read", i2c.max_write_before_read),
            ] {
                limits.push(limit(name, format!("{bytes} bytes"), LimitSource::Driver));
            }
        }
        for (name, value) in self.other_limits() {
            limits.push(limit(name, value.into(), LimitSource::Driver));
        }
        for protocol in self.protocols {
            limits.push(limit(
                &format!("{} effective speed", protocol.as_str()),
                "unmeasured".into(),
                LimitSource::Unmeasured,
            ));
        }
        limits
    }
}

/// Identifiers taken from the kernel drivers. CH347, CH341A and the logic
/// analyzer are added by the changes that support them.
pub const BRIDGES: [Bridge; 9] = [
    Bridge {
        name: "MCP2221",
        slug: "mcp2221",
        vendor: 0x04d8,
        products: &[0x00dd],
        protocols: &[Protocol::I2c, Protocol::Gpio, Protocol::Adc, Protocol::Uart],
        i2c: Some(I2cLimits {
            clock_hz: 400_000,
            // The driver splits longer messages; `i2c-dev` accepts this much.
            max_write: 8192,
            max_read: 8192,
            max_write_before_read: 8192,
        }),
        no_answer: Some(Errno::NXIO),
        no_answer_is_ambiguous: false,
    },
    Bridge {
        name: "CP2112",
        slug: "cp2112",
        vendor: 0x10c4,
        products: &[0xea90],
        protocols: &[Protocol::I2c, Protocol::Gpio],
        i2c: Some(I2cLimits {
            clock_hz: 100_000,
            max_write: 61,
            max_read: 512,
            max_write_before_read: 16,
        }),
        no_answer: Some(Errno::TIMEDOUT),
        no_answer_is_ambiguous: true,
    },
    Bridge {
        name: "FTDI serial",
        slug: "ftdi",
        vendor: 0x0403,
        products: &[0x6001, 0x6010, 0x6011, 0x6014, 0x6015],
        protocols: &[Protocol::Uart],
        i2c: None,
        no_answer: None,
        no_answer_is_ambiguous: false,
    },
    Bridge {
        name: "CP210x serial",
        slug: "cp210x",
        vendor: 0x10c4,
        products: &[0xea60, 0xea61, 0xea63, 0xea70, 0xea71, 0xea7a, 0xea7b],
        protocols: &[Protocol::Uart],
        i2c: None,
        no_answer: None,
        no_answer_is_ambiguous: false,
    },
    Bridge {
        name: "CH340 serial",
        slug: "ch340",
        vendor: 0x1a86,
        products: &[0x5523, 0x7522, 0x7523, 0x55d3],
        protocols: &[Protocol::Uart],
        i2c: None,
        no_answer: None,
        no_answer_is_ambiguous: false,
    },
    Bridge {
        name: "MaxLinear serial",
        slug: "maxlinear",
        vendor: 0x04e2,
        products: &[
            0x1400, 0x1401, 0x1402, 0x1403, 0x1410, 0x1411, 0x1412, 0x1414, 0x1420, 0x1422, 0x1424,
        ],
        protocols: &[Protocol::Uart],
        i2c: None,
        no_answer: None,
        no_answer_is_ambiguous: false,
    },
    Bridge {
        name: "candleLight CAN",
        slug: "candlelight",
        vendor: 0x1d50,
        products: &[0x606f],
        protocols: &[Protocol::Can],
        i2c: None,
        no_answer: None,
        no_answer_is_ambiguous: false,
    },
    Bridge {
        name: "candleLight CAN",
        slug: "candlelight",
        vendor: 0x1209,
        products: &[0x2323],
        protocols: &[Protocol::Can],
        i2c: None,
        no_answer: None,
        no_answer_is_ambiguous: false,
    },
    Bridge {
        name: "CANnectivity CAN",
        slug: "cannectivity",
        vendor: 0x1209,
        products: &[0xca01],
        protocols: &[Protocol::Can],
        i2c: None,
        no_answer: None,
        no_answer_is_ambiguous: false,
    },
];

/// Finds a bridge by its USB identifiers.
#[must_use]
pub fn find(vendor: u16, product: u16) -> Option<&'static Bridge> {
    BRIDGES
        .iter()
        .find(|bridge| bridge.vendor == vendor && bridge.products.contains(&product))
}

/// Text of the udev rules file.
#[must_use]
pub fn udev_rules() -> String {
    let mut rules = String::from(
        "\
# SPDX-FileCopyrightText: 2026 German Martinez
# SPDX-License-Identifier: GPL-3.0-or-later

# Generated from crates/interpres/src/bridges.rs. Do not edit. To update it:
#   cargo run -p interpres --example udev-rules > packaging/udev/70-interpres.rules
#
# Gives the interpres group the nodes of known USB bridges, and nothing else.
# ModemManager must not probe serial ports, since that sends bytes to the circuit.

ACTION==\"remove\", GOTO=\"interpres_end\"
SUBSYSTEM!=\"i2c-dev|gpio|iio|tty\", GOTO=\"interpres_end\"
",
    );
    for bridge in &BRIDGES {
        for protocol in bridge.protocols {
            let Some(subsystem) = protocol.udev_subsystem() else {
                continue;
            };
            let (_, prefixes) = protocol.sysfs();
            let kernel: Vec<_> = prefixes.iter().map(|name| format!("{name}*")).collect();
            for product in bridge.products {
                let _ = write!(
                    rules,
                    "\n# {} {}\nSUBSYSTEM==\"{subsystem}\", KERNEL==\"{}\", \
                     ATTRS{{idVendor}}==\"{:04x}\", ATTRS{{idProduct}}==\"{product:04x}\", \
                     GROUP=\"interpres\", MODE=\"0660\"{}\n",
                    bridge.name,
                    protocol.as_str(),
                    kernel.join("|"),
                    bridge.vendor,
                    // It would send commands to whatever is connected.
                    match protocol {
                        Protocol::Uart => ", ENV{ID_MM_PORT_IGNORE}=\"1\"",
                        _ => "",
                    },
                );
            }
        }
    }
    rules.push_str("\nLABEL=\"interpres_end\"\n");
    rules
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn the_packaged_rules_match_the_table() {
        let packaged = include_str!("../../../packaging/udev/70-interpres.rules");
        assert!(packaged == udev_rules(), "regenerate the rules file");
    }

    #[test]
    fn requests_beyond_the_limits_are_rejected() {
        let limits = |product| {
            let bridge = BRIDGES.iter().find(|b| b.products[0] == product);
            bridge.and_then(|b| b.i2c.as_ref()).expect("it has I2C")
        };
        let (mcp2221, cp2112) = (limits(0x00dd), limits(0xea90));

        let error = mcp2221.check_clock(100_000).expect_err("it is fixed");
        assert!(error.contains("fixed at 400 kHz"), "{error}");
        assert_eq!(mcp2221.check_clock(400_000), Ok(()));

        for (write, read) in [(61, 0), (0, 512), (16, 512)] {
            assert_eq!(cp2112.check_transfer(write, read), Ok(()));
        }
        for (write, read, limit) in [(62, 0, "61"), (0, 600, "512"), (17, 1, "16")] {
            let error = cp2112.check_transfer(write, read);
            assert!(error.expect_err("too long").contains(limit));
        }
        for (write, read) in [(8193, 0), (0, 8193), (0, 0)] {
            assert!(mcp2221.check_transfer(write, read).is_err());
        }
    }

    /// Rows of the tables in the document.
    fn documented() -> Vec<String> {
        BRIDGES
            .iter()
            .map(|bridge| {
                let products: Vec<_> = bridge
                    .products
                    .iter()
                    .map(|product| format!("{:04x}:{product:04x}", bridge.vendor))
                    .collect();
                let protocols: Vec<_> = bridge.protocols.iter().map(|p| p.as_str()).collect();
                format!(
                    "| {} | {} | {} |",
                    bridge.name,
                    products.join(", "),
                    protocols.join(", ")
                )
            })
            .chain(BRIDGES.iter().filter_map(|bridge| {
                let i2c = bridge.i2c.as_ref()?;
                Some(format!(
                    "| {} | {} kHz | {} | {} | {} |",
                    bridge.name,
                    i2c.clock_hz / 1000,
                    i2c.max_write,
                    i2c.max_read,
                    i2c.max_write_before_read
                ))
            }))
            .chain(BRIDGES.iter().flat_map(|bridge| {
                let limits = bridge.other_limits().into_iter();
                limits.map(|(name, value)| format!("| {} | {name} | {value} |", bridge.name))
            }))
            .collect()
    }

    #[test]
    fn the_document_matches_the_table() {
        let document = include_str!("../../../docs/bridges.md");
        for row in documented() {
            assert!(
                document.contains(&row),
                "missing from docs/bridges.md: {row}"
            );
        }
    }

    #[test]
    fn every_bridge_declares_the_limits_of_the_prd() {
        let value = |slug: &str, name: &str| {
            let bridge = BRIDGES.iter().find(|bridge| bridge.slug == slug);
            let limits = bridge.expect("it exists").limits();
            let limit = limits.into_iter().find(|limit| limit.name == name)?;
            assert_eq!(limit.source, LimitSource::Driver);
            Some(limit.value)
        };
        for (slug, name, text) in [
            ("mcp2221", "i2c clock", "400 kHz, fixed"),
            ("mcp2221", "i2c transfer", "a write followed by a read"),
            ("mcp2221", "gpio and adc", "share four pins"),
            ("cp2112", "i2c longest write", "61 bytes"),
            ("cp2112", "i2c longest read", "512 bytes"),
            ("cp2112", "i2c clock", "100 kHz"),
            ("ftdi", "i2c and spi", "FT232H"),
            ("maxlinear", "rs485 direction", "the driver can control it"),
            (
                "candlelight",
                "can mode",
                "only if the firmware announces it",
            ),
            ("cannectivity", "can mode", "listen-only"),
        ] {
            let value = value(slug, name).unwrap_or_default();
            assert!(value.contains(text), "{slug}, {name}: {value}");
        }
        for slug in ["ftdi", "cp210x", "ch340", "mcp2221"] {
            let value = value(slug, "rs485 direction").unwrap_or_default();
            assert!(value.starts_with("not controlled"), "{slug}: {value}");
        }
    }

    #[test]
    fn every_speed_is_unmeasured_until_the_bench_says_otherwise() {
        for bridge in &BRIDGES {
            let limits = bridge.limits();
            for protocol in bridge.protocols {
                let name = format!("{} effective speed", protocol.as_str());
                let limit = limits.iter().find(|limit| limit.name == name);
                let limit = limit.expect("every protocol states its speed");
                assert_eq!(limit.source, LimitSource::Unmeasured);
                assert_eq!(limit.value, "unmeasured");
            }
        }
    }

    #[test]
    fn no_identifier_is_repeated() {
        let mut seen = HashSet::new();
        for bridge in &BRIDGES {
            for product in bridge.products {
                assert!(seen.insert((bridge.vendor, *product)), "{}", bridge.name);
            }
        }
    }

    #[test]
    fn every_rule_requires_a_usb_identifier() {
        let rules = udev_rules();
        let granting: Vec<_> = rules
            .lines()
            .filter(|line| line.contains("MODE="))
            .collect();
        assert!(!granting.is_empty());
        for rule in granting {
            assert!(rule.contains("ATTRS{idVendor}==\""), "{rule}");
            assert!(rule.contains("ATTRS{idProduct}==\""), "{rule}");
            assert!(rule.contains("MODE=\"0660\""), "{rule}");
        }
    }
}
