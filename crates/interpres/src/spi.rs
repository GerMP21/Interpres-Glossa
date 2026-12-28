// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! SPI transfers.
//!
//! SPI has no acknowledgment. Success only means that the bridge moved the bytes,
//! never that a chip answered.

use std::{
    io,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use interpres_client::{ApiError, ErrorCode, LimitSource, SpiData, SpiTransferRequest};
use rustix::io::Errno;
use serde_json::{Value, json};
use spidev::{SpiModeFlags, Spidev, SpidevOptions, SpidevTransfer};

use crate::{
    authorization::WritePermit,
    bridges::{Bridge, SpiLimits},
    devices::Node,
    operations::Recorded,
};

/// Limit of a transfer. The kernel gives up on a USB bridge earlier.
pub const LIMIT: Duration = Duration::from_secs(10);

/// How to move the bytes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Settings {
    pub mode: u8,
    /// Highest clock, or none for the bridge's own.
    pub clock_hz: Option<u32>,
    pub cs_high: bool,
    /// Bytes that the driver moves in one piece.
    pub max_segment: usize,
}

/// A chip select of an SPI bridge.
pub trait Adapter: Send {
    /// Sends `data` in one activation of CS and returns what arrived meanwhile, with
    /// the clock that the driver accepted. Any byte may be a write for the chip.
    ///
    /// # Errors
    ///
    /// Passes on the kernel's error, or explains a setting that was not applied, in
    /// which case nothing was sent.
    fn transfer(
        &mut self,
        settings: &Settings,
        data: &[u8],
        permit: &WritePermit,
    ) -> io::Result<(Vec<u8>, u32)>;
}

/// A chip select of this computer, already checked to belong to a bridge.
///
/// It opens the node for every operation, like the one of I2C.
pub struct KernelAdapter(Node);

impl KernelAdapter {
    #[must_use]
    pub fn new(node: &Node) -> Self {
        Self(node.clone())
    }
}

impl Adapter for KernelAdapter {
    fn transfer(
        &mut self,
        settings: &Settings,
        data: &[u8],
        _permit: &WritePermit,
    ) -> io::Result<(Vec<u8>, u32)> {
        let mut device = Spidev::new(self.0.open()?);
        let mode = mode_flags(settings);
        // Another program may have left other values, so all of them are set.
        let mut options = SpidevOptions::new();
        options.bits_per_word(8).mode(mode);
        if let Some(hz) = settings.clock_hz {
            options.max_speed_hz(hz);
        }
        device.configure(&options)?;
        let applied = device.query_configuration()?;
        check_applied(mode, applied.spi_mode)?;

        let mut received = vec![0; data.len()];
        // Always in both directions: `spi-ch341` in Linux 7.3 follows a null
        // pointer without bytes to send.
        let mut transfers: Vec<_> = data
            .chunks(settings.max_segment)
            .zip(received.chunks_mut(settings.max_segment))
            .map(|(sent, received)| SpidevTransfer::read_write(sent, received))
            .collect();
        device.transfer_multiple(&mut transfers)?;
        drop(transfers);
        Ok((received, applied.max_speed_hz.unwrap_or_default()))
    }
}

/// A chip select of a bridge whose late answers can be taken as the next ones. Once a
/// transfer ends without its answer, there are no more until it is connected again.
pub struct Guarded {
    adapter: Box<dyn Adapter>,
    /// Shared by every chip select of the bridge.
    lost: Arc<AtomicBool>,
}

impl Guarded {
    #[must_use]
    pub fn new(adapter: Box<dyn Adapter>, lost: Arc<AtomicBool>) -> Self {
        Self { adapter, lost }
    }
}

impl Adapter for Guarded {
    fn transfer(
        &mut self,
        settings: &Settings,
        data: &[u8],
        permit: &WritePermit,
    ) -> io::Result<(Vec<u8>, u32)> {
        if self.lost.load(Ordering::Acquire) {
            return Err(io::Error::other(ApiError::new(
                ErrorCode::Degraded,
                "An earlier SPI transfer ended without its answer, which could be taken as the \
                 one of this transfer, so nothing was sent",
                "Disconnect the bridge and connect it again. Its other buses still work.",
            )));
        }
        let result = self.adapter.transfer(settings, data, permit);
        if let Err(error) = &result
            && Errno::from_io_error(error) == Some(Errno::TIMEDOUT)
        {
            self.lost.store(true, Ordering::Release);
        }
        result
    }
}

fn mode_flags(settings: &Settings) -> SpiModeFlags {
    let mut flags = SpiModeFlags::from_bits_retain(settings.mode.into());
    flags.set(SpiModeFlags::SPI_CS_HIGH, settings.cs_high);
    flags
}

/// The driver can adjust the settings without an error.
fn check_applied(asked: SpiModeFlags, applied: Option<SpiModeFlags>) -> io::Result<()> {
    if applied == Some(asked) {
        return Ok(());
    }
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        format!(
            "The driver did not apply the settings: 0x{:x} was asked and it has 0x{:x}",
            asked.bits(),
            applied.map_or(0, |flags| flags.bits())
        ),
    ))
}

