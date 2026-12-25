// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Estimates the speed of a serial line from what was received at several speeds.
//! It prefers no answer to a wrong one.
//!
//! ```
//! use interpres_decoders::speed::{Sample, choose, rank};
//!
//! let sample = |baud, bytes: &[u8], errors| Sample {
//!     baud,
//!     bytes: bytes.into(),
//!     framing_errors: Some(errors),
//! };
//! let text = b"temperature 21.5 C\r\n".repeat(8);
//! let candidates = rank(&[sample(9600, &text, 0), sample(19200, &[0; 64], 60)]);
//! assert_eq!(choose(&candidates).map(|best| best.baud), Some(9600));
//! ```

use alloc::{collections::BTreeMap, format, string::String, vec, vec::Vec};

#[cfg(test)]
mod misread;

/// Speeds to try, from the most common in equipment.
pub const SPEEDS: [u32; 8] = [
    115_200, 9600, 57_600, 38_400, 19_200, 230_400, 460_800, 921_600,
];

/// Fewer bytes than this prove nothing.
const FEW: usize = 16;
/// Bytes without framing errors that are enough for a binary protocol.
const MANY: usize = 64;
/// What a candidate needs to be chosen.
const ENOUGH: f64 = 0.7;
/// What it needs over the next one.
const MARGIN: f64 = 0.25;

/// What was received at one speed, understood as 8N1.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Sample {
    /// Bits per second.
    pub baud: u32,
    /// Everything that arrived, even with errors.
    pub bytes: Vec<u8>,
    /// Missing if the driver does not count them.
    pub framing_errors: Option<u64>,
}

/// A speed and why it could be the right one.
#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    /// Bits per second.
    pub baud: u32,
    /// From 0 to 1. It orders the candidates, and is not a probability.
    pub confidence: f64,
    /// Such as `8N1`.
    pub format: &'static str,
    /// What speaks for it, to show to a person.
    pub evidence: Vec<String>,
    /// What arrived, with the parity bit removed if there is one.
    pub bytes: Vec<u8>,
}

/// Orders the speeds where something arrived, from the most likely.
#[must_use]
pub fn rank(samples: &[Sample]) -> Vec<Candidate> {
    let received = samples.iter().filter(|sample| !sample.bytes.is_empty());
    let mut candidates: Vec<_> = received.map(assess).collect();
    candidates.sort_by(|a, b| b.confidence.total_cmp(&a.confidence));
    candidates
}

/// The speed to propose, if the evidence is enough.
#[must_use]
pub fn choose(candidates: &[Candidate]) -> Option<&Candidate> {
    let best = candidates.first()?;
    let next = candidates.get(1).map_or(0.0, |next| next.confidence);
    (best.confidence >= ENOUGH && best.confidence - next >= MARGIN).then_some(best)
}

/// Fraction of bytes that a text would have. Random bytes give about 0.38.
fn readable(bytes: &[u8]) -> f64 {
    let text = |byte: &&u8| matches!(byte, b' '..=b'~' | b'\r' | b'\n' | b'\t');
    fraction(bytes.iter().filter(text).count(), bytes.len())
}

#[allow(clippy::cast_precision_loss, reason = "samples are small")]
fn fraction(part: usize, whole: usize) -> f64 {
    part as f64 / whole.max(1) as f64
}

/// Seven data bits and a parity bit, received as eight data bits.
fn with_parity(bytes: &[u8]) -> Option<&'static str> {
    if bytes.len() < FEW || bytes.is_ascii() {
        return None;
    }
    let odd = bytes.iter().filter(|b| b.count_ones() % 2 == 1).count();
    match odd {
        0 => Some("7E1"),
        _ if odd == bytes.len() => Some("7O1"),
        _ => None,
    }
}

/// Fraction of bytes inside a group of four that appears more than once. A wrong
/// speed also repeats what is repeated, so it only supports other evidence.
fn repeated(bytes: &[u8]) -> f64 {
    let mut groups = BTreeMap::<&[u8], usize>::new();
    for group in bytes.windows(4) {
        *groups.entry(group).or_default() += 1;
    }
    let again = bytes.windows(4).filter(|group| groups[group] > 1).count();
    fraction(again, bytes.len().saturating_sub(3))
}

