// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The `eco.interpres.I2c` interface.

use std::collections::BTreeMap;

use interpres_client::{ApiError, ErrorCode, I2cData, I2cReadRequest, I2cScan, I2cTransferRequest};
use serde_json::json;
use zbus::{Connection, interface, message::Header};

use super::{Context, declared};
use crate::{bridges::Protocol, failures, i2c, sessions::format::hex};

pub struct I2c {
    pub context: Context,
    pub bus: String,
}

#[interface(name = "eco.interpres.I2c")]
impl I2c {
    /// Looks for devices at every address of a bus that the caller acquired.
    async fn scan(&self, #[zbus(header)] header: Header<'_>) -> Result<I2cScan, ApiError> {
        let bus = self.bus.as_str();
        let open = self.context.adapters.i2c.clone();
        let device = self
            .context
            .device(bus, &header, Protocol::I2c, move |node| open(node))?;
        let mut request = device.request;
        request.operation = "i2c.scan".into();
        let bridge = device.bridge;
        self.context
            .operator
            .read(&device.worker, bridge, i2c::SCAN_LIMIT, request, |a| {
                i2c::scan(&mut **a, bridge)
            })
            .await
    }

    /// Reads bytes from a device on a bus that the caller acquired.
    async fn read(
        &self,
        read: I2cReadRequest,
        #[zbus(header)] header: Header<'_>,
    ) -> Result<I2cData, ApiError> {
        let bus = self.bus.as_str();
        let open = self.context.adapters.i2c.clone();
        let device = self
            .context
            .device(bus, &header, Protocol::I2c, move |node| open(node))?;
        i2c::check(&read, device.bridge, device.clock_hz)
            .map_err(|error| failures::unsupported(bus, error))?;
        let mut request = device.request;
        request.operation = "i2c.read".into();
        request.address = Some(read.address.into());
        request.written = hex(&i2c::register(&read));
        request.parameters = json!({ "length": read.length });
        self.context
            .operator
            .read(
                &device.worker,
                device.bridge,
                i2c::READ_LIMIT,
                request,
                move |a| i2c::read(&mut **a, &read),
            )
            .await
    }

    /// Records which chip the user says that is at an address, for the reports. Nothing
    /// is sent, and the daemon does not know what the names mean.
    async fn declare_chip(
        &self,
        address: u8,
        chip: String,
        settings: BTreeMap<String, String>,
        #[zbus(header)] header: Header<'_>,
    ) -> Result<(), ApiError> {
        let bus = self.bus.as_str();
        let open = self.context.adapters.i2c.clone();
        let device = self
            .context
            .device(bus, &header, Protocol::I2c, move |node| open(node))?;
        let valid = declared::is_name(&chip) && declared::are_chip_settings(&settings);
        if !valid || address > 0x7f {
            let message = "The chip, its address or its settings are not valid";
            return Err(failures::unsupported(bus, message));
        }
        let mut request = device.request;
        request.operation = "i2c.chip".into();
        request.address = Some(address.into());
        request.parameters = json!({ "chip": chip, "settings": settings });
        let nothing = std::future::ready(Ok(()));
        self.context.operator.ask(request, nothing).await
    }

    /// Records what the user knows about a loop of 4 to 20 mA that an input of the chip
    /// at an address measures. Nothing is sent.
    async fn declare_loop(
        &self,
        address: u8,
        input: String,
        settings: BTreeMap<String, String>,
        corrects: bool,
        #[zbus(header)] header: Header<'_>,
    ) -> Result<(), ApiError> {
        let bus = self.bus.as_str();
        let open = self.context.adapters.i2c.clone();
        let device = self
            .context
            .device(bus, &header, Protocol::I2c, move |node| open(node))?;
        if !declared::is_name(&input) || address > 0x7f {
            let message = "The address or the input of the loop is not valid";
            return Err(failures::unsupported(bus, message));
        }
        let mut request = device.request;
        request.address = Some(address.into());
        request.parameters = json!({ "input": input });
        declared::declare_loop(&self.context, bus, request, settings, corrects).await
    }

    /// Sends messages to a device. If any of them writes, the caller must have
    /// declared the voltage, and the user confirms the first one of the session.
    async fn transfer(
        &self,
        transfer: I2cTransferRequest,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
    ) -> Result<I2cData, ApiError> {
        let bus = self.bus.as_str();
        let open = self.context.adapters.i2c.clone();
        let device = self
            .context
            .device(bus, &header, Protocol::I2c, move |node| open(node))?;
        let bridge = device.bridge;
        let plan = i2c::plan(&transfer, bridge, device.clock_hz)
            .map_err(|error| failures::unsupported(bus, error))?;
        let mut request = device.request;
        request.address = Some(plan.address.into());
        request.written = hex(&plan.written);
        if plan.read_length > 0 {
            request.parameters = json!({ "length": plan.read_length });
        }
        let operator = &self.context.operator;
        if plan.written.is_empty() {
            request.operation = "i2c.read".into();
            return operator
                .read(&device.worker, bridge, i2c::READ_LIMIT, request, move |a| {
                    i2c::receive(&mut **a, &plan)
                })
                .await;
        }
        if i2c::may_be_memory(plan.address) && !transfer.memory_confirmed {
            return Err(ApiError::new(
                ErrorCode::ConfirmationRequired,
                format!(
                    "0x{:02x} usually belongs to a memory, whose content would change",
                    plan.address
                ),
                "If you are sure, repeat it with `--memory`. Nothing was sent.",
            )
            .on_bus(bus));
        }
        request.operation = if plan.read_length > 0 {
            "i2c.transfer".into()
        } else {
            "i2c.write".into()
        };
        let permit = self.context.permit(connection, &header, bus).await?;
        operator
            .write(
                permit,
                &device.worker,
                bridge,
                i2c::WRITE_LIMIT,
                request,
                move |a, permit| i2c::send(&mut **a, &plan, permit),
            )
            .await
    }
}
