// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Texts for people. The sources are in English and the translations in `po`.

use std::path::{Path, PathBuf};

use gettextrs::{bind_textdomain_codeset, bindtextdomain, textdomain};
use interpres_client::{ApiError, ErrorCode, RS232_MV, RS485_MV, VoltageCheck};
use interpres_common::{pwm, report::Language};

const DOMAIN: &str = "glossa";
const INSTALLED: &str = "/usr/share/locale";

/// Translates a text.
#[must_use]
pub fn gettext(text: &str) -> String {
    gettextrs::gettext(text)
}

/// The language of the user, for the texts that are not in `po` because the reports
/// share them.
#[must_use]
pub fn language() -> Language {
    let names = gtk::glib::language_names();
    if names.first().is_some_and(|name| name.starts_with("es")) {
        Language::Spanish
    } else {
        Language::English
    }
}

/// Translates a text that changes with a number, which replaces `{n}`.
#[must_use]
pub fn ngettext(one: &str, many: &str, n: usize) -> String {
    let count = u32::try_from(n).unwrap_or(u32::MAX);
    gettextrs::ngettext(one, many, count).replace("{n}", &n.to_string())
}

/// Puts values in a translated text: `{bus}` is replaced by the value of `bus`.
#[must_use]
pub fn fill(text: &str, values: &[(&str, &str)]) -> String {
    let mut result = String::new();
    let mut rest = text;
    // In one pass, so that a value with braces is not replaced again.
    while let Some((before, after)) = rest.split_once('{') {
        result += before;
        let known = after.split_once('}').and_then(|(name, after)| {
            let value = values.iter().find(|(key, _)| *key == name)?;
            Some((value.1, after))
        });
        if let Some((value, after)) = known {
            result += value;
            rest = after;
        } else {
            result.push('{');
            rest = after;
        }
    }
    result + rest
}

/// Says where the translations are. GTK already chose the language.
pub(crate) fn prepare() {
    // A build that is not installed uses its own.
    let built = Path::new(concat!(env!("OUT_DIR"), "/locale"));
    let directory = if cfg!(debug_assertions) && built.is_dir() {
        built.into()
    } else {
        PathBuf::from(INSTALLED)
    };
    // Without them, everything is in English.
    let _ = bindtextdomain(DOMAIN, directory);
    let _ = bind_textdomain_codeset(DOMAIN, "UTF-8");
    let _ = textdomain(DOMAIN);
}

/// What failed and what to do about it.
#[must_use]
pub fn error(code: ErrorCode) -> (String, String) {
    let (title, action) = match code {
        ErrorCode::DaemonUnavailable => (
            gettext("Interpres is not running"),
            gettext("Start the Interpres service. Glossa connects by itself."),
        ),
        ErrorCode::IncompatibleVersion => (
            gettext("Glossa and Interpres have different versions"),
            gettext("Update both and restart the Interpres service."),
        ),
        ErrorCode::PermissionDenied => (
            gettext("Not allowed"),
            gettext("Try again and accept the confirmation, or ask the administrator."),
        ),
        ErrorCode::UnknownBus => (
            gettext("The bus is not there"),
            gettext("Connect the bridge again and check its cable."),
        ),
        ErrorCode::NotAcquired => (
            gettext("Glossa does not have the bus any more"),
            gettext("Go back and open the bus again."),
        ),
        ErrorCode::Busy => (
            gettext("Something else is using it"),
            gettext(
                "Close the other program or disconnect the other equipment. The details say what it is.",
            ),
        ),
        ErrorCode::Degraded => (
            gettext("The bus is stuck"),
            gettext("Free its lines, or disconnect the bridge and connect it again."),
        ),
        ErrorCode::Unsupported => (
            gettext("This cannot be done here"),
            gettext("Nothing was sent. The details say what the limit is."),
        ),
        ErrorCode::NoResponse => (
            gettext("No response observed"),
            gettext(
                "Check the address, the power and the wiring. The device is not necessarily faulty.",
            ),
        ),
        ErrorCode::Timeout => (
            gettext("It took too long, so the outcome is unknown"),
            gettext(
                "Check the state of the device before you repeat it. Nothing is repeated by itself.",
            ),
        ),
        ErrorCode::Disconnected => (
            gettext("The bridge was disconnected"),
            gettext(
                "What was being done is not confirmed. Connect the bridge again and check its cable.",
            ),
        ),
        ErrorCode::NotRecorded => (
            gettext("The session could not be recorded"),
            gettext("Free some disk space. The details say whether something was sent."),
        ),
        ErrorCode::SessionOpen => (
            gettext("Another session is open"),
            gettext("Close it first."),
        ),
        ErrorCode::VoltageRequired => (
            gettext("The voltage of the circuit is missing"),
            gettext("Measure it and declare it. Nothing was sent."),
        ),
        ErrorCode::ConfirmationRequired => (
            gettext("This needs its own confirmation"),
            gettext("Read the details before you confirm it. Nothing was sent."),
        ),
        ErrorCode::BusFailure => (
            gettext("The bus or the device failed"),
            gettext(
                "Check the wiring and the connection of the bridge. The details say what happened.",
            ),
        ),
        ErrorCode::Internal => (
            gettext("Something unexpected failed"),
            gettext("Try again. If it repeats, report it with the details."),
        ),
    };
    (title, action)
}

