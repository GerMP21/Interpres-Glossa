// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The `eco.interpres.ModbusTcp` interface. It reads from the device that the user
//! confirmed, and nothing here can write.

use std::time::Duration;

use interpres_client::{ApiError, ModbusData, ModbusDevice, ModbusRequest};
use interpres_decoders::modbus::{Data, ReadFunction, ReadRequest, TcpRequest};
use zbus::{Connection, fdo::DBusProxy, interface, message::Header, names::BusName};

use super::{Context, sender};
use crate::{failures, modbus::WAITS_MS, modbus_tcp::resolve};

/// The device of a reading over the network is its unit, which is written apart.
const ANY_DEVICE: u8 = 1;

pub struct ModbusTcp {
    pub context: Context,
    pub enabled: bool,
}

impl ModbusTcp {
    fn check(&self) -> Result<(), ApiError> {
        super::modbus::check(self.enabled, "network/modbus")
    }
}

fn request(request: &ModbusRequest) -> Result<TcpRequest, String> {
    let function = ReadFunction::try_from(request.function)?;
    let read = ReadRequest::new(ANY_DEVICE, function, request.start, request.count)?;
    TcpRequest::new(request.device, read)
}

#[interface(name = "eco.interpres.ModbusTcp")]
impl ModbusTcp {
    /// Connects to one device, with its address, a port that is 502 if it is not
    /// written, and its unit, which is 255 if the device is directly on the network.
    /// It always asks the user first. The connection only carries requests to read,
    /// and ends with `Close`, with any failure or when the caller leaves D-Bus.
    async fn connect(
        &self,
        address: String,
        unit: u8,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
    ) -> Result<ModbusDevice, ApiError> {
        self.check()?;
        let context = &self.context;
        let unsupported = |message| failures::unsupported("network/modbus", message);
        // The unit is checked with a request that is not sent.
        let example = ReadRequest::new(ANY_DEVICE, ReadFunction::Coils, 0, 1);
        example
            .and_then(|example| TcpRequest::new(unit, example))
            .map_err(unsupported)?;
        let sender = sender(&header)?;
        let client = sender.as_str();
        let dbus = DBusProxy::new(connection).await?;
        let label = super::describe(&dbus, sender).await;
        let address = resolve(&address).await?;
        let reserved = context.modbus_tcp.reserve(client, &label, address, unit)?;
        let bus = reserved.device.bus.clone();
        let session = context.operator.session(&bus).await?;
        let permission = context
            .authorizer
            .permit_network_requests(connection, &header, &label, &bus, unit, session)
            .await?;
        let device = reserved.open(permission).await?;
        // It could leave meanwhile, and nothing can stay open.
        let name = BusName::from(sender.to_owned());
        if !dbus.name_has_owner(name).await.unwrap_or(false) {
            context.leave(client).await;
        }
        Ok(device)
    }

    /// Reads coils or registers with function 1, 2, 3 or 4. Any other is refused. The
    /// `device` of the request is the unit that was confirmed. It is sent once, and at
    /// least 100 ms after the one before. The same registers can be read once per
    /// second.
    async fn read(
        &self,
        bus: String,
        request: ModbusRequest,
        #[zbus(header)] header: Header<'_>,
    ) -> Result<ModbusData, ApiError> {
        self.check()?;
        let asked = self::request(&request);
        let asked = asked.map_err(|message| failures::unsupported(&bus, message))?;
        if !WAITS_MS.contains(&request.wait_ms) {
            let message = "Wait from 0.05 to 30 seconds for the answer";
            return Err(failures::unsupported(&bus, message));
        }
        let wait = Duration::from_millis(request.wait_ms.into());
        let client = sender(&header)?.as_str();
        let devices = &self.context.modbus_tcp;
        let answer = devices.read(client, &bus, asked, wait).await?;
        Ok(match answer.data {
            Data::Registers { values, .. } => ModbusData {
                registers: values,
                ..ModbusData::default()
            },
            Data::Bits { values, .. } => ModbusData {
                bits: values,
                ..ModbusData::default()
            },
            Data::Written { .. } | Data::Other => {
                let message = "The device answered without data";
                return Err(failures::unsupported(&bus, message));
            }
        })
    }

    /// Closes the connection.
    async fn close(&self, bus: String, #[zbus(header)] header: Header<'_>) -> Result<(), ApiError> {
        self.context
            .modbus_tcp
            .close(sender(&header)?.as_str(), &bus)
    }
}
