// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Turns failures into errors that say what happened and what to do.

use std::{io, time::Duration};

use interpres_client::{ApiError, ErrorCode};
use rustix::io::Errno;

use crate::{bridges::Bridge, worker::Failure};

/// Explains a failure of an operation on `bus`.
#[must_use]
pub fn explain(bus: &str, bridge: &Bridge, limit: Duration, failure: &Failure) -> ApiError {
    match failure {
        Failure::Kernel(error) => from_kernel(bus, bridge, error),
        Failure::TimedOut => ApiError::new(
            ErrorCode::Timeout,
            format!(
                "The operation did not finish in {} ms, so its outcome is unknown",
                limit.as_millis()
            ),
            "Check that no device holds the lines low. Interpres did not repeat the operation.",
        )
        .on_bus(bus),
        Failure::Degraded => degraded(bus),
        Failure::Crashed => ApiError::new(
            ErrorCode::Internal,
            "The operation ended by an internal error, so its outcome is unknown",
            "Release the bus and try again. Report it with the daemon's log.",
        )
        .on_bus(bus),
    }
}

/// The bus still runs an operation that nobody waits for.
#[must_use]
pub fn degraded(bus: &str) -> ApiError {
    ApiError::new(
        ErrorCode::Degraded,
        "An earlier operation is still blocked in the kernel, so nothing else was sent",
        "Free the bus lines, or disconnect the bridge and connect it again.",
    )
    .on_bus(bus)
}

/// Explains an error of the kernel. It always keeps the original one.
#[must_use]
pub fn from_kernel(bus: &str, bridge: &Bridge, error: &io::Error) -> ApiError {
    // It already says what happened.
    let inner = error
        .get_ref()
        .and_then(|inner| inner.downcast_ref::<ApiError>());
    if let Some(explained) = inner {
        return explained.clone().on_bus(bus);
    }
    let errno = Errno::from_io_error(error);
    if errno.is_none() && error.kind() == io::ErrorKind::Unsupported {
        return unsupported(bus, error.to_string());
    }
    let (code, message, action) = match errno {
        // What the kernel says about a terminal without its device.
        Some(Errno::IO) if bus.contains("/uart") => (
            ErrorCode::Disconnected,
            "The port is no longer available, so the operation was not confirmed",
            "Connect the bridge again and check the cable.",
        ),
        Some(errno) if bridge.no_answer == Some(errno) => {
            if bridge.no_answer_is_ambiguous {
                (
                    ErrorCode::NoResponse,
                    "No response observed, or the bus is stuck: this bridge reports both the same way",
                    "Check the address, power, wiring and pull-up resistors.",
                )
            } else {
                (
                    ErrorCode::NoResponse,
                    "No response observed",
                    "Check the address, power and wiring.",
                )
            }
        }
        Some(Errno::NOENT) if bus.ends_with("/gpio") => (
            ErrorCode::Unsupported,
            "The pin has another function, so it was left as it is",
            "Use another line, or change the function in the bridge's configuration.",
        ),
        Some(Errno::NOENT) if bus.ends_with("/adc") => (
            ErrorCode::Unsupported,
            "There is no such channel: its pin is not configured as analog",
            "Channels are numbered from 0. See `docs/protocols/adc.md`.",
        ),
        Some(Errno::NODEV | Errno::NOENT | Errno::SHUTDOWN | Errno::PIPE) => (
            ErrorCode::Disconnected,
            "The bridge is no longer available, so the operation was not confirmed",
            "Connect the bridge again and check the cable.",
        ),
        Some(Errno::ACCESS | Errno::PERM) => (
            ErrorCode::PermissionDenied,
            "The system does not let Interpres use this device",
            "Install the udev rules and connect the bridge again.",
        ),
        Some(Errno::TIMEDOUT) => (
            ErrorCode::Timeout,
            "The kernel stopped waiting for the bridge, so the outcome is unknown",
            "Check that no device holds the lines low.",
        ),
        Some(Errno::BUSY) => (
            ErrorCode::Busy,
            "Another program or kernel driver is using it",
            "Close the other program.",
        ),
        Some(Errno::MSGSIZE) => (
            ErrorCode::Unsupported,
            "The kernel does not accept a transfer of this size, so nothing was sent",
            "Send fewer bytes, or raise `bufsiz` of the `spidev` module.",
        ),
        Some(Errno::OPNOTSUPP | Errno::INVAL) => (
            ErrorCode::Unsupported,
            "The bridge's driver does not accept this operation",
            "Check the bridge's limits with `interpres-cli bridges`.",
        ),
        _ => (
            ErrorCode::BusFailure,
            "The operation failed",
            "Check the wiring and the bridge's connection.",
        ),
    };
    // Some drivers tell apart what others do not.
    let i2c = bus
        .rsplit('/')
        .next()
        .is_some_and(|own| own.starts_with("i2c"));
    let own = bridge.i2c_errors.iter().filter(|_| i2c);
    let own = own.into_iter().find(|(own, ..)| Some(*own) == errno);
    let (message, action) = own.map_or((message, action), |(_, message, action)| (message, action));
    let mut result = ApiError::new(code, format!("{message} ({error})"), action).on_bus(bus);
    result.errno = error.raw_os_error();
    result
}

