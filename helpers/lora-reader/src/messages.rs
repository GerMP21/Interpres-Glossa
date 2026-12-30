// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-FileCopyrightText: Meshtastic contributors
// SPDX-License-Identifier: GPL-3.0-only

//! The parts of the messages of Meshtastic that are read, with the numbers and the
//! names of <https://github.com/meshtastic/protobufs>, version 2.8.4. What is not here,
//! such as keys, positions and texts, is not even looked at.

use crate::wire::{Damaged, Value, fields};

/// Something that a board said.
#[derive(Clone, Debug, PartialEq)]
pub enum Said {
    /// Its own number.
    Own(u32),
    /// Who a node says that it is.
    Name(u32, String),
    Role(String),
    Lora(Lora),
    Firmware(String),
    /// The end of its state, with the number of the order.
    Complete(u32),
    Restarted,
    Packet(Packet),
    /// Anything that is not used here.
    Other,
}

/// Settings of the radio.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lora {
    /// Nothing if nobody chose one.
    pub region: Option<String>,
    /// Nothing if the next three were chosen by hand.
    pub preset: Option<String>,
    pub bandwidth_khz: Option<u32>,
    pub spread_factor: Option<u32>,
    pub coding_rate: Option<u32>,
    /// Nothing if the board calculates it.
    pub slot: Option<u32>,
    /// Instead of the one of the region.
    pub frequency_mhz: Option<f32>,
    pub transmits: bool,
}