fn assess(sample: &Sample) -> Candidate {
    let format = with_parity(&sample.bytes);
    let bytes: Vec<u8> = match format {
        Some(_) => sample.bytes.iter().map(|byte| byte & 0x7f).collect(),
        None => sample.bytes.clone(),
    };
    let readable = readable(&bytes);
    // 0 for what random bytes give, and 1 for clean text.
    let text = ((readable - 0.6) / 0.38).clamp(0.0, 1.0);
    let mut evidence = vec![format!("{:.0} % readable text", readable * 100.0)];
    let mut confidence = match sample.framing_errors {
        // Without errors to look at, only text is evidence.
        None => {
            evidence.push("the bridge does not report framing errors".into());
            text * 0.9
        }
        Some(errors) => {
            let errors = usize::try_from(errors).unwrap_or(usize::MAX);
            let rate = fraction(errors, bytes.len().saturating_add(errors));
            evidence.push(match errors {
                0 => format!("no framing errors in {} bytes", bytes.len()),
                1 => format!("1 framing error in {} bytes", bytes.len()),
                _ => format!("{errors} framing errors in {} bytes", bytes.len()),
            });
            let clean = (1.0 - 5.0 * rate).max(0.0);
            let binary = if errors == 0 && bytes.len() >= MANY {
                let repeated = repeated(&bytes);
                evidence.push(format!("{:.0} % is repeated", repeated * 100.0));
                0.6 + 0.2 * repeated
            } else {
                0.3
            };
            clean * text.max(binary)
        }
    };
    if let Some(format) = format {
        evidence.push(format!("every byte has the parity of {format}"));
    }
    // A single value, such as 0x00 or 0xff, is what a wrong speed or noise give.
    if bytes.iter().all(|byte| *byte == bytes[0]) {
        evidence.push("every byte is the same".into());
        confidence = confidence.min(0.2);
    }
    if bytes.len() < FEW {
        evidence.push(format!("only {} bytes", bytes.len()));
        confidence = confidence.min(0.4);
    }
    Candidate {
        baud: sample.baud,
        confidence,
        format: format.unwrap_or("8N1"),
        evidence,
        bytes,
    }
}

#[cfg(test)]
mod tests {
    use super::misread::misread;

    use super::*;

    const BOOT: &[u8] =
        b"U-Boot 2024.01 (Mar 05 2024)\r\nDRAM:  256 MiB\r\nHit any key to stop\r\n";

    fn samples(sent: &[u8], baud: u32, counters: bool) -> Vec<Sample> {
        let sample = |speed: &u32| {
            let (bytes, errors) = misread(sent, baud, *speed);
            Sample {
                baud: *speed,
                bytes,
                framing_errors: counters.then_some(errors),
            }
        };
        SPEEDS.iter().map(sample).collect()
    }

    /// Bytes without any pattern, always the same.
    fn noise(length: usize) -> Vec<u8> {
        let mut state = 0x2545_f491_u32;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state.to_le_bytes()[1]
        };
        (0..length).map(|_| next()).collect()
    }

    #[test]
    fn text_is_found_at_every_speed_with_and_without_counters() {
        for baud in SPEEDS {
            for counters in [true, false] {
                let ranked = rank(&samples(&BOOT.repeat(3), baud, counters));
                let chosen = choose(&ranked);
                assert_eq!(chosen.map(|c| c.baud), Some(baud), "{ranked:#?}");
                assert_eq!(ranked[0].format, "8N1");
                assert!(ranked[0].bytes.starts_with(b"U-Boot"));
            }
        }
    }

    #[test]
    fn scales_with_parity_are_recognized() {
        let weight = b"ST,GS,+00012.5kg\r\n".repeat(4);
        for (format, odd) in [("7E1", 0), ("7O1", 1)] {
            let parity = |byte: &u8| byte | (((byte.count_ones() + odd) % 2) as u8) << 7;
            let sent: Vec<u8> = weight.iter().map(parity).collect();
            let ranked = rank(&samples(&sent, 9600, false));
            let chosen = choose(&ranked).expect("it is clear");
            assert_eq!((chosen.baud, chosen.format), (9600, format));
            assert!(chosen.bytes.starts_with(b"ST,GS"));
        }
    }

    #[test]
    fn a_binary_protocol_needs_error_counters() {
        let request = [0x01, 0x03, 0x00, 0x6b, 0x00, 0x03, 0x74, 0x17].repeat(20);
        let ranked = rank(&samples(&request, 19_200, true));
        assert_eq!(choose(&ranked).map(|c| c.baud), Some(19_200), "{ranked:#?}");
        assert_eq!(choose(&rank(&samples(&request, 19_200, false))), None);
    }

    #[test]
    fn random_data_at_every_speed_decides_nothing() {
        for counters in [None, Some(0), Some(40)] {
            let sample = |baud: &u32| Sample {
                baud: *baud,
                bytes: noise(400),
                framing_errors: counters,
            };
            let samples: Vec<_> = SPEEDS.iter().map(sample).collect();
            let ranked = rank(&samples);
            assert_eq!(ranked.len(), SPEEDS.len());
            assert_eq!(choose(&ranked), None, "{ranked:#?}");
        }
    }

    #[test]
    fn little_evidence_decides_nothing() {
        assert!(rank(&[]).is_empty());
        let silent = Sample {
            baud: 9600,
            ..Sample::default()
        };
        assert!(rank(&[silent]).is_empty());
        for bytes in [b"ok\r\n".to_vec(), vec![0; 500], vec![b'U'; 500]] {
            let sample = Sample {
                baud: 9600,
                bytes,
                framing_errors: Some(0),
            };
            assert_eq!(choose(&rank(&[sample])), None);
        }
    }
}
