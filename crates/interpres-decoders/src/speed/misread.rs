// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What a serial receiver understands at another speed.

/// Bits of a frame: start, eight of data and stop.
const FRAME: usize = 10;
/// How often a receiver looks for the start of a byte, in parts of a bit.
const STEPS: f64 = 16.0;

/// Receives at `listening` baud what was sent at `sending` baud, both with 8N1.
/// Returns the bytes and how many had a wrong stop bit.
#[must_use]
#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the samples of the tests are small"
)]
pub fn misread(sent: &[u8], sending: u32, listening: u32) -> (Vec<u8>, u64) {
    let mut line = vec![true; 2];
    for byte in sent {
        line.push(false);
        line.extend((0..8).map(|bit| byte >> bit & 1 == 1));
        line.push(true);
    }
    line.extend([true; FRAME]);
    // Times are in bits of the sender.
    let level = |time: f64| line.get(time as usize).copied().unwrap_or(true);
    let bit = f64::from(sending) / f64::from(listening);
    let (mut bytes, mut errors) = (Vec::new(), 0);
    let (mut time, mut before) = (0.0, true);
    while time < line.len() as f64 {
        let now = level(time);
        let starts = before && !now && !level(time + bit * 0.5);
        before = now;
        if !starts {
            time += bit / STEPS;
            continue;
        }
        let sample = |number: usize| level(time + bit * (number as f64 + 0.5));
        let byte = (0..8).fold(0, |byte, n| byte | u8::from(sample(n + 1)) << n);
        bytes.push(byte);
        before = sample(FRAME - 1);
        errors += u64::from(!before);
        time += bit * (FRAME as f64 - 0.5);
    }
    (bytes, errors)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_right_speed_gives_the_same_bytes() {
        let every: Vec<u8> = (0..=u8::MAX).collect();
        assert_eq!(misread(&every, 9600, 9600), (every.clone(), 0));
        // Within the tolerance of any receiver.
        assert_eq!(misread(&every, 9600, 9700), (every.clone(), 0));
        for speed in [2400, 19_200, 115_200] {
            let (bytes, errors) = misread(&every, 9600, speed);
            assert!(bytes != every && errors > 0, "{speed}");
        }
        // At half the speed, the stop bit always falls on the one of the next byte.
        let (bytes, errors) = misread(&every, 9600, 4800);
        assert!(bytes != every && errors == 0);
    }
}
