// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: GPL-3.0-only

//! The fields of a protobuf message, from the public description of its encoding.

/// The content of a field.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Value<'a> {
    Number(u64),
    Fixed32(u32),
    Fixed64(u64),
    Bytes(&'a [u8]),
}

/// The bytes are not a whole message.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Damaged;

fn number(bytes: &mut &[u8]) -> Result<u64, Damaged> {
    let mut value = 0;
    for shift in (0..64).step_by(7) {
        let (first, rest) = bytes.split_first().ok_or(Damaged)?;
        *bytes = rest;
        let part = u64::from(first & 0x7f);
        // The last byte only has room for one bit.
        if shift == 63 && part > 1 {
            return Err(Damaged);
        }
        value |= part << shift;
        if first & 0x80 == 0 {
            return Ok(value);
        }
    }
    Err(Damaged)
}

fn take<'a>(bytes: &mut &'a [u8], length: usize) -> Result<&'a [u8], Damaged> {
    let (taken, rest) = bytes.split_at_checked(length).ok_or(Damaged)?;
    *bytes = rest;
    Ok(taken)
}

fn array<const N: usize>(bytes: &mut &[u8]) -> Result<[u8; N], Damaged> {
    take(bytes, N)?.try_into().map_err(|_| Damaged)
}

/// Every field of a message, or nothing if any of it is damaged.
///
/// # Errors
///
/// Fails if it is cut or a field is not valid.
pub fn fields(mut bytes: &[u8]) -> Result<Vec<(u32, Value<'_>)>, Damaged> {
    let mut all = Vec::new();
    while !bytes.is_empty() {
        let key = number(&mut bytes)?;
        let field = u32::try_from(key >> 3).map_err(|_| Damaged)?;
        if field == 0 || field >= 1 << 29 {
            return Err(Damaged);
        }
        let value = match key & 7 {
            0 => Value::Number(number(&mut bytes)?),
            1 => Value::Fixed64(u64::from_le_bytes(array(&mut bytes)?)),
            2 => {
                let length = usize::try_from(number(&mut bytes)?).map_err(|_| Damaged)?;
                Value::Bytes(take(&mut bytes, length)?)
            }
            5 => Value::Fixed32(u32::from_le_bytes(array(&mut bytes)?)),
            // Groups, which nobody uses, and what does not exist.
            _ => return Err(Damaged),
        };
        all.push((field, value));
    }
    Ok(all)
}

impl<'a> Value<'a> {
    /// # Errors
    ///
    /// Fails if it has another type, as the next ones.
    pub fn number(self) -> Result<u64, Damaged> {
        match self {
            Self::Number(value) => Ok(value),
            _ => Err(Damaged),
        }
    }

    /// # Errors
    ///
    /// Fails if it does not fit.
    pub fn small(self) -> Result<u32, Damaged> {
        u32::try_from(self.number()?).map_err(|_| Damaged)
    }

    /// # Errors
    ///
    /// Fails if it has another type.
    pub fn fixed32(self) -> Result<u32, Damaged> {
        match self {
            Self::Fixed32(value) => Ok(value),
            _ => Err(Damaged),
        }
    }

    /// # Errors
    ///
    /// Fails if it has another type.
    pub fn float(self) -> Result<f32, Damaged> {
        self.fixed32().map(f32::from_bits)
    }

    /// # Errors
    ///
    /// Fails if it has another type.
    pub fn bytes(self) -> Result<&'a [u8], Damaged> {
        match self {
            Self::Bytes(value) => Ok(value),
            _ => Err(Damaged),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_type_is_read() {
        let bytes = [
            0x08, 0x96, 0x01, 0x12, 2, b'h', b'i', 0x1d, 0, 0, 0xc0, 0x3f, 0x21, 1, 0, 0, 0, 0, 0,
            0, 0,
        ];
        let all = fields(&bytes).expect("it is whole");
        assert_eq!(
            all,
            [
                (1, Value::Number(150)),
                (2, Value::Bytes(b"hi")),
                (3, Value::Fixed32(0x3fc0_0000)),
                (4, Value::Fixed64(1)),
            ]
        );
        assert_eq!(all[2].1.float(), Ok(1.5));
        assert_eq!(all[2].1.number(), Err(Damaged));
    }

    #[test]
    fn what_is_cut_or_not_valid_gives_nothing() {
        for bytes in [
            &[0x08][..],
            &[0x08, 0x80],
            &[0x12, 3, b'h', b'i'],
            &[0x1d, 0, 0, 0],
            // A field without a number, and types that are not used.
            &[0x00, 1],
            &[0x0b],
            &[0x0f],
            // Longer than any number.
            &[
                0x08, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x02,
            ],
            // A length that does not fit in memory.
            &[
                0x12, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x01,
            ],
        ] {
            assert_eq!(fields(bytes), Err(Damaged), "{bytes:x?}");
        }
        let largest = [
            0x08, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x01,
        ];
        assert_eq!(
            fields(&largest).expect("it is whole")[0].1,
            Value::Number(u64::MAX)
        );
    }
}
