// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! GPIO lines. An output belongs to a client and returns to input after it.

use std::{collections::BTreeMap, io, path::PathBuf, time::Duration};

use gpiocdev::{
    Chip, Request,
    line::{Direction, Value},
};
use interpres_client::{GpioDirection, GpioLine};
use rustix::io::Errno;
use serde_json::json;

use crate::{authorization::WritePermit, devices::Node, operations::Recorded};

/// Limit of an operation. The MCP2221 driver waits up to 4 s for its bridge.
pub const LIMIT: Duration = Duration::from_secs(10);

const CONSUMER: &str = "interpres";

/// A chip with GPIO lines.
pub trait Adapter: Send {
    /// Describes every line without changing any.
    ///
    /// # Errors
    ///
    /// Passes on the kernel's error.
    fn lines(&mut self) -> io::Result<Vec<GpioLine>>;

    /// Reads a line without changing its direction.
    ///
    /// # Errors
    ///
    /// Passes on the kernel's error. `ENOENT` means that the pin has another
    /// function.
    fn get(&mut self, line: u32) -> io::Result<bool>;

    /// Makes a line an output and keeps it.
    ///
    /// # Errors
    ///
    /// Passes on the kernel's error.
    fn set(&mut self, line: u32, high: bool, permit: &WritePermit) -> io::Result<()>;

    /// Lines that are kept as outputs.
    fn outputs(&self) -> Vec<u32>;

    /// Returns an output to input and stops keeping it.
    ///
    /// # Errors
    ///
    /// Passes on the kernel's error. The line may still be an output.
    fn release(&mut self, line: u32) -> io::Result<()>;
}

/// A chip of this computer, already checked to belong to a bridge.
pub struct KernelAdapter {
    node: Node,
    outputs: BTreeMap<u32, Request>,
}

impl KernelAdapter {
    #[must_use]
    pub fn new(node: &Node) -> Self {
        Self {
            node: node.clone(),
            outputs: BTreeMap::new(),
        }
    }

    /// Path of the chip, after checking that it is still the same one.
    fn path(&self) -> io::Result<PathBuf> {
        self.node.open().map_err(|error| {
            // `ENOENT` means something else during an operation.
            match Errno::from_io_error(&error) {
                Some(Errno::NOENT | Errno::NXIO) => Errno::NODEV.into(),
                _ => error,
            }
        })?;
        Ok(PathBuf::from("/dev").join(self.node.name()))
    }
}

impl Adapter for KernelAdapter {
    fn lines(&mut self) -> io::Result<Vec<GpioLine>> {
        let chip = Chip::from_path(self.path()?).map_err(kernel_error)?;
        let mut lines = Vec::new();
        for info in chip.line_info_iter().map_err(kernel_error)? {
            let info = info.map_err(kernel_error)?;
            lines.push(GpioLine {
                line: info.offset,
                name: info.name,
                direction: match info.direction {
                    Direction::Input => GpioDirection::Input,
                    Direction::Output => GpioDirection::Output,
                },
                used_by: match (info.used, info.consumer.is_empty()) {
                    (false, _) => String::new(),
                    (true, true) => "unknown".into(),
                    (true, false) => info.consumer,
                },
            });
        }
        Ok(lines)
    }

    fn get(&mut self, line: u32) -> io::Result<bool> {
        if let Some(request) = self.outputs.get(&line) {
            return request.value(line).map(Into::into).map_err(kernel_error);
        }
        let request = Request::builder()
            .on_chip(self.path()?)
            .with_consumer(CONSUMER)
            .with_line(line)
            .as_is()
            .request()
            .map_err(kernel_error)?;
        request.value(line).map(Into::into).map_err(kernel_error)
    }

    fn set(&mut self, line: u32, high: bool, _permit: &WritePermit) -> io::Result<()> {
        let value = Value::from(high);
        if let Some(request) = self.outputs.get(&line) {
            return request
                .set_value(line, value)
                .map(|_| ())
                .map_err(kernel_error);
        }
        let request = Request::builder()
            .on_chip(self.path()?)
            .with_consumer(CONSUMER)
            .with_line(line)
            .as_output(value)
            .request()
            .map_err(kernel_error)?;
        self.outputs.insert(line, request);
        Ok(())
    }

    fn outputs(&self) -> Vec<u32> {
        self.outputs.keys().copied().collect()
    }

    fn release(&mut self, line: u32) -> io::Result<()> {
        let Some(request) = self.outputs.get(&line) else {
            return Ok(());
        };
        let mut config = request.config();
        config.with_line(line).as_input();
        request.reconfigure(&config).map_err(kernel_error)?;
        self.outputs.remove(&line);
        Ok(())
    }
}

/// The daemon releases outputs before this. It is the last resort if it could not.
impl Drop for KernelAdapter {
    fn drop(&mut self) {
        for line in self.outputs() {
            if let Err(error) = self.release(line) {
                eprintln!("interpres: line {line} may still be an output: {error}");
            }
        }
    }
}

