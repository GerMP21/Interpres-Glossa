// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The object of each bus, with the `eco.interpres.Bus` interface and the ones of
//! its protocol.

use std::{collections::BTreeMap, sync::Arc};

use interpres_client::{ApiError, BusStatus, RS232_MV, RS485_MV, VoltageCheck, bus_path};
use zbus::{
    Connection, fdo::DBusProxy, interface, message::Header, names::BusName,
    object_server::SignalEmitter,
};

use super::{Context, State, adc, flash, gpio, i2c, sender, spi, stream, uart};
use crate::{
    access::Client,
    bridges::{Protocol, USUAL_MV},
    failures,
};

struct Bus {
    context: Context,
    bus: String,
}

#[interface(name = "eco.interpres.Bus")]
impl Bus {
    /// Gives a bus to the caller until it releases it or leaves.
    async fn acquire(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
    ) -> Result<(), ApiError> {
        let bus = self.bus.as_str();
        self.context.may_read(connection, &header).await?;
        let sender = sender(&header)?;
        let dbus = DBusProxy::new(connection).await?;
        let client = Client {
            name: sender.to_string(),
            label: super::describe(&dbus, sender).await,
        };
        {
            let mut state = super::lock(&self.context.state);
            let State {
                registry, access, ..
            } = &mut *state;
            access.acquire(registry, bus, client)?;
        }
        // It may have left before the bus was its own, when there was nothing to
        // release yet.
        let name = BusName::from(sender.to_owned());
        if !dbus.name_has_owner(name).await.unwrap_or(false) {
            super::lock(&self.context.state)
                .access
                .release_client(sender.as_str());
        }
        self.context.changed.notify_one();
        Ok(())
    }

    /// Takes the bus back from the caller.
    async fn release(&self, #[zbus(header)] header: Header<'_>) -> Result<(), ApiError> {
        let bus = self.bus.as_str();
        let client = sender(&header)?.as_str();
        let owned = super::lock(&self.context.state).access.buses_of(client);
        if owned.iter().any(|owned| owned == bus) {
            self.context.stop_work(bus).await;
        }
        let freed = self.context.free_outputs(bus, client).await;
        super::lock(&self.context.state)
            .access
            .release(bus, client)?;
        self.context.changed.notify_one();
        freed
    }

    /// Declares the voltage of the circuit, in millivolts, until the caller
    /// releases the bus. Writes need it.
    async fn declare_voltage(
        &self,
        millivolts: u32,
        #[zbus(header)] header: Header<'_>,
    ) -> Result<VoltageCheck, ApiError> {
        let bus = self.bus.as_str();
        let protocol = super::lock(&self.context.state)
            .registry
            .node(bus)
            .map(|node| node.protocol());
        let serial = protocol == Some(Protocol::Uart);
        if !USUAL_MV.contains(&millivolts)
            && !(serial && [RS232_MV, RS485_MV].contains(&millivolts))
        {
            let message = "The voltage must be 3.3 V or 5 V";
            return Err(failures::unsupported(bus, message));
        }
        let client = sender(&header)?.as_str();
        let node = super::lock(&self.context.state)
            .access
            .declare_voltage(bus, client, millivolts)?;
        self.context.changed.notify_one();
        let bridge = node.bridge();
        let measure = Arc::clone(&self.context.adapters.target_voltage);
        let measured = tokio::task::spawn_blocking(move || measure(&node)).await;
        let measured_mv = measured.ok().flatten();
        let warning = match measured_mv {
            Some(measured) if measured.abs_diff(millivolts) > millivolts / 10 => format!(
                "{} V was declared, but the bridge measures {:.2} V. Check the circuit before \
                 writing.",
                f64::from(millivolts) / 1000.0,
                f64::from(measured) / 1000.0
            ),
            None if protocol.is_some_and(Protocol::drives)
                && bridge.voltages_mv.is_none()
                && USUAL_MV.contains(&millivolts) =>
            {
                format!(
                    "It is not known whether this bridge supports {} V, because that depends on its \
                 board. Check its levels before writing.",
                    f64::from(millivolts) / 1000.0
                )
            }
            _ => String::new(),
        };
        Ok(VoltageCheck {
            declared_mv: millivolts,
            measured_mv: measured_mv.unwrap_or_default(),
            warning,
        })
    }

    /// Whether the bus can be used, who has it and the declared voltage.
    fn get_status(&self) -> BusStatus {
        super::lock(&self.context.state).access.status(&self.bus)
    }

