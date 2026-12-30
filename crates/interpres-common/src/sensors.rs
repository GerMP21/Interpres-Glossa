// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Radio sensors: what `rtl_433` prints, and the files of the sessions. It touches no
//! hardware.
//!
//! That program understands hundreds of devices, and many are not sensors: remote
//! controls, alarms and keys. Nothing that could identify or imitate those leaves here.

use std::io::{self, BufRead, Write};

use interpres_client::{RadioMessage, SensorKey, SensorReading, SensorSummary, SensorValue};
use jiff::{Timestamp, tz::TimeZone};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;

/// Fields that are a measurement, with their name and their unit here. The source is in
/// `crates/SOURCES.md`. A field that is not in this list is never shown.
pub const MEASUREMENTS: [(&str, &str, &str); 36] = [
    ("temperature_C", "temperature", "°C"),
    ("temperature_1_C", "temperature 1", "°C"),
    ("temperature_2_C", "temperature 2", "°C"),
    ("temperature_3_C", "temperature 3", "°C"),
    ("temperature_4_C", "temperature 4", "°C"),
    ("setpoint_C", "set temperature", "°C"),
    ("humidity", "humidity", "%"),
    ("humidity_1", "humidity 1", "%"),
    ("humidity_2", "humidity 2", "%"),
    ("moisture", "moisture", "%"),
    ("pressure_hPa", "pressure", "hPa"),
    ("pressure_kPa", "pressure", "kPa"),
    ("wind_avg_m_s", "wind", "m/s"),
    ("wind_avg_km_h", "wind", "km/h"),
    ("wind_max_m_s", "wind gust", "m/s"),
    ("wind_max_km_h", "wind gust", "km/h"),
    ("wind_dir_deg", "wind direction", "°"),
    ("rain_mm", "rain", "mm"),
    ("rain_rate_mm_h", "rain rate", "mm/h"),
    ("light_lux", "light", "lx"),
    ("light_klx", "light", "klx"),
    ("co2_ppm", "CO2", "ppm"),
    ("hcho_ppb", "formaldehyde", "ppb"),
    ("pm1_ug_m3", "PM1", "µg/m³"),
    ("pm2_5_ug_m3", "PM2.5", "µg/m³"),
    ("pm4_ug_m3", "PM4", "µg/m³"),
    ("pm10_ug_m3", "PM10", "µg/m³"),
    ("depth_cm", "depth", "cm"),
    ("volume_m3", "volume", "m³"),
    ("power_W", "power", "W"),
    ("energy_kWh", "energy", "kWh"),
    ("current_A", "current", "A"),
    ("current_1_A", "current 1", "A"),
    ("current_2_A", "current 2", "A"),
    ("current_3_A", "current 3", "A"),
    ("voltage_V", "voltage", "V"),
];

/// Fields of alarms, keys and remote controls. Some of them also measure something, and
/// they are not sensors for us anyway.
const PRIVATE: [&str; 13] = [
    "alarm",
    "code",
    "contact_open",
    "encrypted",
    "motion",
    "opened",
    "reed_open",
    "rolling",
    "secret_knock",
    "tamper",
    "Tamper",
    "triggered",
    "keyfob",
];

/// Longest name or identifier of a sensor.
const LONGEST: usize = 48;

/// A name or an identifier, which is a number or a text.
fn text(value: &Value) -> String {
    let text = match value {
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        _ => String::new(),
    };
    text.chars()
        .filter(|c| !c.is_control())
        .take(LONGEST)
        .collect()
}

/// Understands a message of `rtl_433`. Nothing is saved yet.
///
/// # Errors
///
/// Fails if it is not a message of it.
pub fn parse(line: &str) -> Result<RadioMessage, String> {
    let fields: serde_json::Map<String, Value> =
        serde_json::from_str(line).map_err(|_| "it is not a message".to_owned())?;
    let model = fields.get("model").map(text).unwrap_or_default();
    if model.is_empty() {
        return Err("it has no model".into());
    }
    let mut message = RadioMessage {
        level_db: fields.get("rssi").and_then(Value::as_f64),
        sensor: None,
    };
    if PRIVATE.iter().any(|name| fields.contains_key(*name)) {
        return Ok(message);
    }
    let mut values = Vec::new();
    for (field, name, unit) in MEASUREMENTS {
        let Some(value) = fields.get(field) else {
            continue;
        };
        let value = value.as_f64().filter(|value| value.is_finite());
        values.push(SensorValue {
            name: name.into(),
            value: value.ok_or_else(|| format!("{field} is not a number"))?,
            unit: unit.into(),
        });
    }
    if values.is_empty() {
        return Ok(message);
    }
    let battery = fields.get("battery_ok").and_then(Value::as_f64);
    let check = fields.get("mic").map(text);
    message.sensor = Some(SensorReading {
        key: SensorKey {
            model,
            id: fields.get("id").map(text).unwrap_or_default(),
            channel: fields.get("channel").map(text).unwrap_or_default(),
        },
        values,
        battery: battery.filter(|battery| (0.0..=1.0).contains(battery)),
        check: check.filter(|check| !check.is_empty()),
        saved: false,
    });
    Ok(message)
}

