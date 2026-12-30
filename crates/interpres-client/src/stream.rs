// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Live data. Each packet of the socket holds complete records, described in
//! `docs/stream.md`.

use std::os::{fd::OwnedFd, unix::net};

use serde::{Deserialize, Serialize};
use tokio::net::UnixDatagram;

use crate::{ApiError, ErrorCode, LoraBoard, SensorKey, SensorValue, Version};

/// Version of the format.
pub const STREAM_VERSION: Version = Version { major: 1, minor: 0 };
/// Largest packet.
pub const MAX_PACKET: usize = 128 * 1024;
/// Largest data of one record, except for [`StreamKind::Network`] and
/// [`StreamKind::Spectrum`].
pub const MAX_DATA: usize = 32 * 1024;

const MAGIC: &[u8; 4] = b"IPRS";
/// Bytes before the content of a record: its type and the length of the content.
const HEADER: usize = 8;

const HELLO: u32 = 1;
const DATA: u32 = 2;
const LOSS: u32 = 3;
const END: u32 = 4;
const ERRORS: u32 = 5;

/// What the data of a stream is.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StreamKind {
    /// Bytes as they arrived.
    Bytes,
    /// One CAN frame per record.
    CanFrames,
    /// One complete message per record, which can be empty.
    Messages,
    /// One [`NetworkRecord`] per record.
    Network,
    /// One [`SpectrumSweep`] per record.
    Spectrum,
    /// One [`RadioMessage`] per record.
    RadioSensors,
    /// One [`EdgeRecord`] per record.
    Edges,
    /// One [`LoraMessage`] per record.
    LoraSensors,
}

impl StreamKind {
    fn number(self) -> u32 {
        match self {
            Self::Bytes => 1,
            Self::CanFrames => 2,
            Self::Messages => 3,
            Self::Network => 4,
            Self::Spectrum => 5,
            Self::RadioSensors => 6,
            Self::Edges => 7,
            Self::LoraSensors => 8,
        }
    }
}

/// What happened in a port or a connection.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NetworkEvent {
    /// A TCP connection opened.
    Opened,
    /// A whole datagram of UDP, or a block of TCP, which is not a message.
    Data,
    /// The other end closed the connection.
    Closed,
    /// The connection failed. The data is the reason.
    Failed,
}

/// The data of a stream of a port or a connection.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NetworkRecord {
    /// What happened.
    pub event: NetworkEvent,
    /// Address and port of the other end.
    pub source: String,
    /// What travelled, if anything did.
    pub data: Vec<u8>,
}

impl NetworkRecord {
    /// The bytes of the record.
    ///
    /// # Panics
    ///
    /// Panics if the source has more than 255 bytes, which no address has.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let event = match self.event {
            NetworkEvent::Opened => 0,
            NetworkEvent::Data => 1,
            NetworkEvent::Closed => 2,
            NetworkEvent::Failed => 3,
        };
        let length = u8::try_from(self.source.len()).expect("addresses are short");
        let mut bytes = vec![event, length];
        bytes.extend(self.source.as_bytes());
        bytes.extend(&self.data);
        bytes
    }

    /// Nothing if the bytes are not a record.
    #[must_use]
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        let [event, length, rest @ ..] = bytes else {
            return None;
        };
        let (source, data) = rest.split_at_checked((*length).into())?;
        Some(Self {
            event: match event {
                0 => NetworkEvent::Opened,
                1 => NetworkEvent::Data,
                2 => NetworkEvent::Closed,
                3 => NetworkEvent::Failed,
                _ => return None,
            },
            source: String::from_utf8(source.into()).ok()?,
            data: data.into(),
        })
    }
}

/// What happened in the lines that are watched.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EdgeEvent {
    /// A line went from high to low.
    Falling,
    /// A line went from low to high.
    Rising,
    /// The bridge had no room for some edges since the last record like this one. It says
    /// neither how many nor of which line.
    BridgeLost,
}