/// The same for the radios and the network of the computer, which have no wires.
#[must_use]
pub fn error_of(error: &ApiError) -> (String, String) {
    let bus = error.bus.as_deref().unwrap_or_default();
    let is_bluetooth = bus.starts_with("bluetooth-");
    let is_network = ["network/", "wifi-"].iter().any(|own| bus.starts_with(own));
    if !is_bluetooth && !is_network {
        return self::error(error.code);
    }
    let advice = if is_bluetooth {
        gettext("Bring the device closer, and check that no other program is connected to it.")
    } else {
        gettext("Check the address, and that the device is on and in the same network.")
    };
    match error.code {
        ErrorCode::BusFailure => (gettext("It did not work"), advice),
        ErrorCode::NoResponse => (gettext("No response observed"), advice),
        ErrorCode::Disconnected => (gettext("The device disconnected"), advice),
        code => self::error(code),
    }
}

/// A kind of bus or network that people look for.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Protocol {
    I2c,
    Gpio,
    Adc,
    Uart,
    Can,
    Modbus,
    Spi,
    Logic,
    OneWire,
    Pwm,
    Infrared,
    Radio,
    Sensors,
    Lora,
}

impl Protocol {
    pub const ALL: [Self; 14] = [
        Self::I2c,
        Self::Uart,
        Self::Can,
        Self::Modbus,
        Self::Gpio,
        Self::Adc,
        Self::Spi,
        Self::Logic,
        Self::OneWire,
        Self::Pwm,
        Self::Infrared,
        Self::Radio,
        Self::Sensors,
        Self::Lora,
    ];

    /// The ones that a bus shows by itself, by its name in the API. Modbus and
    /// LoRa have to be looked for, since any serial port could have them.
    pub fn all_of_bus(protocol: &str) -> impl Iterator<Item = Self> {
        let all = Self::ALL.into_iter();
        all.filter(move |p| !matches!(p, Self::Modbus | Self::Lora) && p.bus() == Some(protocol))
    }

    /// The first one of a bus.
    #[must_use]
    pub fn of_bus(protocol: &str) -> Option<Self> {
        Self::all_of_bus(protocol).next()
    }

