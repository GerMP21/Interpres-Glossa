// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Signals in dBm from the kernel, which gives them to any program through the netlink
//! interface nl80211. Only two questions exist here, and both only read.

use std::{io, time::Duration};

use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    net::{
        AddressFamily, RecvFlags, SendFlags, SocketFlags, SocketType, bind,
        netlink::{self, SocketAddrNetlink},
        recv, send, socket_with,
    },
};

use super::Signal;

// Numbers of `linux/netlink.h`, `linux/genetlink.h` and `linux/nl80211.h`.
const REQUEST: u16 = 0x1;
const DUMP: u16 = 0x300;
const ERROR: u16 = 2;
const DONE: u16 = 3;
const CONTROL: u16 = 16;
const GET_FAMILY: u8 = 3;
const FAMILY_ID: u16 = 1;
const FAMILY_NAME: u16 = 2;
const GET_STATION: u8 = 17;
const GET_SCAN: u8 = 32;
const IFINDEX: u16 = 3;
const MAC: u16 = 6;
const STATION: u16 = 21;
const STATION_INACTIVE: u16 = 1;
const STATION_SIGNAL: u16 = 7;
const BSS: u16 = 47;
const BSS_BSSID: u16 = 1;
const BSS_SIGNAL: u16 = 7;
const BSS_AGE: u16 = 10;
/// The two upper bits of the type of an attribute are flags.
const TYPE_MASK: u16 = 0x3fff;

const ANSWER: Duration = Duration::from_secs(1);

/// The signals that an interface knows. A driver without them, or an interface that is
/// not `WiFi`, gives none.
#[must_use]
pub fn signals(interface: &str) -> Vec<Signal> {
    read(interface).unwrap_or_default()
}

fn read(interface: &str) -> io::Result<Vec<Signal>> {
    let index = std::fs::read_to_string(format!("/sys/class/net/{interface}/ifindex"))?;
    let index: u32 = index.trim().parse().map_err(io::Error::other)?;
    let socket = socket_with(
        AddressFamily::NETLINK,
        SocketType::RAW,
        SocketFlags::CLOEXEC,
        Some(netlink::GENERIC),
    )?;
    bind(&socket, &SocketAddrNetlink::new(0, 0))?;
    let ask = |kind, flags, command, attribute: &[u8]| -> io::Result<Vec<Vec<u8>>> {
        let message = message(kind, flags, command, attribute);
        send(&socket, &message, SendFlags::empty())?;
        let mut answers = Vec::new();
        loop {
            let wait = Timespec {
                tv_sec: i64::try_from(ANSWER.as_secs()).unwrap_or(1),
                tv_nsec: 0,
            };
            let mut ready = [PollFd::new(&socket, PollFlags::IN)];
            if poll(&mut ready, Some(&wait))? == 0 {
                return Err(io::ErrorKind::TimedOut.into());
            }
            let mut buffer = vec![0; 65536];
            let (length, _) = recv(&socket, &mut buffer[..], RecvFlags::empty())?;
            if messages(&buffer[..length], &mut answers)? {
                return Ok(answers);
            }
        }
    };
    let name = attribute(FAMILY_NAME, b"nl80211\0");
    let family = ask(CONTROL, REQUEST, GET_FAMILY, &name)?;
    let family = family.first().and_then(|answer| {
        let id = find(answer, FAMILY_ID)?;
        Some(u16::from_ne_bytes(id.try_into().ok()?))
    });
    let family = family.ok_or(io::ErrorKind::NotFound)?;
    let index = attribute(IFINDEX, &index.to_ne_bytes());
    // First the connected one, which is measured with every packet.
    let stations = ask(family, REQUEST | DUMP, GET_STATION, &index).unwrap_or_default();
    let mut signals: Vec<_> = stations.iter().filter_map(|a| station(a)).collect();
    let heard = ask(family, REQUEST | DUMP, GET_SCAN, &index)?;
    signals.extend(heard.iter().filter_map(|a| access_point(a)));
    Ok(signals)
}

fn attribute(kind: u16, value: &[u8]) -> Vec<u8> {
    let length = u16::try_from(4 + value.len()).unwrap_or(u16::MAX);
    let mut bytes = [length.to_ne_bytes(), kind.to_ne_bytes()].concat();
    bytes.extend(value);
    bytes.resize(bytes.len().next_multiple_of(4), 0);
    bytes
}

fn message(kind: u16, flags: u16, command: u8, attributes: &[u8]) -> Vec<u8> {
    let length = u32::try_from(20 + attributes.len()).unwrap_or(u32::MAX);
    let mut bytes = length.to_ne_bytes().to_vec();
    bytes.extend(kind.to_ne_bytes());
    bytes.extend(flags.to_ne_bytes());
    // Sequence, port, command, version and a reserved field.
    bytes.extend([1, 0, 0, 0, 0, 0, 0, 0, command, 1, 0, 0]);
    bytes.extend(attributes);
    bytes
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    let bytes = bytes.get(at..at + 2)?;
    Some(u16::from_ne_bytes(bytes.try_into().ok()?))
}

fn u32_of(bytes: &[u8]) -> Option<u32> {
    Some(u32::from_ne_bytes(bytes.try_into().ok()?))
}