/// The data of a stream of edges. The time of its record is when the edge reached the
/// computer, not when it happened, so it is not good to measure.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EdgeRecord {
    /// What happened.
    pub event: EdgeEvent,
    /// Number of the line, or 0 for [`EdgeEvent::BridgeLost`], which is of all of them.
    pub line: u32,
    /// Edges of this line that Linux dropped just before this one. For
    /// [`EdgeEvent::BridgeLost`], how many times it happened.
    pub lost: u64,
}

impl EdgeRecord {
    /// As the data of a stream.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut data = vec![match self.event {
            EdgeEvent::Falling => 0,
            EdgeEvent::Rising => 1,
            EdgeEvent::BridgeLost => 2,
        }];
        data.extend(self.line.to_le_bytes());
        data.extend(self.lost.to_le_bytes());
        data
    }

    /// Nothing if the bytes are not a record.
    #[must_use]
    pub fn decode(data: &[u8]) -> Option<Self> {
        let mut content = Content(data);
        Some(Self {
            event: match content.take::<1>().ok()? {
                [0] => EdgeEvent::Falling,
                [1] => EdgeEvent::Rising,
                [2] => EdgeEvent::BridgeLost,
                _ => return None,
            },
            line: content.u32().ok()?,
            lost: content.u64().ok()?,
        })
    }
}

/// Levels at the same distance from each other, which the receiver measured at once.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SpectrumPart {
    /// Frequency of the first level.
    pub low_hz: u64,
    /// Distance between two levels.
    pub step_hz: f64,
    /// Measurements that each level is the average of.
    pub samples: u32,
    /// Relative decibels, which are not calibrated.
    pub levels: Vec<f32>,
}

impl SpectrumPart {
    /// Frequency of a level.
    #[must_use]
    pub fn frequency(&self, index: usize) -> u64 {
        self.low_hz + (self.step_hz * index as f64).round() as u64
    }

    /// Whether the receiver can produce a level by itself: it does it at the center of
    /// what it measures at once.
    #[must_use]
    pub fn is_doubtful(&self, index: usize) -> bool {
        index.abs_diff(self.levels.len() / 2) <= 1
    }
}

/// One pass over a whole range of frequencies.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SpectrumSweep {
    /// From 1. The receiver was still settling in the first one.
    pub number: u32,
    /// In the order of their frequencies.
    pub parts: Vec<SpectrumPart>,
}

impl SpectrumSweep {
    /// Every level with its frequency, and whether the receiver can have produced it.
    pub fn levels(&self) -> impl Iterator<Item = (u64, f32, bool)> {
        self.parts.iter().flat_map(|part| {
            let levels = part.levels.iter().enumerate();
            levels.map(|(i, level)| (part.frequency(i), *level, part.is_doubtful(i)))
        })
    }

    /// As the data of a stream.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut data = self.number.to_le_bytes().to_vec();
        for part in &self.parts {
            data.extend(part.low_hz.to_le_bytes());
            data.extend(part.step_hz.to_le_bytes());
            data.extend(part.samples.to_le_bytes());
            data.extend((part.levels.len() as u32).to_le_bytes());
            data.extend(part.levels.iter().flat_map(|level| level.to_le_bytes()));
        }
        data
    }

    /// Reads the data of a stream.
    ///
    /// # Errors
    ///
    /// Fails if it is cut.
    pub fn decode(data: &[u8]) -> Result<Self, String> {
        let mut content = Content(data);
        let mut sweep = Self {
            number: content.u32()?,
            parts: Vec::new(),
        };
        while !content.0.is_empty() {
            let mut part = SpectrumPart {
                low_hz: content.u64()?,
                step_hz: content.take().map(f64::from_le_bytes)?,
                samples: content.u32()?,
                levels: Vec::new(),
            };
            for _ in 0..content.u32()? {
                part.levels.push(content.take().map(f32::from_le_bytes)?);
            }
            sweep.parts.push(part);
        }
        Ok(sweep)
    }
}