    /// Name in the API of the buses that offer it.
    #[must_use]
    pub fn bus(self) -> Option<&'static str> {
        match self {
            Self::I2c => Some("i2c"),
            Self::Gpio => Some("gpio"),
            Self::Adc => Some("adc"),
            Self::Uart | Self::Modbus | Self::Lora => Some("uart"),
            Self::Can => Some("can"),
            Self::Spi => Some("spi"),
            Self::Logic => Some("logic"),
            Self::OneWire => Some("onewire"),
            Self::Pwm => Some("pwm"),
            Self::Infrared => Some("ir"),
            Self::Radio | Self::Sensors => Some("radio"),
        }
    }

    /// The flag that must be on.
    #[must_use]
    pub fn flag(self) -> &'static str {
        match self {
            Self::Can => "can_listen",
            Self::Modbus => "modbus_read",
            Self::Logic => "logic_analyzer",
            // Only that board has it.
            Self::OneWire | Self::Pwm => "pico",
            Self::Infrared => "ir",
            Self::Radio => "radio_spectrum",
            Self::Sensors => "radio_sensors",
            Self::Lora => "lora_sensors",
            _ => "usb_bridges",
        }
    }

    #[must_use]
    pub fn name(self) -> String {
        match self {
            Self::I2c => "I2C".into(),
            Self::Gpio => "GPIO".into(),
            Self::Adc => gettext("Analog inputs"),
            Self::Uart => gettext("Serial port"),
            Self::Can => "CAN, J1939, ISOBUS".into(),
            Self::Modbus => "Modbus RTU".into(),
            Self::Spi => "SPI".into(),
            Self::Logic => gettext("Logic analyzer"),
            Self::OneWire => "1-Wire".into(),
            Self::Pwm => "PWM".into(),
            Self::Infrared => gettext("Infrared"),
            Self::Radio => gettext("Radio spectrum"),
            Self::Sensors => gettext("Radio sensors"),
            Self::Lora => gettext("LoRa sensors"),
        }
    }

    #[must_use]
    pub fn purpose(self) -> String {
        match self {
            Self::I2c => gettext("Sensors and memories on a board"),
            Self::Gpio => gettext("Relays, buttons and other on and off signals"),
            Self::Adc => gettext("Voltages of a sensor"),
            Self::Uart => gettext("Boot consoles, scales and other text devices"),
            Self::Can => gettext("Vehicles and agricultural machinery, only listening"),
            Self::Modbus => gettext("Meters, inverters and PLCs over RS-485"),
            Self::Spi => gettext("Flash memories"),
            Self::Logic => gettext("See the signals of a circuit and decode them"),
            Self::OneWire => gettext("DS18B20 thermometers"),
            Self::Pwm => gettext("Signals for servos, LEDs and motor drivers"),
            Self::Infrared => gettext("Buttons of remote controls"),
            Self::Radio => gettext("Which frequencies are in use here, only receiving"),
            Self::Sensors => gettext("Wireless thermometers, weather stations and tires"),
            Self::Lora => gettext("Far sensors of a Meshtastic mesh"),
        }
    }

    /// Which bridge to buy.
    #[must_use]
    pub fn bridges(self) -> String {
        match self {
            Self::I2c | Self::Gpio => gettext("Connect an MCP2221 or a CP2112."),
            Self::Adc => gettext("Connect an MCP2221."),
            Self::Uart => gettext(
                "Connect a serial adapter with an FTDI, CP210x, CH340 or MaxLinear chip, or an MCP2221.",
            ),
            Self::Can => {
                gettext("Connect a CAN adapter with candleLight or CANnectivity firmware.")
            }
            Self::Modbus => {
                gettext("Connect an RS-485 adapter with an FTDI, CP210x, CH340 or MaxLinear chip.")
            }
            Self::Spi => {
                gettext("Connect a programmer with a CH341A, or a CH347 with its kernel module.")
            }
            Self::Logic => gettext(
                "Connect a logic analyzer of 8 or 16 channels with an FX2 chip. It needs sigrok-cli.",
            ),
            Self::OneWire => gettext("Connect a Raspberry Pi Pico with its firmware."),
            Self::Pwm => gettext(
                "Connect a Raspberry Pi Pico with its firmware. It needs Linux 6.17 or newer.",
            ),
            Self::Infrared => gettext("Connect an eHome infrared transceiver."),
            Self::Radio => gettext("Connect an RTL-SDR receiver. It needs the package rtl-sdr."),
            Self::Sensors => {
                gettext("Connect an RTL-SDR receiver. It needs the packages rtl-sdr and rtl_433.")
            }
            Self::Lora => gettext(
                "Connect a LoRa board with the Meshtastic firmware and its antenna. It needs the \
                 package interpres-lora-reader.",
            ),
        }
    }

    #[must_use]
    pub fn icon(self) -> &'static str {
        match self {
            Self::I2c => "network-wired-symbolic",
            Self::Gpio => "system-shutdown-symbolic",
            Self::Adc => "power-profile-balanced-symbolic",
            Self::Uart => "utilities-terminal-symbolic",
            Self::Can => "network-transmit-receive-symbolic",
            Self::Modbus => "network-server-symbolic",
            Self::Spi => "media-flash-symbolic",
            Self::Logic => "view-reveal-symbolic",
            Self::OneWire => "weather-few-clouds-symbolic",
            Self::Pwm => "media-playlist-repeat-symbolic",
            Self::Infrared => "weather-clear-symbolic",
            Self::Radio => "network-cellular-signal-excellent-symbolic",
            Self::Sensors => "network-wireless-symbolic",
            Self::Lora => "network-cellular-symbolic",
        }
    }
}

