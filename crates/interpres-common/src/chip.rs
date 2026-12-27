// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Reads a known chip and shows values with units.

use std::time::Duration;

use interpres_decoders::profiles::{
    Block, Profile, Ready, Receive, Recognition, Settings, Step, Values, Write,
};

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
    /// The ones that were used.
    pub settings: Settings,
    pub values: Values,
    /// What each step that reads gave.
    pub blocks: Vec<ChipBlock>,
}

/// Bytes that a chip gave together.
#[derive(Clone, Debug)]
pub struct ChipBlock {
    pub name: &'static str,
    /// Nothing if they were not asked for by register.
    pub register: Option<u8>,
    pub bytes: Vec<u8>,
}

impl ChipBlock {
    /// Where they are: `0x01`, or nothing.
    #[must_use]
    pub fn place(&self) -> String {
        let register = self.register.map(|register| format!("0x{register:02x}"));
        register.unwrap_or_default()
    }
}

/// Reads the values of a chip on an I2C bus of this client. Before each write,
/// `before_write` runs, and what it returns is kept until the write ends. Nothing is
/// repeated.
///
/// # Errors
///
/// Fails if the chip is another one, does not answer or gives bytes that cannot be
/// right, or if a write is not allowed.
pub async fn read_chip<T, F>(
    client: &Client,
    bus: &str,
    address: u8,
    profile: &'static Profile,
    settings: Settings,
    before_write: impl Fn(Write) -> F,
) -> Result<ChipValues, ApiError>
where
    F: Future<Output = Result<T, ApiError>>,
{
    let chip = Chip {
        client,
        bus,
        address,
    };
    // A report cannot know it otherwise.
    let chosen: Vec<_> = settings.iter().collect();
    let chosen = chosen.iter().map(|(own, text)| (own.name, text.as_str()));
    let chosen: Vec<_> = chosen.collect();
    client
        .declare_chip(bus, address, profile.name, &chosen)
        .await?;
    if let Recognition::Identifier(identity) = &profile.recognition {
        let identifier = chip.register(identity.register, "identifier").await?;
        profile.check_identity(identifier).map_err(|message| {
            let action = "Nothing else was read. Check the chip and its address.";
            ApiError::new(ErrorCode::Unsupported, message, action).on_bus(bus)
        })?;
    }
    let mut blocks = Vec::new();
    for step in (profile.steps)(&settings) {
        let block = step.block();
        let bytes = match step {
            Step::Read(Block {
                name,
                register,
                length,
            }) => chip.read(register, length, name).await?,
            Step::Receive(receive) => chip.receive(&receive).await?,
            Step::Wait(ready) => {
                chip.wait(&ready, profile.title).await?;
                continue;
            }
            Step::Write(write) => {
                chip.write(write, &before_write).await?;
                continue;
            }
        };
        if let Some((name, register, _)) = block {
            blocks.push(ChipBlock {
                name,
                register,
                bytes,
            });
        }
    }
    let bytes: Vec<_> = blocks.iter().map(|block| block.bytes.clone()).collect();
    let values = profile.values(&bytes, &settings).map_err(|message| {
        let action = "No value was calculated. Check the chip, its address and the wiring.";
        ApiError::new(ErrorCode::BusFailure, message, action).on_bus(bus)
    })?;
    Ok(ChipValues {
        profile,
        address,
        settings,
        values,
        blocks,
    })
}

struct Chip<'a> {
    client: &'a Client,
    bus: &'a str,
    address: u8,
}

impl Chip<'_> {
    async fn ask(&self, register: Option<u8>, length: u8, what: &str) -> Result<Vec<u8>, ApiError> {
        let request = I2cReadRequest {
            address: self.address,
            register: register.unwrap_or_default().into(),
            register_bytes: register.map_or(0, |_| 1),
            length: length.into(),
            clock_hz: 0,
        };
        match self.client.i2c_read(self.bus, request).await {
            Ok(result) => Ok(result.data),
            Err(mut error) => {
                error.message = format!(
                    "The {what} could not be read, so there are no values: {}",
                    error.message
                );
                Err(error)
            }
        }
    }

    async fn read(&self, register: u8, length: u8, name: &str) -> Result<Vec<u8>, ApiError> {
        let what = format!("{name} at register 0x{register:02x}");
        self.ask(Some(register), length, &what).await
    }

    async fn receive(&self, receive: &Receive) -> Result<Vec<u8>, ApiError> {
        tokio::time::sleep(Duration::from_millis(receive.wait_ms)).await;
        self.ask(None, receive.length, receive.name).await
    }

    async fn register(&self, register: u8, name: &str) -> Result<u8, ApiError> {
        let bytes = self.read(register, 1, name).await?;
        Ok(bytes.first().copied().unwrap_or_default())
    }

    async fn write<T, F>(
        &self,
        write: Write,
        before_write: impl Fn(Write) -> F,
    ) -> Result<(), ApiError>
    where
        F: Future<Output = Result<T, ApiError>>,
    {
        if let Some((register, asleep)) = write.only_if
            && self.register(register, "mode").await? & asleep != 0
        {
            return Ok(());
        }
        let request = I2cTransferRequest {
            address: self.address,
            messages: vec![I2cMessage::write(write.bytes.clone())],
            clock_hz: 0,
            memory_confirmed: false,
        };
        let _until_written = before_write(write).await?;
        self.client.i2c_transfer(self.bus, &request).await?;
        Ok(())
    }

    /// Waits until the chip finishes its measurement.
    async fn wait(&self, ready: &Ready, title: &str) -> Result<(), ApiError> {
        for _ in 0..CHECKS {
            tokio::time::sleep(Duration::from_millis(ready.wait_ms)).await;
            let status = self.read(ready.register, ready.length, "status").await?;
            if status
                .first()
                .is_some_and(|own| own & ready.mask == ready.value)
            {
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