/// One line of a file.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Stored {
    /// When it arrived, with the offset of the zone.
    pub time: String,
    pub model: String,
    /// `null` if it sends none, as the next ones.
    pub id: Option<String>,
    pub channel: Option<String>,
    pub values: Vec<SensorValue>,
    pub battery: Option<f64>,
    pub check: Option<String>,
    pub level_db: Option<f64>,
}

/// Writes a message of a chosen sensor. Any other is not written.
///
/// # Errors
///
/// Fails if it cannot be written.
pub fn write(output: &mut impl Write, time_ns: u64, message: &RadioMessage) -> io::Result<()> {
    let Some(sensor) = message.sensor.as_ref().filter(|sensor| sensor.saved) else {
        return Ok(());
    };
    let time = Timestamp::from_nanosecond(time_ns.into()).map_err(io::Error::other)?;
    let time = time.to_zoned_datetime(TimeZone::system());
    let known = |text: &str| (!text.is_empty()).then(|| text.to_owned());
    let stored = Stored {
        time: time.strftime("%Y-%m-%dT%H:%M:%S%.6f%:z").to_string(),
        model: sensor.key.model.clone(),
        id: known(&sensor.key.id),
        channel: known(&sensor.key.channel),
        values: sensor.values.clone(),
        battery: sensor.battery,
        check: sensor.check.clone(),
        level_db: message.level_db,
    };
    let mut line = serde_json::to_vec(&stored)?;
    line.push(b'\n');
    output.write_all(&line)
}

/// Reads the whole lines of a file and gives each one. Returns the bytes until the end
/// of the last one: what follows was cut.
///
/// # Errors
///
/// Fails if it cannot be read or a whole line is not valid.
pub fn read(input: impl BufRead, each: impl FnMut(Stored)) -> io::Result<u64> {
    read_lines(input, "sensors", each)
}

/// The same for the lines of any file, with what it is of for the errors.
pub(crate) fn read_lines<T: DeserializeOwned>(
    mut input: impl BufRead,
    what: &str,
    mut each: impl FnMut(T),
) -> io::Result<u64> {
    // Longer than any line that this program writes.
    const LONGEST: u64 = 64 * 1024;
    let mut line = String::new();
    let mut whole = 0;
    for number in 1.. {
        line.clear();
        io::Read::take(&mut input, LONGEST).read_line(&mut line)?;
        if !line.ends_with('\n') {
            break;
        }
        let stored = serde_json::from_str(&line).map_err(|_| {
            let message = format!("line {number} of the {what} is not valid");
            io::Error::new(io::ErrorKind::InvalidData, message)
        })?;
        whole += line.len() as u64;
        each(stored);
    }
    Ok(whole)
}

/// Takes a message of a chosen sensor into account.
pub fn summarize(sensors: &mut Vec<SensorSummary>, reading: &SensorReading) {
    let place = sensors.iter().position(|own| own.key == reading.key);
    let place = place.unwrap_or_else(|| {
        sensors.push(SensorSummary {
            key: reading.key.clone(),
            ..SensorSummary::default()
        });
        sensors.len() - 1
    });
    let Some(own) = sensors.get_mut(place) else {
        return;
    };
    own.messages = own.messages.saturating_add(1);
    own.unverified += u32::from(reading.check.is_none());
    for new in &reading.values {
        keep(&mut own.first, new, |_| false);
        keep(&mut own.last, new, |_| true);
        keep(&mut own.lowest, new, |old| new.value < old);
        keep(&mut own.highest, new, |old| new.value > old);
    }
}

/// Adds a value, or puts it in the place of the old one if that is what is wanted.
pub(crate) fn keep(
    values: &mut Vec<SensorValue>,
    new: &SensorValue,
    replaces: impl Fn(f64) -> bool,
) {
    let old = values
        .iter_mut()
        .find(|own| own.name == new.name && own.unit == new.unit);
    match old {
        Some(old) if replaces(old.value) => old.value = new.value,
        Some(_) => {}
        None => values.push(new.clone()),
    }
}

/// A value with its unit, for people.
#[must_use]
pub fn value_text(value: &SensorValue) -> String {
    let space = if value.unit == "°" { "" } else { " " };
    // The decimals that the sensor gives, without the noise of a conversion.
    let number = (value.value * 1000.0).round() / 1000.0;
    format!("{number}{space}{}", value.unit)
}

