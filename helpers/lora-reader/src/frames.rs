// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: GPL-3.0-only

//! Finds the messages among everything that a serial port gives. Each one starts with
//! two bytes and its length. Anything else is text for debugging, which is discarded
//! because it can have parts of messages between people.

/// How a message starts, in both directions.
pub const START: [u8; 2] = [0x94, 0xc3];
/// The longest message that the protocol allows.
pub const LONGEST: usize = 512;
const HEADER: usize = 4;

/// What arrived and has not been given yet.
#[derive(Default)]
pub struct Frames {
    bytes: Vec<u8>,
}

impl Frames {
    pub fn add(&mut self, bytes: &[u8]) {
        self.bytes.extend_from_slice(bytes);
    }

    /// Gives the next whole message to `understand`, and returns what it says. If it
    /// fails, or the length is not valid, [`None`] is inside. A cut message takes the
    /// start of the next one as its own content, so it is looked for again there.
    pub fn next<T>(&mut self, understand: impl Fn(&[u8]) -> Option<T>) -> Option<Option<T>> {
        let start = self.bytes.windows(2).position(|pair| pair == START);
        let Some(start) = start else {
            // The first half of a start can be the last byte.
            let half = self.bytes.last() == Some(&START[0]);
            self.bytes.drain(..self.bytes.len() - usize::from(half));
            return None;
        };
        self.bytes.drain(..start);
        let length = self.bytes.get(2..HEADER)?;
        let length = usize::from(length[0]) << 8 | usize::from(length[1]);
        if length == 0 || length > LONGEST {
            self.bytes.drain(..START.len());
            return Some(None);
        }
        let content = self.bytes.get(HEADER..HEADER + length)?;
        let understood = understand(content);
        let used = if understood.is_some() {
            HEADER + length
        } else {
            START.len()
        };
        self.bytes.drain(..used);
        Some(understood)
    }
}

/// A message ready to be sent.
#[must_use]
pub fn frame(content: &[u8]) -> Vec<u8> {
    let length = u16::try_from(content.len()).unwrap_or(u16::MAX);
    let mut bytes = START.to_vec();
    bytes.extend(length.to_be_bytes());
    bytes.extend(content);
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Everything that is found, with messages that start with `m`.
    fn all(frames: &mut Frames) -> Vec<Option<Vec<u8>>> {
        let understand = |bytes: &[u8]| bytes.starts_with(b"m").then(|| bytes.to_vec());
        std::iter::from_fn(|| frames.next(understand)).collect()
    }

    fn good(text: &str) -> Option<Vec<u8>> {
        Some(text.as_bytes().to_vec())
    }

    #[test]
    fn text_in_between_is_discarded() {
        let mut stream = b"INFO | booting \x94".to_vec();
        stream.extend(frame(b"m1"));
        stream.extend(b"\r\nDEBUG | hello\r\n");
        stream.extend(frame(b"m2"));
        // Also when it arrives byte by byte.
        for size in [1, 3, 1000] {
            let mut frames = Frames::default();
            let mut found = Vec::new();
            for part in stream.chunks(size) {
                frames.add(part);
                found.extend(all(&mut frames));
            }
            assert_eq!(found, [good("m1"), good("m2")], "{size}");
        }
        let mut frames = Frames::default();
        frames.add(&[b'x'; 5000]);
        assert!(all(&mut frames).is_empty() && frames.bytes.is_empty());
    }

    #[test]
    fn a_cut_message_does_not_hide_the_next_one() {
        let mut frames = Frames::default();
        // It should have 9 bytes, and the next one starts after 1.
        frames.add(&[0x94, 0xc3, 0, 9, b'x']);
        frames.add(&frame(b"m2"));
        assert!(all(&mut frames).len() <= 1);
        frames.add(&frame(b"m3"));
        let mut frames_found = all(&mut frames);
        frames_found.retain(Option::is_some);
        assert_eq!(frames_found, [good("m2"), good("m3")]);
    }

    #[test]
    fn a_length_that_is_not_valid_is_counted() {
        for length in [[0, 0], [2, 1], [0xff, 0xff]] {
            let mut frames = Frames::default();
            frames.add(&[START.as_slice(), &length].concat());
            frames.add(&frame(b"m1"));
            assert_eq!(all(&mut frames), [None, good("m1")]);
        }
        let mut frames = Frames::default();
        let longest = [b'm'; LONGEST];
        frames.add(&frame(&longest));
        assert_eq!(all(&mut frames), [Some(longest.to_vec())]);
    }
}