/// A radio sensor and what it measured in one message.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct SensorReading {
    /// Which one says that it is.
    pub key: SensorKey,
    /// What it measured, and never empty.
    pub values: Vec<SensorValue>,
    /// From 0, empty, to 1, or nothing if it does not say it. Most sensors only say
    /// whether it is good.
    pub battery: Option<f64>,
    /// The check that the message passed, such as `CRC`, or nothing if it has none.
    pub check: Option<String>,
    /// Whether it goes to the file of the session.
    pub saved: bool,
}

/// One message that a radio receiver understood.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct RadioMessage {
    /// Relative decibels, which are not calibrated.
    pub level_db: Option<f64>,
    /// Missing if what transmitted is not a sensor, such as a remote control. Nothing
    /// else is said of those.
    pub sensor: Option<SensorReading>,
}

impl RadioMessage {
    /// Whether it goes to the file of the session.
    #[must_use]
    pub fn is_saved(&self) -> bool {
        self.sensor.as_ref().is_some_and(|sensor| sensor.saved)
    }

    /// As the data of a stream.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        serde_json::to_vec(self).unwrap_or_default()
    }

    /// Reads the data of a stream.
    ///
    /// # Errors
    ///
    /// Fails if it is not valid.
    pub fn decode(data: &[u8]) -> Result<Self, String> {
        serde_json::from_slice(data).map_err(|error| error.to_string())
    }
}

/// What a LoRa node measured in one message.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct LoraReading {
    /// Its identifier, such as `!a1b2c3d4`. Nothing proves that it is the one that says.
    pub node: String,
    /// The name that it gives itself, or empty.
    pub name: String,
    /// Whether it is the connected board, which nobody had to hear.
    pub own: bool,
    /// What it measured, and never empty.
    pub values: Vec<SensorValue>,
    /// Level of the last hop, in dBm.
    pub level_dbm: Option<i32>,
    /// The same, over the noise.
    pub over_noise_db: Option<f64>,
    /// Nodes that repeated it: with any, the signal is that of the last one. Nothing if
    /// it does not say it.
    pub hops: Option<u32>,
    /// Whether some part of its way was the Internet.
    pub through_internet: bool,
    /// Seconds since 1970 when the board received it, if it has a clock. It keeps some
    /// messages until somebody connects.
    pub board_time: Option<u32>,
    /// Whether it goes to the file of the session.
    pub saved: bool,
}

/// Something that a LoRa board gave.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct LoraMessage {
    /// Its settings, when they change.
    pub board: Option<LoraBoard>,
    /// What a node measured. Without this nor the settings, it is other traffic of the
    /// mesh, and nothing else is said of it.
    pub reading: Option<LoraReading>,
}

impl LoraMessage {
    /// Whether everybody that may read can see it: the settings of the board, and the
    /// nodes that are being saved.
    #[must_use]
    pub fn is_shared(&self) -> bool {
        self.board.is_some() || self.reading.as_ref().is_some_and(|own| own.saved)
    }

    /// As the data of a stream.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        serde_json::to_vec(self).unwrap_or_default()
    }

    /// Reads the data of a stream.
    ///
    /// # Errors
    ///
    /// Fails if it is not valid.
    pub fn decode(data: &[u8]) -> Result<Self, String> {
        serde_json::from_slice(data).map_err(|error| error.to_string())
    }
}

/// Totals since the client subscribed.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Losses {
    /// Records that this client did not receive because it was slow.
    pub client: u64,
    /// Records that the daemon itself did not receive.
    pub source: u64,
    /// Whether the source also lost an amount that cannot be known.
    pub source_unknown: bool,
}