/// Checks a request against what the bridge can do, before CS is activated.
///
/// # Errors
///
/// Explains what is wrong with the request.
pub fn plan(request: &SpiTransferRequest, bridge: &Bridge) -> Result<Settings, String> {
    let limits: &SpiLimits = bridge.spi.as_ref().ok_or("The bridge has no SPI")?;
    limits.check(request)?;
    Ok(Settings {
        mode: request.mode,
        clock_hz: (request.clock_hz != 0).then_some(request.clock_hz),
        cs_high: request.cs_high,
        max_segment: limits.max_segment,
    })
}

/// Sends the bytes once.
///
/// # Errors
///
/// Passes on the kernel's error.
pub fn send(
    adapter: &mut dyn Adapter,
    settings: &Settings,
    bridge: &Bridge,
    data: &[u8],
    permit: &WritePermit,
) -> io::Result<SpiData> {
    let (received, accepted_hz) = adapter.transfer(settings, data, permit)?;
    if received.len() != data.len() {
        return Err(Errno::IO.into());
    }
    // `spidev` returns any value it was given, also if the driver ignores it.
    let adjustable = bridge
        .spi
        .as_ref()
        .is_some_and(|spi| spi.clock_hz.is_some());
    Ok(SpiData {
        data: received,
        requested_hz: settings.clock_hz.unwrap_or_default(),
        accepted_hz: if adjustable { accepted_hz } else { 0 },
        effective_clock: LimitSource::Unmeasured,
    })
}

impl Recorded for SpiData {
    fn read(&self) -> &[u8] {
        &self.data
    }

    fn details(&self) -> Value {
        json!({ "accepted_hz": self.accepted_hz, "effective_clock": self.effective_clock })
    }
}

/// Sends `command` and returns `length` bytes that arrive after it.
///
/// # Errors
///
/// Passes on the kernel's error.
pub fn ask(
    adapter: &mut dyn Adapter,
    settings: &Settings,
    command: &[u8],
    length: usize,
    permit: &WritePermit,
) -> io::Result<Vec<u8>> {
    let mut data = command.to_vec();
    data.resize(command.len() + length, 0xff);
    let (mut received, _) = adapter.transfer(settings, &data, permit)?;
    if received.len() != data.len() {
        return Err(Errno::IO.into());
    }
    received.drain(..command.len());
    Ok(received)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{bridges, sim::SpiBus};

    fn bridge() -> &'static Bridge {
        bridges::find(0x1209, 0x0001).expect("the simulated one")
    }

    fn transfer(bus: &SpiBus, request: &SpiTransferRequest) -> io::Result<SpiData> {
        let settings = plan(request, bridge()).map_err(io::Error::other)?;
        let permit = WritePermit::for_tests("x/spi", "s");
        send(
            &mut *bus.adapter(),
            &settings,
            bridge(),
            &request.data,
            &permit,
        )
    }

    #[test]
    fn a_loop_returns_every_byte() {
        let bus = SpiBus::joined();
        let data: Vec<u8> = (0..=255).collect();
        for mode in [0, 3] {
            let request = SpiTransferRequest {
                data: data.clone(),
                mode,
                ..SpiTransferRequest::default()
            };
            assert_eq!(transfer(&bus, &request).expect("it works").data, data);
        }
        assert_eq!(bus.log().len(), 2);
        assert!(bus.log()[1].starts_with("mode 3"));
    }

    #[test]
    fn the_clock_is_never_shown_as_measured() {
        let bus = SpiBus::joined();
        let request = SpiTransferRequest {
            data: vec![1],
            clock_hz: 10_000_000,
            ..SpiTransferRequest::default()
        };
        let result = transfer(&bus, &request).expect("it works");
        assert_eq!(result.requested_hz, 10_000_000);
        assert_eq!(result.accepted_hz, 10_000_000);
        assert_eq!(result.effective_clock, LimitSource::Unmeasured);
    }

    #[test]
    fn a_memory_answers_its_identity_and_content() {
        let bus = SpiBus::flash([0xef, 0x40, 0x18], &[1, 2, 3, 4]);
        let ask = |data: &[u8]| {
            let request = SpiTransferRequest {
                data: data.into(),
                ..SpiTransferRequest::default()
            };
            transfer(&bus, &request).expect("it works").data
        };
        assert_eq!(ask(&[0x9f, 0, 0, 0]), [0xff, 0xef, 0x40, 0x18]);
        assert_eq!(ask(&[0x03, 0, 0, 1, 0, 0])[4..], [2, 3]);
        // Without a chip, the line stays high.
        let bus = SpiBus::default();
        let request = SpiTransferRequest {
            data: vec![0x9f, 0, 0, 0],
            ..SpiTransferRequest::default()
        };
        assert_eq!(transfer(&bus, &request).expect("it works").data, [0xff; 4]);
    }

    #[test]
    fn a_setting_that_was_not_applied_is_an_error() {
        let asked = SpiModeFlags::SPI_MODE_0;
        assert!(check_applied(asked, Some(asked)).is_ok());
        for applied in [None, Some(SpiModeFlags::SPI_LSB_FIRST)] {
            let error = check_applied(asked, applied).expect_err("it differs");
            assert_eq!(error.kind(), io::ErrorKind::Unsupported);
        }
        let settings = Settings {
            mode: 3,
            clock_hz: None,
            cs_high: true,
            max_segment: 1,
        };
        assert_eq!(mode_flags(&settings).bits(), 0x07);
    }
}