/// Model, identifier and channel, for people.
#[must_use]
pub fn key_text(key: &SensorKey) -> String {
    let mut text = key.model.clone();
    for (part, sign) in [(&key.id, "/"), (&key.channel, ":")] {
        if !part.is_empty() {
            text.push_str(sign);
            text.push_str(part);
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Made by us with `rtl_433 -y`, from values that we chose.
    const THERMOMETER: &str = r#"{"time" : "1798327458", "protocol" : 19, "model" : "Nexus-TH", "id" : 92, "channel" : 1, "battery_ok" : 1, "temperature_C" : 21.200, "humidity" : 40, "mod" : "ASK", "freq" : 0.000, "rssi" : -3.500, "snr" : 0.000, "noise" : 0.000}"#;

    fn sensor(line: &str) -> SensorReading {
        parse(line).expect("it is valid").sensor.expect("a sensor")
    }

    #[test]
    fn a_thermometer_is_understood() {
        let message = parse(THERMOMETER).expect("it is valid");
        assert_eq!(message.level_db, Some(-3.5));
        let sensor = message.sensor.expect("it measures");
        assert_eq!(key_text(&sensor.key), "Nexus-TH/92:1");
        let values: Vec<_> = sensor.values.iter().map(value_text).collect();
        assert_eq!(values, ["21.2 °C", "40 %"]);
        assert_eq!((sensor.battery, sensor.check), (Some(1.0), None));
        assert!(!sensor.saved);
    }

    #[test]
    fn what_is_missing_is_not_invented() {
        let sensor = sensor(r#"{"model":"A","id":"b7","mic":"CRC","humidity":40}"#);
        assert_eq!(sensor.battery, None);
        assert_eq!(sensor.check.as_deref(), Some("CRC"));
        assert_eq!(
            (sensor.key.id.as_str(), sensor.key.channel.as_str()),
            ("b7", "")
        );
    }

    #[test]
    fn every_measurement_is_understood_and_none_is_repeated() {
        for (place, (field, name, unit)) in MEASUREMENTS.iter().enumerate() {
            let own = sensor(&format!(r#"{{"model":"A","{field}":1.5}}"#));
            let value = &own.values[0];
            assert_eq!((value.name.as_str(), value.unit.as_str()), (*name, *unit));
            let others = &MEASUREMENTS[place + 1..];
            assert!(
                others
                    .iter()
                    .all(|other| (other.1, other.2) != (*name, *unit))
            );
        }
    }

    #[test]
    fn nothing_is_said_of_what_is_not_a_sensor() {
        for line in [
            r#"{"model":"Gate","id":1234,"code":"a1b2c3","button":2,"rssi":-1.0}"#,
            r#"{"model":"Remote","id":1234,"cmd":7,"rssi":-1.0}"#,
            // An alarm that also measures.
            r#"{"model":"Door","id":1234,"contact_open":1,"temperature_C":20,"rssi":-1.0}"#,
        ] {
            let message = parse(line).expect("it is valid");
            let said = String::from_utf8(message.encode()).expect("text");
            assert_eq!(said, r#"{"level_db":-1.0,"sensor":null}"#);
        }
        // Fields that nobody described are not shown either.
        let other = parse(r#"{"model":"A","temperature_C":1,"serial":"secret"}"#);
        let said = String::from_utf8(other.expect("it is valid").encode()).expect("text");
        assert!(
            !said.contains("secret") && !said.contains("serial"),
            "{said}"
        );
    }

    #[test]
    fn what_is_not_a_message_is_rejected() {
        let cut = &THERMOMETER[..100];
        for line in [
            "",
            cut,
            "[1]",
            r#"{"temperature_C":1}"#,
            r#"{"model":"A","temperature_C":"warm"}"#,
            r#"{"model":"A","temperature_C":null}"#,
            r#"{"model":"A","temperature_C":1e999}"#,
        ] {
            assert!(parse(line).is_err(), "{line}");
        }
        let long = format!(r#"{{"model":"{}","humidity":1}}"#, "\\u0007A".repeat(200));
        assert_eq!(sensor(&long).key.model, "A".repeat(LONGEST));
    }

    #[test]
    fn only_a_chosen_sensor_is_written() {
        let mut message = parse(THERMOMETER).expect("it is valid");
        let mut file = Vec::new();
        write(&mut file, 1_798_327_458_000_000_000, &message).expect("it is written");
        assert!(file.is_empty());
        if let Some(sensor) = &mut message.sensor {
            sensor.saved = true;
        }
        for _ in 0..2 {
            write(&mut file, 1_798_327_458_000_000_000, &message).expect("it is written");
        }
        let half = file.len() / 2;
        let mut stored = Vec::new();
        // The second one is cut.
        let whole = read(&file[..file.len() - 5], |own| stored.push(own));
        assert_eq!(whole.expect("it is valid"), half as u64);
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].id.as_deref(), Some("92"));
        assert_eq!(stored[0].values[0].value, 21.2);
        file[3] = b'!';
        assert!(read(&file[..], |_| {}).is_err());
    }

    #[test]
    fn a_summary_has_the_limits_of_each_value() {
        let mut sensors = Vec::new();
        for (value, check) in [("5", "CRC"), ("-2", "CRC"), ("9", ""), ("7", "CRC")] {
            let line = format!(r#"{{"model":"A","temperature_C":{value},"mic":"{check}"}}"#);
            summarize(&mut sensors, &sensor(&line));
        }
        let own = &sensors[0];
        assert_eq!((sensors.len(), own.messages, own.unverified), (1, 4, 1));
        let numbers = [&own.first, &own.last, &own.lowest, &own.highest].map(|v| v[0].value);
        assert_eq!(numbers, [5.0, 7.0, -2.0, 9.0]);
    }
}
