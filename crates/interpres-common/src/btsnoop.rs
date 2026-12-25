// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Files with the Bluetooth traffic of a computer, in the format that `btmon` writes
//! and `btsnoop(7)` describes.

use std::io::{self, Read, Seek, SeekFrom, Write};

/// The variant of Linux, where each packet says its kind and its radio.
const LINUX_MONITOR: u32 = 2001;
const HEADER: u64 = 16;
const RECORD: u64 = 24;
/// Microseconds from the year 0, which is the origin of the format, until 1970.
const EPOCH_US: u64 = 0x00dc_ddb3_0f2f_8000;

/// Writes packets in the order in which they are given.
pub struct Writer<W> {
    output: W,
    bytes: u64,
}

impl<W: Write> Writer<W> {
    /// # Errors
    ///
    /// Fails if it cannot be written.
    pub fn new(mut output: W) -> io::Result<Self> {
        output.write_all(b"btsnoop\0")?;
        output.write_all(&1_u32.to_be_bytes())?;
        output.write_all(&LINUX_MONITOR.to_be_bytes())?;
        Ok(Self {
            output,
            bytes: HEADER,
        })
    }

    /// Adds a packet. `lost` is how many the kernel discarded until now, and `time_ns`
    /// starts in 1970.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be written.
    pub fn add(
        &mut self,
        time_ns: u64,
        kind: u16,
        radio: u16,
        lost: u64,
        data: &[u8],
    ) -> io::Result<()> {
        let length = u32::try_from(data.len()).map_err(io::Error::other)?;
        let lost = u32::try_from(lost).unwrap_or(u32::MAX);
        let flags = u32::from(radio) << 16 | u32::from(kind);
        for field in [length, length, flags, lost] {
            self.output.write_all(&field.to_be_bytes())?;
        }
        self.output
            .write_all(&(EPOCH_US + time_ns / 1000).to_be_bytes())?;
        self.output.write_all(data)?;
        self.bytes += RECORD + u64::from(length);
        Ok(())
    }

    /// Size of the file until now.
    #[must_use]
    pub fn bytes(&self) -> u64 {
        self.bytes
    }

    /// # Errors
    ///
    /// Fails if the last bytes cannot be written.
    pub fn finish(mut self) -> io::Result<W> {
        self.output.flush()?;
        Ok(self.output)
    }
}

/// How many bytes, from the start, have only whole packets. A program that stopped
/// suddenly can leave part of one at the end.
///
/// # Errors
///
/// Fails if it cannot be read or is not one of these files.
pub fn whole(file: &mut (impl Read + Seek)) -> io::Result<u64> {
    let size = file.seek(SeekFrom::End(0))?;
    file.rewind()?;
    let mut header = [0; HEADER as usize];
    file.read_exact(&mut header)?;
    if !header.starts_with(b"btsnoop\0") {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut good = HEADER;
    while size - good >= RECORD {
        let mut length = [0; 8];
        file.seek(SeekFrom::Start(good))?;
        file.read_exact(&mut length)?;
        let length = u32::from_be_bytes([length[4], length[5], length[6], length[7]]);
        let next = good + RECORD + u64::from(length);
        if next > size {
            break;
        }
        good = next;
    }
    Ok(good)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn sample() -> Vec<u8> {
        let mut writer = Writer::new(Vec::new()).expect("it writes");
        writer
            .add(1_500_000_000, 3, 1, 0, &[0x3e, 0x00])
            .expect("it writes");
        writer.add(2_000_001_000, 2, 0, 7, &[]).expect("it writes");
        let size = writer.bytes();
        let file = writer.finish().expect("it ends");
        assert_eq!(size, file.len() as u64);
        file
    }

    #[test]
    fn the_fields_are_where_the_format_says() {
        let file = sample();
        assert_eq!(&file[..16], b"btsnoop\0\0\0\0\x01\0\0\x07\xd1");
        assert_eq!(file[16..28], [0, 0, 0, 2, 0, 0, 0, 2, 0, 1, 0, 3]);
        // The format has this number for the start of 2000.
        let of_2000 = 0x00e0_3ab4_4a67_6000_u64 - 946_684_800_000_000;
        assert_eq!(file[32..40], (of_2000 + 1_500_000).to_be_bytes());
        assert_eq!(file[40..42], [0x3e, 0]);
        assert_eq!(file[50..58], [0, 0, 0, 2, 0, 0, 0, 7]);
    }

    #[test]
    fn a_cut_packet_is_found() {
        let file = sample();
        let whole = |length: usize| whole(&mut Cursor::new(&file[..length]));
        assert_eq!(whole(file.len()).expect("it reads"), file.len() as u64);
        assert_eq!(whole(file.len() - 1).expect("it reads"), 42);
        assert_eq!(whole(41).expect("it reads"), 16);
        assert_eq!(whole(16).expect("it reads"), 16);
        assert!(whole(15).is_err());
    }
}