/// A message that arrived from the mesh, or that the board made about itself.
#[derive(Clone, Debug, PartialEq)]
pub struct Packet {
    pub from: u32,
    /// Nodes that repeated it, or nothing if it does not say it.
    pub hops: Option<u32>,
    pub through_internet: bool,
    /// Level in dBm, and over the noise in dB. Missing if the radio did not receive it.
    pub signal: Option<(i32, f32)>,
    /// Seconds since 1970 when the board received it, if it has a clock.
    pub time: Option<u32>,
    pub content: Content,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Content {
    Telemetry(Vec<Measured>),
    Name(String),
    Other,
}

/// Name, value and unit.
pub type Measured = (&'static str, f32, &'static str);

const TELEMETRY: u32 = 67;
const NODE_INFO: u32 = 4;
/// Longest name of a node, in characters.
const LONGEST: usize = 40;

const REGIONS: [&str; 38] = [
    "UNSET",
    "US",
    "EU_433",
    "EU_868",
    "CN",
    "JP",
    "ANZ",
    "KR",
    "TW",
    "RU",
    "IN",
    "NZ_865",
    "TH",
    "LORA_24",
    "UA_433",
    "UA_868",
    "MY_433",
    "MY_919",
    "SG_923",
    "PH_433",
    "PH_868",
    "PH_915",
    "ANZ_433",
    "KZ_433",
    "KZ_863",
    "NP_865",
    "BR_902",
    "ITU1_2M",
    "ITU2_2M",
    "EU_866",
    "EU_874",
    "EU_917",
    "EU_N_868",
    "ITU3_2M",
    "ITU1_70CM",
    "ITU2_70CM",
    "ITU3_70CM",
    "ITU2_125CM",
];
const PRESETS: [&str; 17] = [
    "LONG_FAST",
    "LONG_SLOW",
    "VERY_LONG_SLOW",
    "MEDIUM_SLOW",
    "MEDIUM_FAST",
    "SHORT_SLOW",
    "SHORT_FAST",
    "LONG_MODERATE",
    "SHORT_TURBO",
    "LONG_TURBO",
    "LITE_FAST",
    "LITE_SLOW",
    "NARROW_FAST",
    "NARROW_SLOW",
    "TINY_FAST",
    "TINY_SLOW",
    "MEDIUM_TURBO",
];
const ROLES: [&str; 13] = [
    "CLIENT",
    "CLIENT_MUTE",
    "ROUTER",
    "ROUTER_CLIENT",
    "REPEATER",
    "TRACKER",
    "SENSOR",
    "TAK",
    "CLIENT_HIDDEN",
    "LOST_AND_FOUND",
    "TAK_TRACKER",
    "ROUTER_LATE",
    "CLIENT_BASE",
];

/// A later version can have more than these.
fn name(names: &[&str], number: u32) -> String {
    let known = usize::try_from(number).ok().and_then(|n| names.get(n));
    known.map_or_else(|| format!("number {number}"), |name| (*name).to_owned())
}

fn text(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    let clean = text.chars().filter(|c| !c.is_control());
    clean.take(LONGEST).collect()
}

/// Understands a `FromRadio`.
///
/// # Errors
///
/// Fails if any part that is read is damaged.
pub fn understand(bytes: &[u8]) -> Result<Said, Damaged> {
    let mut said = Said::Other;
    for (field, value) in fields(bytes)? {
        said = match field {
            2 => Said::Packet(packet(value.bytes()?)?),
            3 => own(value.bytes()?)?,
            4 => node(value.bytes()?)?,
            5 => settings(value.bytes()?)?,
            7 => Said::Complete(value.small()?),
            8 if value.number()? != 0 => Said::Restarted,
            13 => metadata(value.bytes()?)?,
            _ => continue,
        };
    }
    Ok(said)
}

fn own(bytes: &[u8]) -> Result<Said, Damaged> {
    let mut number = 0;
    for (field, value) in fields(bytes)? {
        if field == 1 {
            number = value.small()?;
        }
    }
    Ok(Said::Own(number))
}

fn metadata(bytes: &[u8]) -> Result<Said, Damaged> {
    let mut version = String::new();
    for (field, value) in fields(bytes)? {
        if field == 1 {
            version = text(value.bytes()?);
        }
    }
    Ok(Said::Firmware(version))
}

/// The long name of a `User`, or the short one.
fn user(bytes: &[u8]) -> Result<String, Damaged> {
    let (mut long, mut short) = (String::new(), String::new());
    for (field, value) in fields(bytes)? {
        match field {
            2 => long = text(value.bytes()?),
            3 => short = text(value.bytes()?),
            _ => {}
        }
    }
    Ok(if long.is_empty() { short } else { long })
}

fn node(bytes: &[u8]) -> Result<Said, Damaged> {
    let (mut number, mut name) = (0, String::new());
    for (field, value) in fields(bytes)? {
        match field {
            1 => number = value.small()?,
            2 => name = user(value.bytes()?)?,
            _ => {}
        }
    }
    Ok(Said::Name(number, name))
}

fn settings(bytes: &[u8]) -> Result<Said, Damaged> {
    let mut said = Said::Other;
    for (field, value) in fields(bytes)? {
        match field {
            1 => {
                let mut role = 0;
                for (field, value) in fields(value.bytes()?)? {
                    if field == 1 {
                        role = value.small()?;
                    }
                }
                said = Said::Role(name(&ROLES, role));
            }
            6 => said = Said::Lora(lora(value.bytes()?)?),
            // Among them are the keys.
            _ => {}
        }
    }
    Ok(said)
}

fn lora(bytes: &[u8]) -> Result<Lora, Damaged> {
    // A value of 0 is not sent.
    let (mut uses_preset, mut preset, mut region) = (false, 0, 0);
    let mut lora = Lora::default();
    for (field, value) in fields(bytes)? {
        match field {
            1 => uses_preset = value.number()? != 0,
            2 => preset = value.small()?,
            3 => lora.bandwidth_khz = Some(value.small()?),
            4 => lora.spread_factor = Some(value.small()?),
            5 => lora.coding_rate = Some(value.small()?),
            7 => region = value.small()?,
            9 => lora.transmits = value.number()? != 0,
            11 => lora.slot = Some(value.small()?).filter(|slot| *slot != 0),
            14 => lora.frequency_mhz = Some(value.float()?).filter(|f| f.is_normal()),
            _ => {}
        }
    }
    lora.region = (region != 0).then(|| name(&REGIONS, region));
    if uses_preset {
        lora.preset = Some(name(&PRESETS, preset));
        (lora.bandwidth_khz, lora.spread_factor, lora.coding_rate) = (None, None, None);
    }
    Ok(lora)
}

fn packet(bytes: &[u8]) -> Result<Packet, Damaged> {
    let (mut limit, mut start) = (0, 0);
    let (mut level, mut noise) = (None, 0.0);
    let mut packet = Packet {
        from: 0,
        hops: None,
        through_internet: false,
        signal: None,
        time: None,
        // What is not decrypted stays like this.
        content: Content::Other,
    };
    for (field, value) in fields(bytes)? {
        match field {
            1 => packet.from = value.fixed32()?,
            4 => packet.content = content(value.bytes()?)?,
            7 => packet.time = Some(value.fixed32()?).filter(|time| *time != 0),
            8 => noise = value.float()?,
            9 => limit = value.small()?,
            // A negative number takes 64 bits.
            #[allow(clippy::cast_possible_truncation, reason = "it is how it is sent")]
            12 => level = Some(value.number()? as i32),
            14 => packet.through_internet = value.number()? != 0,
            15 => start = value.small()?,
            _ => {}
        }
    }
    // An old firmware does not send the start, so 0 says nothing.
    packet.hops = (start > 0).then(|| start.checked_sub(limit)).flatten();
    packet.signal = level
        .map(|level| (level, noise))
        .filter(|_| noise.is_finite());
    Ok(packet)
}

fn content(bytes: &[u8]) -> Result<Content, Damaged> {
    let (mut port, mut payload) = (0, &[][..]);
    for (field, value) in fields(bytes)? {
        match field {
            1 => port = value.small()?,
            2 => payload = value.bytes()?,
            _ => {}
        }
    }
    Ok(match port {
        TELEMETRY => telemetry(payload)?,
        NODE_INFO => Content::Name(user(payload)?),
        _ => Content::Other,
    })
}

type Known = (u32, &'static str, &'static str);

const ENVIRONMENT: [Known; 5] = [
    (1, "temperature", "°C"),
    (2, "humidity", "%"),
    (3, "pressure", "hPa"),
    (5, "voltage", "V"),
    (6, "current", "mA"),
];
/// The other five channels are not sent any more.
const POWER: [Known; 6] = [
    (1, "voltage 1", "V"),
    (2, "current 1", "mA"),
    (3, "voltage 2", "V"),
    (4, "current 2", "mA"),
    (5, "voltage 3", "V"),
    (6, "current 3", "mA"),
];

fn telemetry(bytes: &[u8]) -> Result<Content, Damaged> {
    let mut measured = Vec::new();
    for (field, value) in fields(bytes)? {
        match field {
            2 => measured = device(value.bytes()?)?,
            3 => measured = floats(&ENVIRONMENT, value.bytes()?)?,
            5 => measured = floats(&POWER, value.bytes()?)?,
            _ => {}
        }
    }
    // Such as statistics of the mesh.
    if measured.is_empty() {
        return Ok(Content::Other);
    }
    Ok(Content::Telemetry(measured))
}

fn floats(known: &[Known], bytes: &[u8]) -> Result<Vec<Measured>, Damaged> {
    let mut measured = Vec::new();
    for (field, value) in fields(bytes)? {
        if let Some((_, name, unit)) = known.iter().find(|own| own.0 == field) {
            let value = value.float()?;
            // A sensor that fails gives something that is not a number.
            if value.is_finite() {
                measured.push((*name, value, *unit));
            }
        }
    }
    Ok(measured)
}

fn device(bytes: &[u8]) -> Result<Vec<Measured>, Damaged> {
    let mut measured = Vec::new();
    for (field, value) in fields(bytes)? {
        match (field, value) {
            (1, _) => {
                // Over 100 it has another supply, and it says nothing of the battery.
                if let Ok(level @ 0..=100) = u16::try_from(value.small()?) {
                    measured.push(("battery", f32::from(level), "%"));
                }
            }
            (2, Value::Fixed32(_)) => {
                let value = value.float()?;
                if value.is_finite() {
                    measured.push(("supply voltage", value, "V"));
                }
            }
            (2, _) => return Err(Damaged),
            _ => {}
        }
    }
    Ok(measured)
}
