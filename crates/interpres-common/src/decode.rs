// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Decodes the protocols of a capture, without changing it. It needs neither the
//! daemon nor sigrok.

use std::{
    fs::File,
    io::{self, Read as _, Seek as _},
};

use interpres_decoders::logic::{
    self, Annotation, Decoder, ENOUGH_SAMPLES, I2c, Parity, Spi, SpiSettings, Uart, UartSettings,
};
use serde::Serialize;
use sha2::{Digest as _, Sha256};

use crate::{
    capture::{Capture, Description, rate_text},
    session::hex,
};

/// Most annotations, so that a capture made for it does not fill the memory.
const MAX_ANNOTATIONS: usize = 5_000_000;

/// What to decode. Channels are names of the capture.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(tag = "protocol", rename_all = "snake_case")]
pub enum Settings {
    I2c {
        scl: String,
        sda: String,
    },
    Spi {
        clock: String,
        mosi: Option<String>,
        miso: Option<String>,
        cs: Option<String>,
        cs_high: bool,
        mode: u8,
        bits: u8,
        lowest_first: bool,
    },
    Uart {
        line: String,
        baud: u32,
        bits: u8,
        /// `none`, `even` or `odd`.
        parity: &'static str,
        stop_bits: u8,
        inverted: bool,
    },
}

/// What was found, with everything that is needed to repeat it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Decoded {
    pub settings: Settings,
    /// Version of the decoders.
    pub decoder: u32,
    pub rate_hz: u64,
    pub samples: u64,
    /// Samples of the shortest cycle of the clock, or of a bit without a clock.
    pub shortest_cycle: Option<u64>,
    /// Whether there was more than what can be kept.
    pub truncated: bool,
    /// Why the result may be wrong.
    pub warnings: Vec<String>,
    /// In order. Each one has its first and its last sample.
    pub annotations: Vec<Annotation>,
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message.into())
}

/// The bit of a channel, by its name.
fn channel(description: &Description, name: &str) -> io::Result<u32> {
    let mut found = description.channels.iter().filter(|(_, n)| n == name);
    match (found.next(), found.next()) {
        (Some((bit, _)), None) => u32::try_from(*bit).map_err(io::Error::other),
        (Some(_), Some(_)) => Err(invalid(format!("several channels are called {name}"))),
        (None, _) => {
            let names: Vec<_> = description.channels.iter().map(|c| c.1.as_str()).collect();
            let names = names.join(", ");
            Err(invalid(format!(
                "there is no channel {name}. The capture has {names}"
            )))
        }
    }
}

impl Settings {
    fn decoder(&self, description: &Description) -> io::Result<Box<dyn Decoder>> {
        let bit = |name: &String| channel(description, name);
        let maybe = |name: &Option<String>| name.as_ref().map(bit).transpose();
        let mut used = Vec::new();
        let decoder: Box<dyn Decoder> = match self {
            Self::I2c { scl, sda } => {
                let (scl, sda) = (bit(scl)?, bit(sda)?);
                used.extend([scl, sda]);
                Box::new(I2c::new(scl, sda))
            }
            Self::Spi {
                clock,
                mosi,
                miso,
                cs,
                cs_high,
                mode,
                bits,
                lowest_first,
            } => {
                if mosi.is_none() && miso.is_none() {
                    return Err(invalid("SPI needs MOSI, MISO or both"));
                }
                if *mode > 3 || !(1..=32).contains(bits) {
                    return Err(invalid("SPI has modes 0 to 3 and words of 1 to 32 bits"));
                }
                let settings = SpiSettings {
                    clock: bit(clock)?,
                    mosi: maybe(mosi)?,
                    miso: maybe(miso)?,
                    select: maybe(cs)?,
                    select_high: *cs_high,
                    mode: *mode,
                    bits: *bits,
                    lowest_first: *lowest_first,
                };
                used.push(settings.clock);
                used.extend(
                    [settings.mosi, settings.miso, settings.select]
                        .iter()
                        .flatten(),
                );
                Box::new(Spi::new(settings))
            }
            Self::Uart {
                line,
                baud,
                bits,
                parity,
                stop_bits,
                inverted,
            } => {
                if *baud == 0 || !(5..=9).contains(bits) || !(1..=2).contains(stop_bits) {
                    let message = "UART has a speed, 5 to 9 bits and 1 or 2 stop bits";
                    return Err(invalid(message));
                }
                // Not even one sample in each bit.
                if u64::from(*baud) > description.rate_hz {
                    let rate = rate_text(description.rate_hz);
                    let message = format!("{baud} baud cannot be read in a capture at {rate}");
                    return Err(invalid(message));
                }
                let settings = UartSettings {
                    line: bit(line)?,
                    baud: *baud,
                    bits: *bits,
                    parity: match *parity {
                        "even" => Parity::Even,
                        "odd" => Parity::Odd,
                        _ => Parity::None,
                    },
                    stop_bits: *stop_bits,
                    inverted: *inverted,
                };
                Box::new(Uart::new(settings, description.rate_hz))
            }
        };
        used.sort_unstable();
        if used.windows(2).any(|pair| pair[0] == pair[1]) {
            return Err(invalid("the same channel was given twice"));
        }
        Ok(decoder)
    }
}