    /// The state, the client or the declared voltage changed.
    #[zbus(signal)]
    async fn state_changed(emitter: &SignalEmitter<'_>, status: &BusStatus) -> zbus::Result<()>;
}

/// Whether clients can look at what arrives on a bus.
fn has_stream(protocol: Protocol) -> bool {
    use Protocol::{Can, Gpio, Radio, Uart};
    matches!(protocol, Can | Gpio | Radio | Uart)
}

/// What the configuration turns on. A build can lack some of them.
#[allow(dead_code, reason = "each one belongs to a feature")]
#[derive(Clone, Copy)]
pub struct Enabled {
    pub can: bool,
    pub modbus: bool,
    pub infrared: bool,
    pub spectrum: bool,
    pub sensors: bool,
    pub lora: bool,
}

/// The published objects, and what was last announced about each one.
pub struct Objects {
    connection: Connection,
    context: Context,
    #[allow(dead_code, reason = "each part belongs to a feature")]
    enabled: Enabled,
    #[cfg(feature = "can-listen")]
    reminded: super::can::Reminded,
    published: BTreeMap<String, (Protocol, BusStatus)>,
}

impl Objects {
    pub fn new(connection: Connection, context: Context, enabled: Enabled) -> Self {
        Self {
            connection,
            context,
            enabled,
            #[cfg(feature = "can-listen")]
            reminded: Arc::default(),
            published: BTreeMap::new(),
        }
    }

    /// Makes the objects match the connected buses.
    pub async fn update(&mut self) -> zbus::Result<()> {
        let buses: BTreeMap<_, _> = {
            let state = super::lock(&self.context.state);
            let buses = state.registry.buses();
            buses
                .map(|(bus, protocol)| {
                    let status = state.access.status(bus);
                    (bus.to_owned(), (protocol, status))
                })
                .collect()
        };
        let gone: Vec<_> = self
            .published
            .iter()
            .filter(|(bus, _)| !buses.contains_key(*bus))
            .map(|(bus, (protocol, _))| (bus.clone(), *protocol))
            .collect();
        for (bus, protocol) in gone {
            self.published.remove(&bus);
            self.remove(&bus, protocol).await?;
        }
        for (bus, (protocol, status)) in buses {
            if !self.published.contains_key(&bus) {
                self.add(&bus, protocol).await?;
                self.published.insert(bus, (protocol, status));
            }
        }
        Ok(())
    }

    async fn add(&self, bus: &str, protocol: Protocol) -> zbus::Result<()> {
        let server = self.connection.object_server();
        let path = bus_path(bus);
        let (context, bus) = (self.context.clone(), bus.to_owned());
        match protocol {
            Protocol::I2c => {
                let (context, bus) = (context.clone(), bus.clone());
                server.at(path.as_str(), i2c::I2c { context, bus }).await?;
            }
            Protocol::Gpio => {
                let (context, bus) = (context.clone(), bus.clone());
                server
                    .at(path.as_str(), gpio::Gpio { context, bus })
                    .await?;
            }
            Protocol::Adc => {
                let (context, bus) = (context.clone(), bus.clone());
                server.at(path.as_str(), adc::Adc { context, bus }).await?;
            }
            Protocol::Spi => {
                let (context, bus) = (context.clone(), bus.clone());
                let flash = flash::Flash {
                    context: context.clone(),
                    bus: bus.clone(),
                };
                server.at(path.as_str(), flash).await?;
                server.at(path.as_str(), spi::Spi { context, bus }).await?;
            }
            Protocol::Uart => {
                let port = uart::Uart::new(context.clone(), bus.clone());
                server.at(path.as_str(), port).await?;
                #[cfg(feature = "lora-sensors")]
                {
                    let enabled = self.enabled.lora;
                    let lora = super::lora::Lora::new(context.clone(), bus.clone(), enabled);
                    server.at(path.as_str(), lora).await?;
                }
                #[cfg(feature = "modbus")]
                {
                    let enabled = self.enabled.modbus;
                    let port = super::modbus::Modbus::new(context.clone(), bus.clone(), enabled);
                    server.at(path.as_str(), port).await?;
                }
            }
            Protocol::Logic => {
                #[cfg(feature = "logic-analyzer")]
                {
                    let (context, bus) = (context.clone(), bus.clone());
                    let logic = super::logic::Logic { context, bus };
                    server.at(path.as_str(), logic).await?;
                }
            }
            Protocol::Infrared => {
                #[cfg(feature = "infrared")]
                {
                    let device = super::infrared::Infrared {
                        context: context.clone(),
                        bus: bus.clone(),
                        enabled: self.enabled.infrared,
                    };
                    server.at(path.as_str(), device).await?;
                }
            }
            Protocol::OneWire => {
                let (context, bus) = (context.clone(), bus.clone());
                let onewire = super::onewire::OneWire { context, bus };
                server.at(path.as_str(), onewire).await?;
            }
            Protocol::Pwm => {
                let (context, bus) = (context.clone(), bus.clone());
                server
                    .at(path.as_str(), super::pwm::Pwm { context, bus })
                    .await?;
            }
            Protocol::Radio => {
                #[cfg(feature = "radio-spectrum")]
                {
                    let radio =
                        super::radio::Radio::new(context.clone(), bus.clone(), self.enabled);
                    server.at(path.as_str(), radio).await?;
                }
            }
            Protocol::Can => {
                #[cfg(feature = "can-listen")]
                {
                    let (enabled, reminded) = (self.enabled.can, self.reminded.clone());
                    let can = super::can::Can::new(context.clone(), bus.clone(), enabled, reminded);
                    server.at(path.as_str(), can).await?;
                }
            }
        }
        if has_stream(protocol) {
            let (context, bus) = (context.clone(), bus.clone());
            server
                .at(path.as_str(), stream::Stream { context, bus })
                .await?;
        }
        server.at(path.as_str(), Bus { context, bus }).await?;
        Ok(())
    }

