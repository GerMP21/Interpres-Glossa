// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Analog readings. Volts are calculated only when the reference is known.

use std::{fs, io, path::Path, time::Duration};

use interpres_client::AdcReading;
use rustix::io::Errno;
use serde_json::json;

use crate::{
    bridges::{AdcFacts, AdcScale},
    devices::Node,
    operations::Recorded,
};

/// Limit of a reading. The MCP2221 driver waits up to 4 s for its bridge.
pub const LIMIT: Duration = Duration::from_secs(10);

/// What the kernel reports for a channel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    pub raw: i64,
    /// Millivolts of each step.
    pub scale: Option<f64>,
    /// Steps that are added before multiplying by the scale.
    pub offset: f64,
}

/// A converter.
pub trait Adapter: Send {
    /// Lists the channels in order, without reading them.
    ///
    /// # Errors
    ///
    /// Passes on the kernel's error.
    fn channels(&mut self) -> io::Result<Vec<u32>>;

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

impl KernelAdapter {
    fn directory(&self) -> io::Result<&Path> {
        let directory = self.0.sysfs();
        if !directory.exists() {
            return Err(Errno::NODEV.into());
        }
        Ok(directory)
    }

    /// A value of a channel, of all of them or of the whole device, in that order.
    fn attribute(&self, channel: u32, name: &str) -> io::Result<Option<f64>> {
        let directory = self.directory()?;
        for file in [
            format!("in_voltage{channel}_{name}"),
            format!("in_voltage_{name}"),
            name.to_owned(),
        ] {
            match fs::read_to_string(directory.join(file)) {
                Ok(text) => return parse(&text).map(Some),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
        }
        Ok(None)
    }
}

impl Adapter for KernelAdapter {
    fn channels(&mut self) -> io::Result<Vec<u32>> {
        let mut channels = Vec::new();
        for entry in fs::read_dir(self.directory()?)? {
            let name = entry?.file_name();
            let number = name
                .to_str()
                .and_then(|name| name.strip_prefix("in_voltage")?.strip_suffix("_raw"));
            // Others, such as `in_voltage0-voltage1_raw`, are differences.
            channels.extend(number.and_then(|number| number.parse::<u32>().ok()));
        }
        channels.sort_unstable();
        Ok(channels)
    }