/// Separates the messages of a packet and keeps their attributes. Returns whether the
/// answer is complete.
fn messages(mut packet: &[u8], answers: &mut Vec<Vec<u8>>) -> io::Result<bool> {
    const MULTIPLE: u16 = 0x2;
    let mut complete = true;
    while packet.len() >= 16 {
        let broken = || io::Error::from(io::ErrorKind::InvalidData);
        let length = packet.get(..4).and_then(u32_of).ok_or_else(broken)?;
        let length = usize::try_from(length).map_err(io::Error::other)?;
        let message = packet.get(16..length).ok_or_else(broken)?;
        let kind = u16_at(packet, 4).ok_or_else(broken)?;
        let flags = u16_at(packet, 6).ok_or_else(broken)?;
        match kind {
            DONE => return Ok(true),
            ERROR => {
                let code = message.get(..4).and_then(u32_of).ok_or_else(broken)?;
                let code = code.cast_signed();
                if code != 0 {
                    return Err(io::Error::from_raw_os_error(-code));
                }
                return Ok(true);
            }
            _ => answers.push(message.get(4..).ok_or_else(broken)?.into()),
        }
        complete = flags & MULTIPLE == 0;
        packet = packet.get(length.next_multiple_of(4)..).unwrap_or_default();
    }
    Ok(complete)
}

/// The value of an attribute, if it is there and complete.
fn find(mut attributes: &[u8], kind: u16) -> Option<&[u8]> {
    loop {
        let length = usize::from(u16_at(attributes, 0)?);
        let value = attributes.get(4..length)?;
        if u16_at(attributes, 2)? & TYPE_MASK == kind {
            return Some(value);
        }
        attributes = attributes.get(length.next_multiple_of(4)..)?;
    }
}

fn station(answer: &[u8]) -> Option<Signal> {
    let information = find(answer, STATION)?;
    let [dbm] = *find(information, STATION_SIGNAL)? else {
        return None;
    };
    Some(Signal {
        bssid: find(answer, MAC)?.try_into().ok()?,
        dbm: dbm.cast_signed().into(),
        age_ms: find(information, STATION_INACTIVE).and_then(u32_of)?,
    })
}

fn access_point(answer: &[u8]) -> Option<Signal> {
    let bss = find(answer, BSS)?;
    // In hundredths of dBm. Some drivers only have a value without a unit, which is
    // another attribute.
    let signal = find(bss, BSS_SIGNAL).and_then(u32_of)?.cast_signed();
    Some(Signal {
        bssid: find(bss, BSS_BSSID)?.try_into().ok()?,
        dbm: i16::try_from(signal / 100).ok()?,
        age_ms: find(bss, BSS_AGE).and_then(u32_of)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const BSSID: [u8; 6] = [2, 0, 0, 0, 0, 1];

    fn bss(signal: Option<i32>) -> Vec<u8> {
        let mut inner = attribute(BSS_BSSID, &BSSID);
        if let Some(signal) = signal {
            inner.extend(attribute(BSS_SIGNAL, &signal.to_ne_bytes()));
        }
        inner.extend(attribute(BSS_AGE, &1500_u32.to_ne_bytes()));
        let mut all = attribute(IFINDEX, &3_u32.to_ne_bytes());
        // Nested attributes can have a flag in their type.
        all.extend(attribute(BSS | 0x8000, &inner));
        all
    }

    #[test]
    fn a_signal_is_only_read_if_it_has_a_unit() {
        let expected = Signal {
            bssid: BSSID,
            dbm: -61,
            age_ms: 1500,
        };
        assert_eq!(access_point(&bss(Some(-6100))), Some(expected));
        assert_eq!(access_point(&bss(None)), None);
        let mut inner = attribute(STATION_INACTIVE, &7_u32.to_ne_bytes());
        inner.extend(attribute(STATION_SIGNAL, &[(-35_i8).cast_unsigned()]));
        let mut all = attribute(MAC, &BSSID);
        all.extend(attribute(STATION, &inner));
        let expected = Signal {
            bssid: BSSID,
            dbm: -35,
            age_ms: 7,
        };
        assert_eq!(station(&all), Some(expected));
    }

    #[test]
    fn answers_are_separated_and_incomplete_ones_refused() {
        let mut answers = Vec::new();
        let one = message(20, 0x2, GET_SCAN, &bss(Some(-6100)));
        let two = [one.clone(), one.clone()].concat();
        assert!(!messages(&two, &mut answers).expect("complete"));
        assert_eq!(answers.len(), 2);
        assert!(access_point(&answers[1]).is_some());
        let end = message(DONE, 0x2, 0, &[]);
        assert!(messages(&end, &mut answers).expect("complete"));
        for cut in 16..one.len() {
            assert!(messages(&one[..cut], &mut answers).is_err(), "{cut}");
        }
        let mut refused = message(ERROR, 0, 0, &[]);
        refused[16..20].copy_from_slice(&(-1_i32).to_ne_bytes());
        let error = messages(&refused, &mut answers).expect_err("refused");
        assert_eq!(error.raw_os_error(), Some(1));
        let whole = bss(Some(-6100));
        for cut in 0..whole.len() {
            assert_eq!(access_point(&whole[..cut]), None, "{cut}");
        }
    }

    #[test]
    fn something_that_is_not_wifi_has_no_signals() {
        assert!(signals("lo").is_empty());
        assert!(signals("nothing").is_empty());
    }
}