    async fn remove(&self, bus: &str, protocol: Protocol) -> zbus::Result<()> {
        let server = self.connection.object_server();
        let path = bus_path(bus);
        server.remove::<Bus, _>(path.as_str()).await?;
        if has_stream(protocol) {
            server.remove::<stream::Stream, _>(path.as_str()).await?;
        }
        match protocol {
            Protocol::I2c => server.remove::<i2c::I2c, _>(path.as_str()).await?,
            Protocol::Gpio => server.remove::<gpio::Gpio, _>(path.as_str()).await?,
            Protocol::Adc => server.remove::<adc::Adc, _>(path.as_str()).await?,
            Protocol::Spi => {
                server.remove::<flash::Flash, _>(path.as_str()).await?;
                server.remove::<spi::Spi, _>(path.as_str()).await?
            }
            Protocol::Uart => {
                #[cfg(feature = "lora-sensors")]
                server.remove::<super::lora::Lora, _>(path.as_str()).await?;
                #[cfg(feature = "modbus")]
                server
                    .remove::<super::modbus::Modbus, _>(path.as_str())
                    .await?;
                server.remove::<uart::Uart, _>(path.as_str()).await?
            }
            #[cfg(feature = "logic-analyzer")]
            Protocol::Logic => {
                server
                    .remove::<super::logic::Logic, _>(path.as_str())
                    .await?
            }
            #[cfg(not(feature = "logic-analyzer"))]
            Protocol::Logic => false,
            #[cfg(feature = "infrared")]
            Protocol::Infrared => {
                server
                    .remove::<super::infrared::Infrared, _>(path.as_str())
                    .await?
            }
            #[cfg(not(feature = "infrared"))]
            Protocol::Infrared => false,
            #[cfg(feature = "radio-spectrum")]
            Protocol::Radio => {
                server
                    .remove::<super::radio::Radio, _>(path.as_str())
                    .await?
            }
            #[cfg(not(feature = "radio-spectrum"))]
            Protocol::Radio => false,
            Protocol::OneWire => {
                server
                    .remove::<super::onewire::OneWire, _>(path.as_str())
                    .await?
            }
            Protocol::Pwm => server.remove::<super::pwm::Pwm, _>(path.as_str()).await?,
            #[cfg(feature = "can-listen")]
            Protocol::Can => server.remove::<super::can::Can, _>(path.as_str()).await?,
            #[cfg(not(feature = "can-listen"))]
            Protocol::Can => false,
        };
        Ok(())
    }

    /// Announces every bus whose state is not the last one announced. Comparing
    /// them all leaves no way to forget one.
    pub async fn announce(&mut self) {
        let mut changes = Vec::new();
        {
            let state = super::lock(&self.context.state);
            for (bus, (_, announced)) in &mut self.published {
                let status = state.access.status(bus);
                if *announced != status {
                    announced.clone_from(&status);
                    changes.push(status);
                }
            }
        }
        for status in changes {
            let announced = async {
                let emitter = SignalEmitter::new(&self.connection, bus_path(&status.bus))?;
                Bus::state_changed(&emitter, &status).await
            };
            if let Err(error) = announced.await {
                eprintln!("interpres: cannot announce the state of a bus: {error}");
            }
        }
    }
}