/// Totals of a serial port since it was opened.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct ReceptionErrors {
    /// Bytes without their stop bit.
    pub framing: u64,
    /// Bytes with a wrong parity bit.
    pub parity: u64,
    /// Times that the line was low for more than a byte.
    pub breaks: u64,
    /// Times that the port lost bytes because nobody took them, without saying how many.
    pub overrun: u64,
}

/// One record of a stream.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum StreamRecord {
    /// The first one, which says what follows.
    Hello {
        /// Version of the format.
        version: Version,
        /// What the data is.
        kind: StreamKind,
        /// The bus that it comes from.
        bus: String,
    },
    /// Something that arrived.
    Data {
        /// Number given by the source, without gaps.
        sequence: u64,
        /// Nanoseconds since 1970.
        time_ns: u64,
        /// Its bytes, in the form that the kind of stream says.
        data: Vec<u8>,
    },
    /// Replaces the previous totals.
    Loss(Losses),
    /// Some bytes near this one are wrong. Replaces the previous totals.
    Errors(ReceptionErrors),
    /// Nothing else will come.
    End {
        /// Why, for people.
        reason: String,
    },
}

impl StreamRecord {
    /// Adds this record to a packet.
    ///
    /// # Panics
    ///
    /// Panics if the content does not fit in a packet.
    pub fn encode(&self, packet: &mut Vec<u8>) {
        let start = packet.len();
        let kind = match self {
            Self::Hello { .. } => HELLO,
            Self::Data { .. } => DATA,
            Self::Loss(_) => LOSS,
            Self::Errors(_) => ERRORS,
            Self::End { .. } => END,
        };
        packet.extend(kind.to_le_bytes());
        packet.extend([0; 4]);
        match self {
            Self::Hello { version, kind, bus } => {
                packet.extend(MAGIC);
                packet.extend(version.major.to_le_bytes());
                packet.extend(version.minor.to_le_bytes());
                packet.extend(kind.number().to_le_bytes());
                packet.extend(bus.as_bytes());
            }
            Self::Data {
                sequence,
                time_ns,
                data,
            } => {
                packet.extend(sequence.to_le_bytes());
                packet.extend(time_ns.to_le_bytes());
                packet.extend(data);
            }
            Self::Loss(losses) => {
                packet.extend(losses.client.to_le_bytes());
                packet.extend(losses.source.to_le_bytes());
                packet.push(losses.source_unknown.into());
            }
            Self::Errors(errors) => {
                for total in [errors.framing, errors.parity, errors.breaks, errors.overrun] {
                    packet.extend(total.to_le_bytes());
                }
            }
            Self::End { reason } => packet.extend(reason.as_bytes()),
        }
        let length = packet.len() - start - HEADER;
        assert!(length <= MAX_PACKET - HEADER, "the record is too large");
        let length = u32::try_from(length).unwrap_or(u32::MAX);
        packet[start + 4..start + HEADER].copy_from_slice(&length.to_le_bytes());
    }
}

/// Takes the next bytes of a record.
struct Content<'a>(&'a [u8]);

impl<'a> Content<'a> {
    fn take<const N: usize>(&mut self) -> Result<[u8; N], String> {
        let (taken, rest) = self
            .0
            .split_first_chunk::<N>()
            .ok_or("a record is shorter than its type needs")?;
        self.0 = rest;
        Ok(*taken)
    }

    fn u64(&mut self) -> Result<u64, String> {
        self.take().map(u64::from_le_bytes)
    }

    fn u16(&mut self) -> Result<u16, String> {
        self.take().map(u16::from_le_bytes)
    }

    fn u32(&mut self) -> Result<u32, String> {
        self.take().map(u32::from_le_bytes)
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(self.0).into_owned()
    }
}