fn kernel_error(error: gpiocdev::Error) -> io::Error {
    match error {
        gpiocdev::Error::Os(errno) | gpiocdev::Error::Uapi(_, gpiocdev_uapi::Error::Os(errno))
            if errno.0 != 0 =>
        {
            io::Error::from_raw_os_error(errno.0)
        }
        other => io::Error::other(other.to_string()),
    }
}

/// Sets an output and checks it. The MCP2221 driver does not report a failure to
/// set the value of a new output, so only reading it back proves the result.
///
/// # Errors
///
/// Passes on the kernel's error, or says that the line has the other value.
pub fn set(
    adapter: &mut dyn Adapter,
    line: u32,
    high: bool,
    permit: &WritePermit,
) -> io::Result<Level> {
    adapter.set(line, high, permit)?;
    if adapter.get(line)? == high {
        return Ok(Level { line, high });
    }
    let level = |high| if high { "high" } else { "low" };
    Err(io::Error::other(format!(
        "line {line} is now an output set {}, but it reads {}: something may be forcing it",
        level(high),
        level(!high)
    )))
}

/// Returns every output to input, even if some of them fail.
///
/// # Errors
///
/// Passes on the first error, after trying all of them.
pub fn release_all(adapter: &mut dyn Adapter) -> io::Result<Released> {
    let lines = adapter.outputs();
    let mut failure = None;
    for line in &lines {
        if let Err(error) = adapter.release(*line) {
            failure.get_or_insert(error);
        }
    }
    failure.map_or(Ok(Released(lines)), Err)
}

/// Why a bridge cannot announce edges. None of the known ones can.
#[must_use]
pub fn no_edges(slug: &str) -> &'static str {
    match slug {
        "cp2112" => {
            "The CP2112 has no interrupts: its driver reads the lines every few milliseconds, so \
             short pulses would be lost and the times would be wrong"
        }
        _ => "This bridge's driver has no interrupts, so it cannot announce edges",
    }
}

/// Value of a line.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Level {
    pub line: u32,
    pub high: bool,
}

impl Recorded for Level {
    fn details(&self) -> serde_json::Value {
        json!({ "line": self.line, "high": self.high })
    }
}

/// Lines that are inputs again.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Released(pub Vec<u32>);

impl Recorded for Released {
    fn details(&self) -> serde_json::Value {
        json!({ "inputs": self.0 })
    }
}

impl Recorded for Vec<GpioLine> {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::GpioChip;

    fn permit() -> WritePermit {
        WritePermit::for_tests("x/gpio", "session")
    }

    #[test]
    fn listing_and_reading_change_nothing() {
        let chip = GpioChip::new(4);
        chip.drive(2, true);
        let mut adapter = chip.adapter();
        let lines = adapter.lines().expect("it works");
        assert_eq!(lines.len(), 4);
        assert!(adapter.get(2).expect("it reads"));
        assert!(!adapter.get(0).expect("it reads"));
        let after = adapter.lines().expect("it works");
        assert_eq!(after, lines);
        assert!(after.iter().all(|l| l.direction == GpioDirection::Input));
    }

    #[test]
    fn an_output_is_checked_by_reading_it() {
        let chip = GpioChip::new(4);
        let mut adapter = chip.adapter();
        let level = set(&mut *adapter, 0, true, &permit()).expect("it works");
        assert_eq!(
            level,
            Level {
                line: 0,
                high: true
            }
        );
        chip.force(1, false);
        let error = set(&mut *adapter, 1, true, &permit()).expect_err("it is forced");
        assert!(error.to_string().contains("reads low"), "{error}");
        // It is still an output, so it must be released too.
        assert_eq!(adapter.outputs(), [0, 1]);
        let released = release_all(&mut *adapter).expect("it works");
        assert_eq!(released, Released(vec![0, 1]));
        assert!(chip.outputs().is_empty());
    }

    #[test]
    fn a_failure_to_release_does_not_stop_the_others() {
        let chip = GpioChip::new(4);
        let mut adapter = chip.adapter();
        for line in 0..3 {
            set(&mut *adapter, line, true, &permit()).expect("it works");
        }
        chip.fail_release(1);
        assert!(release_all(&mut *adapter).is_err());
        assert_eq!(chip.outputs(), [1]);
    }

    #[test]
    fn a_pin_with_another_function_is_left_alone() {
        let chip = GpioChip::new(4);
        chip.set_other_function(3);
        let mut adapter = chip.adapter();
        let error = set(&mut *adapter, 3, true, &permit()).expect_err("it is not GPIO");
        assert_eq!(Errno::from_io_error(&error), Some(Errno::NOENT));
        assert_eq!(adapter.outputs(), Vec::<u32>::new());
    }

    #[test]
    fn the_kernel_errors_keep_their_number() {
        let error = gpiocdev::Error::from(io::Error::from_raw_os_error(16));
        assert_eq!(kernel_error(error).raw_os_error(), Some(16));
    }
}
