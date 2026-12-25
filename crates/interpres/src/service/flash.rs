// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The `eco.interpres.Flash` interface. It has no way to erase or program.

use interpres_client::{
    ApiError, FlashDump, FlashDumpRequest, FlashIdentity, FlashProgress, FlashSettings,
};
use serde_json::json;
use zbus::{Connection, interface, message::Header};

use super::{Context, Device, sender, spi::check_signals};
use crate::{
    bridges::Protocol,
    failures,
    flash::{self, Copier, End, Memory},
    sessions::format::{Request, hex},
    spi::{self, Adapter, Settings},
};

pub struct Flash {
    pub context: Context,
    pub bus: String,
}

impl Flash {
    fn device(
        &self,
        settings: FlashSettings,
        header: &Header<'_>,
    ) -> Result<(Device<Box<dyn Adapter>>, Settings), ApiError> {
        let bus = self.bus.as_str();
        let open = self.context.adapters.spi.clone();
        let device = self
            .context
            .device(bus, header, Protocol::Spi, move |node| open(node))?;
        let plan = flash::plan(settings, device.bridge)
            .map_err(|error| failures::unsupported(bus, error))?;
        check_signals(bus, device.bridge, settings.signals_checked)?;
        Ok((device, plan))
    }

    /// Recorded as one operation, although it takes several transfers.
    async fn ask_identity(
        &self,
        device: &Device<Box<dyn Adapter>>,
        plan: Settings,
        settings: FlashSettings,
        connection: &Connection,
        header: &Header<'_>,
    ) -> Result<Memory, ApiError> {
        let request = Request {
            operation: "flash.identify".into(),
            parameters: json!({
                "clock_hz": settings.clock_hz,
                "signals_checked": settings.signals_checked,
            }),
            ..device.request.clone()
        };
        let permit = self.context.permit(connection, header, &self.bus).await?;
        self.context
            .operator
            .write(
                permit,
                &device.worker,
                device.bridge,
                spi::LIMIT,
                request,
                move |adapter, permit| flash::identify(&mut **adapter, &plan, permit),
            )
            .await
    }
}

#[interface(name = "eco.interpres.Flash")]
impl Flash {
    /// Asks the memory of a bus that the caller acquired who it is. It only reads, but
    /// it drives the circuit: the voltage must be declared, and the user confirms the
    /// first time in the session.
    async fn identify(
        &self,
        settings: FlashSettings,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
    ) -> Result<FlashIdentity, ApiError> {
        let (device, plan) = self.device(settings, &header)?;
        self.context.copies.check_free(&self.bus)?;
        let memory = self.ask_identity(&device, plan, settings, connection, &header);
        Ok(memory.await?.identity)
    }

    /// Copies the whole memory to a file of the session, and answers when it ends.
    /// A copy that ends early is an answer too, with the bytes that are valid.
    async fn dump(
        &self,
        request: FlashDumpRequest,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
    ) -> Result<FlashDump, ApiError> {
        let (bus, settings) = (self.bus.as_str(), request.settings);
        let (device, plan) = self.device(settings, &header)?;
        let running = self.context.copies.start(bus)?;
        let memory = self
            .ask_identity(&device, plan, settings, connection, &header)
            .await?;
        let target = memory
            .target(request.capacity)
            .map_err(|error| error.on_bus(bus))?;
        let record = Request {
            operation: "flash.dump".into(),
            parameters: json!({
                "clock_hz": settings.clock_hz,
                "signals_checked": settings.signals_checked,
                "jedec_id": hex(&memory.identity.jedec_id),
                "capacity": target.capacity,
                "capacity_source": target.source,
                "read_command": target.command.code(),
                "once": request.once,
            }),
            ..device.request
        };
        let permit = self.context.permit(connection, &header, bus).await?;
        let operator = &self.context.operator;
        let (copy, file) = operator.start_copy(permit, record, target.capacity).await?;
        let copier = Copier {
            bus,
            bridge: device.bridge,
            worker: &device.worker,
            settings: plan,
            target: &target,
            permit: copy.permit.clone(),
            running: &running,
        };
        let copied = copier.run(file, request.once).await;
        let mut dump = FlashDump {
            session: copy.session.clone(),
            file: copy.name.clone(),
            identity: memory.identity,
            capacity: target.capacity,
            capacity_source: target.source,
            valid_bytes: copied.valid,
            sha256: copied.sha256.clone(),
            comparison: copied.comparison,
            first_difference: copied.first_difference,
            different_bytes: copied.different,
            problem: String::new(),
            action: String::new(),
        };
        let error = match &copied.end {
            None => None,
            Some(End::Stopped) => {
                dump.problem = "It was stopped".into();
                dump.action = "Copy it again to have all of it.".into();
                None
            }
            Some(End::Failed(error)) => {
                dump.problem = error.message.clone();
                dump.action = error.action.clone();
                Some(error)
            }
        };
        let details = copied.details(target.capacity);
        operator.end_copy(copy, details, error).await?;
        Ok(dump)
    }

    /// How far the copy of this bus is, in bytes. Everything is 0 if there is none.
    fn get_progress(&self) -> FlashProgress {
        self.context.copies.progress(&self.bus)
    }

    /// Ends the copy of a bus that the caller acquired, once it is recorded.
    async fn stop(&self, #[zbus(header)] header: Header<'_>) -> Result<(), ApiError> {
        let client = sender(&header)?.as_str();
        super::lock(&self.context.state)
            .access
            .check_owner(&self.bus, client)?;
        self.context.copies.stop(&self.bus).await;
        Ok(())
    }
}
