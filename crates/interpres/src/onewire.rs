// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! 1-Wire through the netlink interface of the kernel, where each command is sent once.
//! The files of its thermometers repeat them, so they are not used.

mod netlink;

use std::{
    fs, io, thread,
    time::{Duration, Instant},
};

use interpres_client::{
    ApiError, ErrorCode, OneWireDevice, OneWireSearch, OneWireStatus, OneWireTemperature,
};
use interpres_decoders::onewire::{self, Doubt, Lost, Number, Search, Step};
use rustix::io::Errno;
use serde_json::{Value, json};

use crate::{authorization::WritePermit, devices::Node, operations::Recorded};

/// Limit of a look at the state, which sends nothing to the bus.
pub const STATUS_LIMIT: Duration = Duration::from_secs(3);
/// Limit of a search, whose time grows with the devices.
pub const SEARCH_LIMIT: Duration = Duration::from_secs(30);
/// When a search gives up by itself, with an error that says how far it went.
const SEARCH_END: Duration = Duration::from_secs(25);
/// Limit of a measurement: two messages and the wait between them.
pub const MEASURE_LIMIT: Duration = Duration::from_secs(10);

/// File of the GPIO device of the board that turns the bus on.
pub const SWITCH: &str = "onewire";
/// File next to it, with the name of the bus.
const MASTER: &str = "onewire_master";

/// A 1-Wire bus. Everything that it sends needs a permit, even to read.
pub trait Adapter: Send {
    /// Whether the bus can be used. Nothing is sent.
    ///
    /// # Errors
    ///
    /// Passes on the kernel's error.
    fn status(&mut self) -> io::Result<OneWireStatus>;

    /// Asks every device for its number. Nobody is an empty list.
    ///
    /// # Errors
    ///
    /// Fails if the answers cannot be followed, or passes on the kernel's error.
    fn search(&mut self, permit: &WritePermit) -> io::Result<Vec<[u8; 8]>>;

    /// Resets the bus, writes these bytes and reads as many as `length`, once.
    ///
    /// # Errors
    ///
    /// Fails if nobody answers the reset, or passes on the kernel's error.
    fn exchange(
        &mut self,
        written: &[u8],
        length: usize,
        permit: &WritePermit,
    ) -> io::Result<Vec<u8>>;
}

/// The bus of a board, already checked to belong to a bridge.
pub struct KernelAdapter(Node);

impl KernelAdapter {
    #[must_use]
    pub fn new(node: &Node) -> Self {
        Self(node.clone())
    }

    /// The number of the bus now, or none if it is off. It changes when it is turned on.
    fn master(&self) -> io::Result<Option<u32>> {
        let read = |name: &str| fs::read_to_string(self.0.sysfs().join(name));
        if read(SWITCH)?.trim() != "1" {
            return Ok(None);
        }
        let name = read(MASTER)?;
        let number = name.trim().strip_prefix("w1_bus_master");
        // It was turned off in the middle.
        let number = number.and_then(|number| number.parse().ok());
        number.ok_or(Errno::NODEV.into()).map(Some)
    }

    /// Does something with the bus, and makes sure that it was the same one until the end.
    fn with<T>(&self, action: impl FnOnce(u32) -> io::Result<T>) -> io::Result<T> {
        let master = self.master()?.ok_or_else(|| off(&self.status_off()))?;
        if !netlink::masters()?.contains(&master) {
            return Err(Errno::NODEV.into());
        }
        let result = action(master)?;
        if self.master()? != Some(master) {
            return Err(Errno::NODEV.into());
        }
        Ok(result)
    }

    fn status_off(&self) -> OneWireStatus {
        OneWireStatus {
            on: false,
            switch: self.0.sysfs().join(SWITCH).display().to_string(),
            problem: String::new(),
        }
    }
}

impl Adapter for KernelAdapter {
    fn status(&mut self) -> io::Result<OneWireStatus> {
        let off = self.status_off();
        let Some(master) = self.master()? else {
            return Ok(off);
        };
        let problem = match netlink::masters() {
            Ok(masters) if masters.contains(&master) => String::new(),
            Ok(_) => return Err(Errno::NODEV.into()),
            Err(error) if error.kind() == io::ErrorKind::Unsupported => error.to_string(),
            Err(error) => return Err(error),
        };
        Ok(OneWireStatus {
            on: true,
            problem,
            ..off
        })
    }