    fn sample(&mut self, channel: u32) -> io::Result<Sample> {
        let file = self.directory()?.join(format!("in_voltage{channel}_raw"));
        Ok(Sample {
            raw: parse(&fs::read_to_string(file)?)?,
            scale: self.attribute(channel, "scale")?,
            offset: self.attribute(channel, "offset")?.unwrap_or_default(),
        })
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

/// Turns a sample into volts, if there is a known reference, with the facts of its bridge.
///
/// # Errors
///
/// Fails if the converter of the bridge cannot give that value, since then something is
/// not as it is believed.
pub fn convert(
    channel: u32,
    sample: Sample,
    declared_mv: Option<u32>,
    facts: &AdcFacts,
) -> io::Result<AdcReading> {
    let (lowest, highest) = facts.raw;
    let raw = i32::try_from(sample.raw).ok();
    let Some(raw) = raw.filter(|raw| (lowest..=highest).contains(raw)) else {
        let message = format!(
            "the kernel returned {}, but this converter gives from {lowest} to {highest}, so \
             it was not turned into volts",
            sample.raw
        );
        return Err(io::Error::new(io::ErrorKind::InvalidData, message));
    };
    let mut notes = Vec::new();
    if let Some(first) = facts.first_pin {
        notes.push(format!(
            "Channel {channel} is number {} of the pins configured as analog, in order from \
             {first}.",
            channel + 1
        ));
    }
    if let Some(pin) = facts.pin(channel) {
        notes.push(format!("Channel {channel} is {pin}."));
    }
    // An impossible scale is the same as none.
    let reported = sample
        .scale
        .filter(|scale| scale.is_finite() && *scale > 0.0);
    let doubt = match facts.scale {
        AdcScale::KernelExcept(value, reason) if reported == Some(value) => Some(reason),
        AdcScale::Ignored(reason) => Some(reason),
        _ => None,
    };
    let (scale, reference) = match (declared_mv, reported.filter(|_| doubt.is_none())) {
        (Some(declared), _) => (
            Some(f64::from(declared) / facts.steps()),
            format!("{} V, declared by the user", f64::from(declared) / 1000.0),
        ),
        (None, Some(scale)) => {
            // Without the noise of the last digits of the kernel.
            let volts = (scale * facts.steps()).round() / 1000.0;
            (Some(scale), format!("{volts} V, {}", facts.reference))
        }
        (None, None) => {
            notes.push(match doubt {
                Some(reason) => format!(
                    "Volts were not calculated: {reason}. Measure the supply and declare it with \
                     `--reference`."
                ),
                None => "Volts were not calculated: the kernel does not report the reference. \
                         Declare it with `--reference`."
                    .into(),
            });
            (None, "unknown".into())
        }
    };
    let at_lowest = lowest < 0 && raw == lowest;
    let saturated = raw == highest || at_lowest;
    if saturated {
        let side = if at_lowest { "lower" } else { "higher" };
        notes.push(format!(
            "The reading is at the end of the range, so the real voltage may be {side}."
        ));
    }
    let steps = f64::from(raw) + sample.offset;
    Ok(AdcReading {
        channel,
        raw,
        min_raw: lowest,
        max_raw: highest,
        scale_known: scale.is_some(),
        scale_mv: scale.unwrap_or_default(),
        millivolts: scale.map_or(0.0, |scale| scale * steps),
        reference,
        saturated,
        notes,
    })
}

/// The channels that a bridge has.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Channels(pub Vec<u32>);

impl Recorded for Channels {
    fn details(&self) -> serde_json::Value {
        json!({ "channels": self.0 })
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
    use crate::{
        bridges::{self, Protocol},
        devices,
    };

    fn facts(vendor: u16, product: u16) -> &'static AdcFacts {
        let bridge = bridges::find(vendor, product).expect("it is in the table");
        bridge.adc.as_ref().expect("it has an ADC")
    }

    /// With an MCP2221.
    fn convert(channel: u32, sample: Sample, declared: Option<u32>) -> AdcReading {
        super::convert(channel, sample, declared, facts(0x04d8, 0x00dd)).expect("possible")
    }

    /// With the simulated board, which has 12 bits and sign.
    fn board(raw: i64, scale: f64) -> io::Result<AdcReading> {
        super::convert(0, sample(raw, scale), None, facts(0x1209, 0x0002))
    }

    fn sample(raw: i64, scale: f64) -> Sample {
        Sample {
            raw,
            scale: Some(scale),
            offset: 0.0,
        }
    }

    #[test]
    fn other_converters_use_their_own_facts() {
        // Half of 3.3 V with 12 bits, whose scale is under 1 mV.
        let reading = board(1024, 3300.0 / 2048.0).expect("possible");
        assert!((reading.millivolts - 1650.0).abs() < 1e-9 && !reading.saturated);
        assert_eq!((reading.min_raw, reading.max_raw), (-2048, 2047));
        assert_eq!(reading.reference, "3.3 V, of the board");
        assert_eq!(reading.notes, [""; 0], "no pin of the MCP2221");
        let reading = board(-100, 0.5).expect("possible");
        assert!((reading.millivolts + 50.0).abs() < 1e-9 && !reading.saturated);

        for (raw, side) in [(-2048, "lower"), (2047, "higher")] {
            let reading = board(raw, 0.5).expect("possible");
            assert!(reading.saturated && reading.notes[0].contains(side));
        }
        for raw in [-2049, 2048, i64::MAX] {
            let error = board(raw, 0.5).expect_err("it has 12 bits").to_string();
            assert!(error.contains(&raw.to_string()), "{error}");
            assert!(error.contains("from -2048 to 2047"), "{error}");
        }
    }

    #[test]
    fn a_wrong_scale_is_ignored_and_an_offset_is_added() {
        let facts = AdcFacts {
            raw: (0, 4095),
            references_mv: (3300, 3300),
            scale: AdcScale::Ignored("the driver gives volts"),
            reference: "",
            first_pin: None,
            channels: None,
        };
        let reading = super::convert(0, sample(2048, 0.8), None, &facts).expect("possible");
        assert!(!reading.scale_known && reading.notes[0].contains("the driver gives volts"));
        let reading = super::convert(0, sample(2048, 0.8), Some(3300), &facts);
        let reading = reading.expect("possible");
        assert!((reading.millivolts - 1650.0).abs() < 1e-9 && !reading.saturated);

        let moved = Sample {
            offset: -48.0,
            ..sample(2048, 1.0)
        };
        let reading = super::convert(0, moved, Some(4096), &facts).expect("possible");
        assert!((reading.millivolts - 2000.0).abs() < 1e-9);
    }

    #[test]
    fn an_mcp2221_never_gives_more_than_10_bits() {
        let facts = facts(0x04d8, 0x00dd);
        let error = super::convert(0, sample(3000, 2.0), None, facts);
        assert!(
            error
                .expect_err("too many bits")
                .to_string()
                .contains("3000")
        );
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
            offset: 0.0,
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

        assert_eq!(adapter.channels().expect("it lists"), [0; 0]);
        write("in_voltage0_raw", "731\n");
        write("in_voltage2_raw", "5\n");
        write("in_voltage0-voltage1_raw", "5\n");
        assert_eq!(adapter.channels().expect("it lists"), [0, 2]);
        let expected = Sample {
            raw: 731,
            scale: None,
            offset: 0.0,
        };
        assert_eq!(adapter.sample(0).expect("it reads"), expected);
        write("in_voltage_scale", "2\n");
        assert_eq!(adapter.sample(0).expect("it reads"), sample(731, 2.0));
        write("in_voltage0_scale", "4\n");
        write("in_voltage0_offset", "-3\n");
        let expected = Sample {
            offset: -3.0,
            ..sample(731, 4.0)
        };
        assert_eq!(adapter.sample(0).expect("it reads"), expected);
        write("in_voltage0_raw", "nonsense\n");
        let error = adapter.sample(0).expect_err("it is not a number");
        assert!(error.to_string().contains("nonsense"));

        sysfs.unplug("1-2");
        let error = adapter.sample(0).expect_err("it is gone");
        assert_eq!(Errno::from_io_error(&error), Some(Errno::NODEV));
    }
}