/// A level that was declared, such as `3.3 V`.
#[must_use]
pub fn level(millivolts: u32) -> String {
    match millivolts {
        RS232_MV => "RS-232".into(),
        RS485_MV => "RS-485".into(),
        _ => volts(millivolts),
    }
}

fn volts(millivolts: u32) -> String {
    let volts = format!("{:.2}", f64::from(millivolts) / 1000.0);
    let volts = volts.trim_end_matches('0').trim_end_matches('.');
    format!("{volts} V")
}

/// What is known about the voltage of a circuit.
#[must_use]
pub fn voltage(check: Option<&VoltageCheck>) -> String {
    let Some(check) = check else {
        return gettext("Unknown");
    };
    let declared = level(check.declared_mv);
    if check.measured_mv == 0 {
        let text = if check.warning.is_empty() {
            gettext("{declared} declared, not measured")
        } else {
            gettext("{declared} declared. It is not known if the bridge supports it.")
        };
        return fill(&text, &[("declared", &declared)]);
    }
    let measured = volts(check.measured_mv);
    let values = [("declared", &*declared), ("measured", &*measured)];
    if check.warning.is_empty() {
        fill(
            &gettext("{declared} declared, {measured} measured"),
            &values,
        )
    } else {
        let text = gettext(
            "{declared} declared, but the bridge measures {measured}. Check the circuit before \
             you write.",
        );
        fill(&text, &values)
    }
}

/// A PWM signal in both ways: `1.5 ms every 20 ms (50 Hz, 7.5 %)`.
#[must_use]
pub fn signal(period_ns: u64, pulse_ns: u64) -> String {
    fill(
        &gettext("{pulse} every {period} ({frequency}, {duty})"),
        &[
            ("pulse", &pwm::time_text(pulse_ns)),
            ("period", &pwm::time_text(period_ns)),
            ("frequency", &pwm::frequency_text(period_ns)),
            ("duty", &pwm::duty_text(period_ns, pulse_ns)),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_replaced_once() {
        let text = fill("{a} and {b}, {c} {", &[("a", "{b}"), ("b", "2")]);
        assert_eq!(text, "{b} and 2, {c} {");
    }

    #[test]
    fn every_error_has_its_own_text() {
        let mut titles: Vec<_> = ErrorCode::ALL.map(|code| error(code).0).into();
        titles.sort();
        titles.dedup();
        assert_eq!(titles.len(), ErrorCode::ALL.len());
    }

    #[test]
    fn a_voltage_says_how_it_is_known() {
        let check = |declared_mv, measured_mv, warning: &str| VoltageCheck {
            declared_mv,
            measured_mv,
            warning: warning.into(),
        };
        assert_eq!(voltage(None), "Unknown");
        let shown = |check: &VoltageCheck| voltage(Some(check));
        assert_eq!(shown(&check(3300, 0, "")), "3.3 V declared, not measured");
        assert_eq!(
            shown(&check(RS485_MV, 0, "")),
            "RS-485 declared, not measured"
        );
        assert_eq!(
            shown(&check(5000, 4980, "")),
            "5 V declared, 4.98 V measured"
        );
        assert!(shown(&check(5000, 3300, "x")).contains("but the bridge measures 3.3 V"));
    }
}