/// Reads the records of a packet. Types added by later versions are skipped.
///
/// # Errors
///
/// Fails if a record is incomplete or is not valid.
pub fn decode_packet(mut packet: &[u8]) -> Result<Vec<StreamRecord>, String> {
    let mut records = Vec::new();
    while !packet.is_empty() {
        let mut header = Content(packet);
        let kind = header.u32()?;
        let length = usize::try_from(header.u32()?).unwrap_or(usize::MAX);
        let (content, rest) = header.0.split_at_checked(length).ok_or("a record is cut")?;
        packet = rest;
        let mut content = Content(content);
        records.push(match kind {
            HELLO => {
                if content.take()? != *MAGIC {
                    return Err("this is not a stream of Interpres".into());
                }
                let version = Version {
                    major: content.u16()?,
                    minor: content.u16()?,
                };
                // The rest may have changed.
                if version.major != STREAM_VERSION.major {
                    return Err(format!(
                        "the stream has version {version} and this program understands \
                         {STREAM_VERSION}"
                    ));
                }
                let kind = match content.u32()? {
                    1 => StreamKind::Bytes,
                    2 => StreamKind::CanFrames,
                    3 => StreamKind::Messages,
                    4 => StreamKind::Network,
                    5 => StreamKind::Spectrum,
                    6 => StreamKind::RadioSensors,
                    7 => StreamKind::Edges,
                    8 => StreamKind::LoraSensors,
                    other => return Err(format!("the kind of data {other} is unknown")),
                };
                let bus = content.text();
                StreamRecord::Hello { version, kind, bus }
            }
            DATA => StreamRecord::Data {
                sequence: content.u64()?,
                time_ns: content.u64()?,
                data: content.0.to_vec(),
            },
            LOSS => StreamRecord::Loss(Losses {
                client: content.u64()?,
                source: content.u64()?,
                source_unknown: content.take::<1>()? != [0],
            }),
            ERRORS => StreamRecord::Errors(ReceptionErrors {
                framing: content.u64()?,
                parity: content.u64()?,
                breaks: content.u64()?,
                overrun: content.u64()?,
            }),
            END => StreamRecord::End {
                reason: content.text(),
            },
            _ => continue,
        });
    }
    Ok(records)
}

/// The receiving end of a stream.
#[derive(Debug)]
pub struct LiveStream {
    /// Its type is `SOCK_SEQPACKET`, which works like datagrams except that the
    /// end is known.
    socket: UnixDatagram,
    bus: String,
    kind: StreamKind,
    pending: std::vec::IntoIter<StreamRecord>,
    ended: bool,
}

impl LiveStream {
    /// Checks the first message of a socket given by the daemon.
    ///
    /// # Errors
    ///
    /// Fails if the format is not compatible. The socket is closed.
    pub async fn open(socket: OwnedFd) -> Result<Self, ApiError> {
        let socket = net::UnixDatagram::from(socket);
        let socket = socket
            .set_nonblocking(true)
            .and_then(|()| UnixDatagram::from_std(socket))
            .map_err(|error| closed(&error))?;
        let mut stream = Self {
            socket,
            bus: String::new(),
            kind: StreamKind::Bytes,
            pending: Vec::new().into_iter(),
            ended: false,
        };
        stream.receive().await?;
        match stream.pending.next() {
            Some(StreamRecord::Hello { kind, bus, .. }) => {
                stream.kind = kind;
                stream.bus = bus;
                Ok(stream)
            }
            _ => Err(invalid("the first record does not identify the stream")),
        }
    }

    /// The bus that it comes from.
    #[must_use]
    pub fn bus(&self) -> &str {
        &self.bus
    }

    /// What its data is.
    #[must_use]
    pub fn kind(&self) -> StreamKind {
        self.kind
    }

    /// The next record, or nothing after [`StreamRecord::End`]. Cancelling it
    /// loses nothing.
    ///
    /// # Errors
    ///
    /// Fails if the daemon disappears or sends something that is not valid.
    pub async fn next(&mut self) -> Result<Option<StreamRecord>, ApiError> {
        loop {
            if self.ended {
                return Ok(None);
            }
            if let Some(record) = self.pending.next() {
                self.ended = matches!(record, StreamRecord::End { .. });
                return Ok(Some(record));
            }
            self.receive().await?;
        }
    }

