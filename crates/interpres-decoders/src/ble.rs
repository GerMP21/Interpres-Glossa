// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Names of the standard services and characteristics of Bluetooth Low Energy that
//! sensors and stations use.
//!
//! ```
//! use interpres_decoders::ble;
//!
//! assert_eq!(ble::service("0000180f-0000-1000-8000-00805f9b34fb"), Some("Battery"));
//! ```

use alloc::{format, string::String};

/// What every standard UUID has after its number.
const BASE: &str = "-0000-1000-8000-00805f9b34fb";

const SERVICES: [(u16, &str); 18] = [
    (0x1800, "GAP"),
    (0x1801, "GATT"),
    (0x1804, "Tx Power"),
    (0x1805, "Current Time"),
    (0x1809, "Health Thermometer"),
    (0x180a, "Device Information"),
    (0x180d, "Heart Rate"),
    (0x180f, "Battery"),
    (0x1812, "Human Interface Device"),
    (0x1815, "Automation IO"),
    (0x1816, "Cycling Speed and Cadence"),
    (0x1818, "Cycling Power"),
    (0x1819, "Location and Navigation"),
    (0x181a, "Environmental Sensing"),
    (0x181c, "User Data"),
    (0x181d, "Weight Scale"),
    (0x1826, "Fitness Machine"),
    (0x183b, "Binary Sensor"),
];

const CHARACTERISTICS: [(u16, &str); 33] = [
    (0x2a00, "Device Name"),
    (0x2a01, "Appearance"),
    (0x2a04, "Peripheral Preferred Connection Parameters"),
    (0x2a05, "Service Changed"),
    (0x2a07, "Tx Power Level"),
    (0x2a19, "Battery Level"),
    (0x2a1c, "Temperature Measurement"),
    (0x2a23, "System ID"),
    (0x2a24, "Model Number String"),
    (0x2a25, "Serial Number String"),
    (0x2a26, "Firmware Revision String"),
    (0x2a27, "Hardware Revision String"),
    (0x2a28, "Software Revision String"),
    (0x2a29, "Manufacturer Name String"),
    (0x2a2b, "Current Time"),
    (0x2a37, "Heart Rate Measurement"),
    (0x2a50, "PnP ID"),
    (0x2a67, "Location and Speed"),
    (0x2a6c, "Elevation"),
    (0x2a6d, "Pressure"),
    (0x2a6e, "Temperature"),
    (0x2a6f, "Humidity"),
    (0x2a70, "True Wind Speed"),
    (0x2a71, "True Wind Direction"),
    (0x2a72, "Apparent Wind Speed"),
    (0x2a73, "Apparent Wind Direction"),
    (0x2a74, "Gust Factor"),
    (0x2a76, "UV Index"),
    (0x2a77, "Irradiance"),
    (0x2a78, "Rainfall"),
    (0x2a79, "Wind Chill"),
    (0x2a7b, "Dew Point"),
    (0x2aa6, "Central Address Resolution"),
];

/// The 16-bit number of a standard UUID, or nothing for one of a manufacturer.
#[must_use]
pub fn short(uuid: &str) -> Option<u16> {
    let uuid = uuid.to_ascii_lowercase();
    let digits = uuid.strip_suffix(BASE)?.strip_prefix("0000")?;
    let valid = digits.len() == 4 && digits.bytes().all(|byte| byte.is_ascii_hexdigit());
    valid.then(|| u16::from_str_radix(digits, 16).ok())?
}

/// The whole UUID of a standard number.
#[must_use]
pub fn full(number: u16) -> String {
    format!("0000{number:04x}{BASE}")
}

fn find(names: &[(u16, &'static str)], uuid: &str) -> Option<&'static str> {
    let number = short(uuid)?;
    let known = names.iter().find(|(known, _)| *known == number);
    known.map(|(_, name)| *name)
}

/// The standard name of a service.
#[must_use]
pub fn service(uuid: &str) -> Option<&'static str> {
    find(&SERVICES, uuid)
}

/// The standard name of a characteristic.
#[must_use]
pub fn characteristic(uuid: &str) -> Option<&'static str> {
    find(&CHARACTERISTICS, uuid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_standard_numbers_have_a_name() {
        assert_eq!(service(&full(0x180f)), Some("Battery"));
        assert_eq!(
            service("0000180F-0000-1000-8000-00805F9B34FB"),
            Some("Battery")
        );
        assert_eq!(characteristic(&full(0x2a6e)), Some("Temperature"));
        // The number of a service is not the one of a characteristic.
        assert_eq!(characteristic(&full(0x180f)), None);
        for other in [
            "",
            "180f",
            "6e400001-b5a3-f393-e0a9-e50e24dcca9e",
            "0001180f-0000-1000-8000-00805f9b34fb",
            "0000+80f-0000-1000-8000-00805f9b34fb",
        ] {
            assert_eq!((short(other), service(other)), (None, None), "{other}");
        }
    }

    #[test]
    fn the_tables_are_in_order() {
        assert!(SERVICES.is_sorted_by(|a, b| a.0 < b.0));
        assert!(CHARACTERISTICS.is_sorted_by(|a, b| a.0 < b.0));
    }
}