/// SHA-256 of a capture, to say which one was decoded.
///
/// # Errors
///
/// Fails if it cannot be read.
pub fn hash(mut file: &File) -> io::Result<String> {
    file.rewind()?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 64 * 1024];
    loop {
        match file.read(&mut buffer)? {
            0 => return Ok(hex(&hash.finalize())),
            count => hash.update(&buffer[..count]),
        }
    }
}

/// Decodes a whole capture.
///
/// # Errors
///
/// Fails if the settings do not fit the capture, or if it is damaged.
pub fn decode(capture: &mut Capture, settings: &Settings) -> io::Result<Decoded> {
    let description = capture.description().clone();
    let mut decoder = settings.decoder(&description)?;
    let (mut at, mut last) = (0_u64, None);
    let mut annotations = Vec::new();
    capture.read(|piece| {
        for sample in piece.chunks_exact(description.unit) {
            let level = |all, (place, byte): (usize, &u8)| all | u64::from(*byte) << (8 * place);
            let levels = sample.iter().enumerate().fold(0, level);
            if last != Some(levels) {
                decoder.change(at, levels);
                last = Some(levels);
            }
            at += 1;
        }
        annotations.append(&mut decoder.take());
        annotations.len() <= MAX_ANNOTATIONS
    })?;
    let mut warnings = Vec::new();
    let truncated = annotations.len() > MAX_ANNOTATIONS;
    if truncated {
        annotations.truncate(MAX_ANNOTATIONS);
        warnings.push(format!(
            "Only the first {MAX_ANNOTATIONS} results are here. Capture a shorter time."
        ));
    } else {
        decoder.end(at);
        annotations.append(&mut decoder.take());
    }
    if let Some(cycle) = decoder.shortest_cycle().filter(|c| *c < ENOUGH_SAMPLES) {
        let what = match settings {
            Settings::Uart { .. } => "A bit",
            _ => "Some cycle of the clock",
        };
        warnings.push(format!(
            "NOT RELIABLE: {what} has only {cycle} samples, and at least {ENOUGH_SAMPLES} are \
             needed. Capture it again with a higher rate."
        ));
    }
    if annotations.is_empty() {
        warnings.push(
            "Nothing was found. Check the channels, the settings and that there was traffic."
                .into(),
        );
    }
    Ok(Decoded {
        settings: settings.clone(),
        decoder: logic::VERSION,
        rate_hz: description.rate_hz,
        samples: at,
        shortest_cycle: decoder.shortest_cycle(),
        truncated,
        warnings,
        annotations,
    })
}