/// A request that the bridge cannot meet. Nothing was sent.
#[must_use]
pub fn unsupported(bus: &str, message: impl Into<String>) -> ApiError {
    ApiError::new(
        ErrorCode::Unsupported,
        message,
        "Nothing was sent. Change the request or use another bridge.",
    )
    .on_bus(bus)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridges;

    const LIMIT: Duration = Duration::from_millis(500);

    fn mcp2221() -> &'static Bridge {
        bridges::find(0x04d8, 0x00dd).expect("it is in the table")
    }

    fn cp2112() -> &'static Bridge {
        bridges::find(0x10c4, 0xea90).expect("it is in the table")
    }

    fn kernel(bridge: &Bridge, errno: Errno) -> ApiError {
        let failure = Failure::Kernel(errno.into());
        let error = explain("x/i2c", bridge, LIMIT, &failure);
        assert_eq!(error.errno, Some(errno.raw_os_error()));
        assert_eq!(error.bus.as_deref(), Some("x/i2c"));
        assert!(error.message.contains("os error"), "{error}");
        assert!(!error.action.is_empty());
        error
    }

    #[test]
    fn each_bridge_reports_silence_in_its_own_way() {
        let error = kernel(mcp2221(), Errno::NXIO);
        assert_eq!(error.code, ErrorCode::NoResponse);
        assert!(!error.message.contains("stuck"));

        // The CP2112 driver cannot tell silence from a stuck bus, and we say so.
        let error = kernel(cp2112(), Errno::TIMEDOUT);
        assert_eq!(error.code, ErrorCode::NoResponse);
        assert!(error.message.contains("stuck"));

        assert_eq!(kernel(mcp2221(), Errno::TIMEDOUT).code, ErrorCode::Timeout);
    }

    #[test]
    fn known_kernel_errors_have_their_own_code() {
        for (errno, code) in [
            (Errno::NODEV, ErrorCode::Disconnected),
            (Errno::SHUTDOWN, ErrorCode::Disconnected),
            (Errno::ACCESS, ErrorCode::PermissionDenied),
            (Errno::BUSY, ErrorCode::Busy),
            (Errno::OPNOTSUPP, ErrorCode::Unsupported),
            (Errno::IO, ErrorCode::BusFailure),
        ] {
            assert_eq!(kernel(mcp2221(), errno).code, code, "{errno:?}");
        }
    }

    #[test]
    fn a_driver_that_tells_errors_apart_has_its_own_texts() {
        let pico = bridges::find(0x1d50, 0x6170).expect("it is in the table");
        for (errno, code, text) in [
            (Errno::NXIO, ErrorCode::NoResponse, "No response observed"),
            (Errno::IO, ErrorCode::BusFailure, "refused a byte"),
            (Errno::TIMEDOUT, ErrorCode::Timeout, "outcome is unknown"),
            (Errno::AGAIN, ErrorCode::BusFailure, "Another master"),
        ] {
            let error = kernel(pico, errno);
            assert_eq!(error.code, code);
            assert!(error.message.contains(text), "{error}");
        }
        let failure = Failure::Kernel(Errno::IO.into());
        let error = explain("x/i2c2", pico, LIMIT, &failure);
        assert!(error.message.contains("refused a byte"), "{error}");
        let error = explain("x/spi", pico, LIMIT, &failure);
        assert!(!error.message.contains("refused a byte"), "{error}");
    }

    #[test]
    fn a_time_limit_never_promises_an_outcome() {
        let error = explain("x/i2c", mcp2221(), LIMIT, &Failure::TimedOut);
        assert_eq!(error.code, ErrorCode::Timeout);
        assert!(error.message.contains("500 ms"));
        assert!(error.message.contains("unknown"));
    }
}
