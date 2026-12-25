// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Analog readings. Volts are calculated only when the reference is known.

use std::{fs, io, time::Duration};

use interpres_client::AdcReading;
use rustix::io::Errno;
use serde_json::json;

use crate::{devices::Node, operations::Recorded};

/// Limit of a reading. The MCP2221 driver waits up to 4 s for its bridge.
pub const LIMIT: Duration = Duration::from_secs(10);

/// The MCP2221, the only known bridge with an ADC, has 10 bits.
const STEPS: u32 = 1024;

/// References that a user can declare, in millivolts.
pub const REFERENCES_MV: std::ops::RangeInclusive<u32> = 1000..=5500;

/// What the kernel reports for a channel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    pub raw: u32,
    /// Millivolts of each step.
    pub scale: Option<f64>,
}

/// A converter.
pub trait Adapter: Send {
    /// Reads a channel.
    ///
    /// # Errors
    ///
    /// Passes on the kernel's error. `ENOENT` means that there is no such channel.
    fn sample(&mut self, channel: u32) -> io::Result<Sample>;
}

/// A converter of this computer, already checked to belong to a bridge.
pub struct KernelAdapter(Node);

impl KernelAdapter {
    #[must_use]
    pub fn new(node: &Node) -> Self {
        Self(node.clone())
    }
}

impl Adapter for KernelAdapter {
    fn sample(&mut self, channel: u32) -> io::Result<Sample> {
        let directory = self.0.sysfs();
        if !directory.exists() {
            return Err(Errno::NODEV.into());
        }
        let read = |name: &str| fs::read_to_string(directory.join(name));
        let raw = parse(&read(&format!("in_voltage{channel}_raw"))?)?;
        let scale = match read(&format!("in_voltage{channel}_scale")) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => read("in_voltage_scale"),
            other => other,
        };
        let scale = match scale {
            Ok(text) => Some(parse(&text)?),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(error),
        };
        Ok(Sample { raw, scale })
    }
}

fn parse<T: std::str::FromStr>(text: &str) -> io::Result<T> {
    text.trim().parse().map_err(|_| {
        let message = format!(
            "the kernel returned `{}`, which is not a value",
            text.trim()
        );
        io::Error::new(io::ErrorKind::InvalidData, message)
    })
}

/// Turns a sample into volts, if there is a known reference.
///
/// The MCP2221 driver reports a scale of 1 for the internal 1.024 V reference and
/// also for the USB supply, which is about five times larger. That scale is
/// therefore treated as unknown.
#[must_use]
pub fn convert(channel: u32, sample: Sample, declared_mv: Option<u32>) -> AdcReading {
    let mut notes = vec![format!(
        "Channel {channel} is number {} of the pins configured as analog, in order from GP1.",
        channel + 1
    )];
    let known = sample.scale.filter(|scale| *scale > 1.0);
    let (scale, reference) = match (declared_mv, known) {
        (Some(declared), _) => (
            Some(f64::from(declared) / f64::from(STEPS)),
            format!("{} V, declared by the user", f64::from(declared) / 1000.0),
        ),
        (None, Some(scale)) => (
            Some(scale),
            format!(
                "{} V, internal and nominal",
                scale * f64::from(STEPS) / 1000.0
            ),
        ),
        (None, None) => {
            notes.push(if sample.scale.is_some() {
                "Volts were not calculated: the driver reports the same scale for the 1.024 V \
                 reference and for the USB supply. Measure the supply and declare it with \
                 `--reference`."
                    .into()
            } else {
                "Volts were not calculated: the kernel does not report the reference. Declare it \
                 with `--reference`."
                    .into()
            });
            (None, "unknown".into())
        }
    };
    let saturated = sample.raw >= STEPS - 1;
    if saturated {
        notes.push(
            "The reading is at the end of the range, so the real voltage may be higher.".into(),
        );
    }
    AdcReading {
        channel,
        raw: sample.raw,
        max_raw: STEPS - 1,
        scale_known: scale.is_some(),
        scale_mv: scale.unwrap_or_default(),
        millivolts: scale.map_or(0.0, |scale| scale * f64::from(sample.raw)),
        reference,
        saturated,
        notes,
    }
}

impl Recorded for AdcReading {
    fn details(&self) -> serde_json::Value {
        json!(self)
    }
}

#[cfg(test)]
mod tests {
    use interpres_testing::Sysfs;

    use super::*;
    use crate::{bridges::Protocol, devices};

    fn sample(raw: u32, scale: f64) -> Sample {
        Sample {
            raw,
            scale: Some(scale),
        }
    }

    #[test]
    fn volts_are_the_raw_value_times_the_scale() {
        let reading = convert(0, sample(500, 4.0), None);
        assert!(reading.scale_known);
        assert!((reading.millivolts - 2000.0).abs() < 1e-9);
        assert_eq!(reading.reference, "4.096 V, internal and nominal");
        assert!(!reading.saturated);
    }

    #[test]
    fn an_ambiguous_or_missing_scale_gives_no_volts() {
        let missing = Sample {
            raw: 500,
            scale: None,
        };
        for sample in [sample(500, 1.0), missing] {
            let reading = convert(0, sample, None);
            assert_eq!((reading.raw, reading.scale_known), (500, false));
            assert_eq!(reading.reference, "unknown");
            assert!(reading.notes[1].contains("not calculated"));
        }
    }

    #[test]
    fn a_declared_reference_is_labelled() {
        let reading = convert(0, sample(512, 1.0), Some(5000));
        assert!((reading.millivolts - 2500.0).abs() < 1e-9);
        assert_eq!(reading.reference, "5 V, declared by the user");
    }

    #[test]
    fn the_end_of_the_range_is_marked() {
        assert!(!convert(0, sample(1022, 2.0), None).saturated);
        let reading = convert(0, sample(1023, 2.0), None);
        assert!(reading.saturated);
        assert!(reading.notes[1].contains("may be higher"));
    }

    #[test]
    fn channels_are_read_from_the_kernel_files() {
        let sysfs = Sysfs::new();
        sysfs.plug_mcp2221("1-2", None, 8);
        let node = devices::scan(sysfs.path())
            .into_iter()
            .find(|node| node.protocol() == Protocol::Adc)
            .expect("it has an ADC");
        let write = |name: &str, value: &str| {
            fs::write(node.sysfs().join(name), value).expect("it is written");
        };
        let mut adapter = KernelAdapter::new(&node);
        let error = adapter.sample(0).expect_err("there is no channel");
        assert_eq!(Errno::from_io_error(&error), Some(Errno::NOENT));

        write("in_voltage0_raw", "731\n");
        let expected = Sample {
            raw: 731,
            scale: None,
        };
        assert_eq!(adapter.sample(0).expect("it reads"), expected);
        write("in_voltage_scale", "2\n");
        assert_eq!(adapter.sample(0).expect("it reads"), sample(731, 2.0));
        write("in_voltage0_raw", "nonsense\n");
        let error = adapter.sample(0).expect_err("it is not a number");
        assert!(error.to_string().contains("nonsense"));

        sysfs.unplug("1-2");
        let error = adapter.sample(0).expect_err("it is gone");
        assert_eq!(Errno::from_io_error(&error), Some(Errno::NODEV));
    }
}
