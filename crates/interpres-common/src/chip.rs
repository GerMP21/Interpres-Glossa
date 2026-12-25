// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Reads a known chip and shows values with units.

use std::time::Duration;

use interpres_decoders::profiles::{Profile, Quantity, Start};

use interpres_client::{
    ApiError, Client, ErrorCode, I2cMessage, I2cReadRequest, I2cTransferRequest,
};

/// Times that a chip is asked whether it finished.
const CHECKS: u32 = 5;

/// The values of a chip and every byte they come from.
#[derive(Clone, Debug)]
pub struct ChipValues {
    pub profile: &'static Profile,
    pub address: u8,
    pub quantities: Vec<Quantity>,
    /// Bytes of each block of the profile.
    pub blocks: Vec<Vec<u8>>,
}

/// Reads the values of a chip on an I2C bus of this client. If the chip is asleep,
/// `before_write` runs before the only write that starts a measurement, and what it
/// returns is kept until the write ends.
///
/// # Errors
///
/// Fails if the chip is another one, does not answer or gives bytes that cannot be
/// right, or if the write is not allowed.
pub async fn read_chip<T, F>(
    client: &Client,
    bus: &str,
    address: u8,
    profile: &'static Profile,
    before_write: impl FnOnce(&'static Start) -> F,
) -> Result<ChipValues, ApiError>
where
    F: Future<Output = Result<T, ApiError>>,
{
    let chip = Chip {
        client,
        bus,
        address,
    };
    let identity = chip.register(profile.identity.register, "identifier");
    let identity = identity.await?;
    profile.check_identity(identity).map_err(|message| {
        let action = "Nothing else was read. Check the chip and its address.";
        ApiError::new(ErrorCode::Unsupported, message, action).on_bus(bus)
    })?;
    if let Some(start) = &profile.start {
        chip.start(start, profile.title, before_write).await?;
    }
    let mut blocks = Vec::new();
    for block in profile.blocks {
        let bytes = chip.read(block.register, block.length, block.name);
        blocks.push(bytes.await?);
    }
    let quantities = profile.values(&blocks).map_err(|message| {
        let action = "No value was calculated. Check the wiring and read it again.";
        ApiError::new(ErrorCode::BusFailure, message, action).on_bus(bus)
    })?;
    Ok(ChipValues {
        profile,
        address,
        quantities,
        blocks,
    })
}

struct Chip<'a> {
    client: &'a Client,
    bus: &'a str,
    address: u8,
}

impl Chip<'_> {
    async fn read(&self, register: u8, length: u8, name: &str) -> Result<Vec<u8>, ApiError> {
        let request = I2cReadRequest {
            address: self.address,
            register: register.into(),
            register_bytes: 1,
            length: length.into(),
            clock_hz: 0,
        };
        match self.client.i2c_read(self.bus, request).await {
            Ok(result) => Ok(result.data),
            Err(mut error) => {
                error.message = format!(
                    "The {name} at register 0x{register:02x} could not be read, so there are no \
                     values: {}",
                    error.message
                );
                Err(error)
            }
        }
    }

    async fn register(&self, register: u8, name: &str) -> Result<u8, ApiError> {
        let bytes = self.read(register, 1, name).await?;
        Ok(bytes.first().copied().unwrap_or_default())
    }

    /// Starts a measurement if the chip is asleep, and waits until it is not busy.
    async fn start<T, F>(
        &self,
        start: &'static Start,
        title: &str,
        before_write: impl FnOnce(&'static Start) -> F,
    ) -> Result<(), ApiError>
    where
        F: Future<Output = Result<T, ApiError>>,
    {
        let mode = self.register(start.mode_register, "mode").await?;
        if mode & start.mode_mask == 0 {
            let _until_written = before_write(start).await?;
            let request = I2cTransferRequest {
                address: self.address,
                messages: vec![I2cMessage::write(start.write)],
                clock_hz: 0,
                memory_confirmed: false,
            };
            self.client.i2c_transfer(self.bus, &request).await?;
        }
        for _ in 0..CHECKS {
            tokio::time::sleep(Duration::from_millis(start.wait_ms)).await;
            let status = self.register(start.busy_register, "status").await?;
            if status & start.busy_mask == 0 {
                return Ok(());
            }
        }
        Err(ApiError::new(
            ErrorCode::Timeout,
            format!("The {title} did not finish its measurement"),
            "Read it again. If it repeats, disconnect its supply for a moment.",
        )
        .on_bus(self.bus))
    }
}