    fn search(&mut self, _: &WritePermit) -> io::Result<Vec<[u8; 8]>> {
        self.with(|master| find(&mut |step| netlink::search_step(master, step), SEARCH_END))
    }

    fn exchange(&mut self, written: &[u8], length: usize, _: &WritePermit) -> io::Result<Vec<u8>> {
        self.with(|master| netlink::exchange(master, written, length))
    }
}

/// Does every step of a search.
fn find(
    step: &mut dyn FnMut(&Step) -> io::Result<Vec<u8>>,
    limit: Duration,
) -> io::Result<Vec<[u8; 8]>> {
    let start = Instant::now();
    let mut search = Search::default();
    let mut answered = false;
    while let Some(next) = search.step() {
        if start.elapsed() > limit {
            return Err(unfinished(ErrorCode::Timeout, "it takes too long", &search));
        }
        let read = match step(&next) {
            Err(error) if is_silence(&error) => {
                if answered {
                    return Err(lost(Lost::Silence, &search));
                }
                return Ok(Vec::new());
            }
            read => read?,
        };
        search.answer(&read).map_err(|why| lost(why, &search))?;
        answered = true;
    }
    Ok(search.found().iter().map(|own| own.to_wire()).collect())
}

fn is_silence(error: &io::Error) -> bool {
    let own = error.get_ref().and_then(|own| own.downcast_ref());
    own.is_some_and(|own: &ApiError| own.code == ErrorCode::NoResponse)
}

fn lost(why: Lost, search: &Search) -> io::Error {
    let code = match why {
        Lost::Silence => ErrorCode::NoResponse,
        Lost::LowLine | Lost::TooMany => ErrorCode::BusFailure,
    };
    unfinished(code, &why.to_string(), search)
}

/// A list that is not whole would look like one without the devices that are missing.
fn unfinished(code: ErrorCode, why: &str, search: &Search) -> io::Error {
    let found = search.found().len();
    io::Error::other(ApiError::new(
        code,
        format!("The search did not end: {why}. Devices until then: {found}"),
        "Check the cable, the pull-up resistor and the supply of each device, and search again.",
    ))
}

/// The bus is off. Turning it on takes a pin away from GPIO, so a person decides it.
fn off(status: &OneWireStatus) -> io::Error {
    io::Error::other(ApiError::new(
        ErrorCode::Unsupported,
        "The 1-Wire bus is off, so nothing was sent",
        format!(
            "Turn it on with `echo 1 | sudo tee {}`. Its pin stops being GPIO.",
            status.switch
        ),
    ))
}

/// Nobody answered. The bridge says the same if the line is shorted.
#[must_use]
pub fn no_answer() -> io::Error {
    io::Error::other(ApiError::new(
        ErrorCode::NoResponse,
        "No response observed in the 1-Wire bus",
        "Check the pull-up resistor of 4.7 kΩ, the supply of the device, and that the line is \
         not shorted.",
    ))
}

/// Looks for devices.
///
/// # Errors
///
/// Passes on the kernel's error.
pub fn search(adapter: &mut dyn Adapter, permit: &WritePermit) -> io::Result<OneWireSearch> {
    let mut numbers: Vec<_> = adapter
        .search(permit)?
        .into_iter()
        .map(Number::from_wire)
        .collect();
    numbers.sort_unstable();
    numbers.dedup();
    let describe = |number: &Number| OneWireDevice {
        number: number.to_string(),
        family: number.family(),
        valid: number.is_valid(),
        model: number.model().unwrap_or_default().into(),
    };
    Ok(OneWireSearch {
        devices: numbers.iter().map(describe).collect(),
    })
}

/// Understands the number of a thermometer that can be read.
///
/// # Errors
///
/// Says why it cannot. Nothing is sent.
pub fn check(number: &str) -> Result<Number, String> {
    let number: Number = number
        .parse()
        .map_err(|error| format!("`{number}`: {error}"))?;
    if number.family() != onewire::DS18B20 {
        return Err(format!(
            "{number} is of the family {:02x}, and only the DS18B20, of the family 28, can be read",
            number.family()
        ));
    }
    Ok(number)
}