    async fn receive(&mut self) -> Result<(), ApiError> {
        let mut packet = vec![0; MAX_PACKET];
        let received = self.socket.recv(&mut packet).await;
        let received = received.map_err(|error| closed(&error))?;
        if received == 0 {
            return Err(closed(&"it closed the stream without a reason"));
        }
        let records = decode_packet(&packet[..received]).map_err(|error| invalid(&error))?;
        self.pending = records.into_iter();
        Ok(())
    }
}

fn closed(error: &dyn std::fmt::Display) -> ApiError {
    ApiError::new(
        ErrorCode::DaemonUnavailable,
        format!("The live data from the daemon was interrupted: {error}"),
        "Check its state with `systemctl status interpres`.",
    )
}

fn invalid(error: &str) -> ApiError {
    ApiError::new(
        ErrorCode::IncompatibleVersion,
        format!("The live data cannot be understood: {error}"),
        "Use the same version of the daemon and this program.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hello(version: Version) -> StreamRecord {
        StreamRecord::Hello {
            version,
            kind: StreamKind::CanFrames,
            bus: "can-0001/can".into(),
        }
    }

    fn all() -> Vec<StreamRecord> {
        vec![
            hello(STREAM_VERSION),
            StreamRecord::Data {
                sequence: 7,
                time_ns: 1_766_500_000_123_456_789,
                data: vec![0, 1, 0xff],
            },
            StreamRecord::Loss(Losses {
                client: 12,
                source: 3,
                source_unknown: true,
            }),
            StreamRecord::Errors(ReceptionErrors {
                framing: 4,
                parity: 3,
                breaks: 2,
                overrun: 1,
            }),
            StreamRecord::End {
                reason: "stopped".into(),
            },
        ]
    }

    fn packet(records: &[StreamRecord]) -> Vec<u8> {
        let mut packet = Vec::new();
        for record in records {
            record.encode(&mut packet);
        }
        packet
    }

    #[test]
    fn records_survive_a_round_trip() {
        assert_eq!(decode_packet(&packet(&all())), Ok(all()));
        assert_eq!(decode_packet(&[]), Ok(vec![]));
    }

    #[test]
    fn a_cut_record_is_an_error() {
        for record in all() {
            let whole = packet(&[record]);
            for length in 1..whole.len() {
                assert!(decode_packet(&whole[..length]).is_err(), "{length}");
            }
        }
        // Complete, but shorter than a data record needs.
        let short = [2, 0, 0, 0, 1, 0, 0, 0, 0];
        assert!(decode_packet(&short).is_err());
    }

    #[test]
    fn unknown_types_and_longer_records_are_accepted() {
        let mut bytes = vec![99, 0, 0, 0, 3, 0, 0, 0, 1, 2, 3];
        bytes.extend(packet(&all()[2..3]));
        // A later minor version can add fields at the end.
        bytes.push(0xaa);
        let length = bytes.len();
        bytes[length - 1 - 17 - 4] += 1;
        assert_eq!(decode_packet(&bytes), Ok(all()[2..3].to_vec()));
    }

    #[test]
    fn another_major_version_is_rejected_with_both_versions() {
        let version = Version { major: 2, minor: 5 };
        let error = decode_packet(&packet(&[hello(version)])).expect_err("it is later");
        assert!(error.contains("2.5") && error.contains("1.0"), "{error}");
        let version = Version { major: 1, minor: 9 };
        assert!(decode_packet(&packet(&[hello(version)])).is_ok());
    }

    /// The same sample that `docs/stream.md` decodes with a script.
    #[test]
    fn the_document_has_a_real_sample() {
        let document = include_str!("../../../docs/stream.md");
        let bytes = packet(&all());
        let text: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
        assert!(document.contains(&text), "{text}");
    }
}