/// Every byte that a measurement writes.
#[must_use]
pub fn commands(number: Number) -> Vec<u8> {
    [number.measure(), number.read_memory()].concat()
}

/// Measures once with a DS18B20 and reads the result.
///
/// # Errors
///
/// Fails if it does not answer or the answer is doubtful.
pub fn measure(
    adapter: &mut dyn Adapter,
    number: Number,
    permit: &WritePermit,
) -> io::Result<OneWireTemperature> {
    adapter.exchange(&number.measure(), 0, permit)?;
    // How long it takes depends on its resolution, which is not known before reading it.
    thread::sleep(Duration::from_millis(onewire::CONVERSION_MS));
    let read = adapter.exchange(&number.read_memory(), 9, permit)?;
    let memory: [u8; 9] = read[..].try_into().map_err(|_| Errno::PROTO)?;
    let temperature = onewire::ds18b20(&memory).map_err(|doubt| doubtful(doubt, &memory))?;
    Ok(OneWireTemperature {
        number: number.to_string(),
        celsius: temperature.celsius(),
        resolution_bits: temperature.resolution_bits,
        may_be_initial: temperature.may_be_initial(),
        memory: memory.into(),
    })
}

fn doubtful(doubt: Doubt, memory: &[u8]) -> io::Error {
    let (code, action) = match doubt {
        Doubt::Silence => (
            ErrorCode::NoResponse,
            "Check that this thermometer is connected, its supply and the pull-up resistor.",
        ),
        Doubt::LowLine => (
            ErrorCode::BusFailure,
            "Disconnect the devices, and look for a short between the line and GND.",
        ),
        Doubt::Crc { .. } => (
            ErrorCode::BusFailure,
            "Check the cable, its length and the pull-up resistor.",
        ),
        Doubt::Configuration(_) | Doubt::Range(_) => (
            ErrorCode::BusFailure,
            "It may be a copy that behaves in another way. Compare it with another thermometer.",
        ),
    };
    let read: Vec<_> = memory.iter().map(|byte| format!("{byte:02x}")).collect();
    let message = match doubt {
        Doubt::Silence => format!("No response observed: {doubt}"),
        _ => format!(
            "There is no temperature: {doubt} (read: {})",
            read.join(" ")
        ),
    };
    io::Error::other(ApiError::new(code, message, action))
}

impl Recorded for OneWireStatus {
    fn details(&self) -> Value {
        json!({ "on": self.on, "problem": self.problem })
    }
}

impl Recorded for OneWireSearch {
    fn details(&self) -> Value {
        json!(self)
    }
}

impl Recorded for OneWireTemperature {
    fn read(&self) -> &[u8] {
        &self.memory
    }

    fn details(&self) -> Value {
        json!({
            "celsius": self.celsius,
            "resolution_bits": self.resolution_bits,
            "may_be_initial": self.may_be_initial,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn error(found: io::Result<Vec<[u8; 8]>>) -> ApiError {
        let error = found.expect_err("it did not end").into_inner();
        *error
            .and_then(|own| own.downcast().ok())
            .expect("it is ours")
    }

    #[test]
    fn a_search_that_does_not_end_gives_no_list() {
        let long = Duration::from_secs(9);
        let nobody = find(&mut |_| Err(no_answer()), long);
        assert_eq!(
            nobody.expect("nobody is not a failure"),
            Vec::<[u8; 8]>::new()
        );

        // Every bit is 0 until the device leaves.
        let mut steps = 0;
        let mut leaves = |_: &Step| {
            steps += 1;
            if steps > 1 {
                Err(no_answer())
            } else {
                Ok(vec![0xfe; 24])
            }
        };
        let left = error(find(&mut leaves, long));
        assert_eq!(left.code, ErrorCode::NoResponse);
        assert!(left.message.contains("stopped answering"), "{left:?}");

        let low = error(find(&mut |_| Ok(vec![0; 24]), long));
        assert_eq!(low.code, ErrorCode::BusFailure);
        let late = error(find(&mut |_| Ok(vec![0xfe; 24]), Duration::ZERO));
        assert_eq!(late.code, ErrorCode::Timeout);
        let other = find(&mut |_| Err(Errno::NODEV.into()), long).expect_err("the bus left");
        assert_eq!(Errno::from_io_error(&other), Some(Errno::NODEV));
    }
}
