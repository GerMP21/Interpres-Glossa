// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Who may operate each bus. One client at a time; the rest can only look.

use std::{
    any::Any,
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

use interpres_client::{ApiError, BusState, BusStatus, ErrorCode, RS232_MV, RS485_MV};

use crate::{devices::Node, discovery::Registry, failures, worker::Worker};

/// A client of the daemon.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Client {
    /// Its unique D-Bus name, which never belongs to anybody else.
    pub name: String,
    /// For people, such as `interpres-cli (PID 1234)`.
    pub label: String,
}

struct Lease {
    client: Option<Client>,
    node: Node,
    /// Voltage of the circuit, as declared by the client.
    voltage_mv: Option<u32>,
    /// The bus's worker, once something was requested.
    device: Option<Arc<dyn Device>>,
}

/// A worker of any protocol.
trait Device: Any + Send + Sync {
    fn is_degraded(&self) -> bool;
}

impl<D: Send + 'static> Device for Worker<D> {
    fn is_degraded(&self) -> bool {
        Worker::is_degraded(self)
    }
}

impl Lease {
    fn is_degraded(&self) -> bool {
        self.device
            .as_ref()
            .is_some_and(|device| device.is_degraded())
    }
}

/// The leases of every bus in use.
#[derive(Default)]
pub struct Access {
    leases: BTreeMap<String, Lease>,
}

impl Access {
    /// Gives a bus to a client. Asking again for one's own bus has no effect.
    ///
    /// # Errors
    ///
    /// Fails if the bus does not exist, belongs to another client or is stuck, or if the
    /// firmware of its bridge is too old.
    pub fn acquire(
        &mut self,
        registry: &Registry,
        bus: &str,
        client: Client,
    ) -> Result<(), ApiError> {
        let node = registry.node(bus).ok_or_else(|| unknown(bus))?;
        let firmware = node.bridge().check_firmware(node.firmware());
        firmware.map_err(|error| {
            let mut error = failures::unsupported(bus, error);
            error.action = "Update the firmware of the bridge and connect it again.".into();
            error
        })?;
        if let Some(lease) = self.leases.get_mut(bus) {
            if let Some(owner) = &lease.client {
                if owner.name == client.name {
                    return Ok(());
                }
                return Err(ApiError::new(
                    ErrorCode::Busy,
                    format!("The bus is in use by {}", owner.label),
                    "Wait until it is released, or close that program.",
                )
                .on_bus(bus));
            }
            if lease.is_degraded() {
                return Err(failures::degraded(bus));
            }
        }
        let lease = Lease {
            client: Some(client),
            node: node.clone(),
            voltage_mv: None,
            device: None,
        };
        self.leases.insert(bus.into(), lease);
        Ok(())
    }

    /// Takes the bus back from its client.
    ///
    /// # Errors
    ///
    /// Fails if the client does not have the bus.
    pub fn release(&mut self, bus: &str, client: &str) -> Result<(), ApiError> {
        self.owned(bus, client)?;
        self.free(|name, _| name == bus);
        Ok(())
    }

    /// Takes back every bus of a client that left, and returns their identifiers.
    pub fn release_client(&mut self, client: &str) -> Vec<String> {
        self.free(|_, owner| owner.name == client)
    }

    fn free(&mut self, matches: impl Fn(&str, &Client) -> bool) -> Vec<String> {
        let mut freed = Vec::new();
        self.leases.retain(|bus, lease| {
            if !lease.client.as_ref().is_some_and(|c| matches(bus, c)) {
                return true;
            }
            freed.push(bus.clone());
            lease.client = None;
            // Kept while it is stuck, so nobody opens the device a second time.
            lease.is_degraded()
        });
        freed
    }

    /// Buses of a client that were operated.
    #[must_use]
    pub fn operated_by(&self, client: &str) -> Vec<String> {
        let leases = self.leases.iter();
        leases
            .filter(|(_, lease)| {
                lease.device.is_some() && lease.client.as_ref().is_some_and(|c| c.name == client)
            })
            .map(|(bus, _)| bus.clone())
            .collect()
    }

    /// Every bus of a client.
    #[must_use]
    pub fn buses_of(&self, client: &str) -> Vec<String> {
        let leases = self.leases.iter();
        leases
            .filter(|(_, lease)| lease.client.as_ref().is_some_and(|c| c.name == client))
            .map(|(bus, _)| bus.clone())
            .collect()
    }

    /// The unique names of every client that has a bus.
    #[must_use]
    pub fn clients(&self) -> BTreeSet<String> {
        let clients = self
            .leases
            .values()
            .filter_map(|lease| lease.client.as_ref());
        clients.map(|client| client.name.clone()).collect()
    }

    /// Forgets the buses that are no longer connected, stuck or not, and returns
    /// the ones that had a client.
    pub fn forget_missing(&mut self, registry: &Registry, disconnected: &[&str]) -> Vec<String> {
        let mut lost = Vec::new();
        self.leases.retain(|bus, lease| {
            let present = !disconnected.contains(&bus.as_str())
                && registry.node(bus).is_some_and(|node| *node == lease.node);
            if !present && lease.client.is_some() {
                lost.push(bus.clone());
            }
            present
        });
        lost
    }

    fn owned(&mut self, bus: &str, client: &str) -> Result<&mut Lease, ApiError> {
        self.leases
            .get_mut(bus)
            .filter(|lease| lease.client.as_ref().is_some_and(|c| c.name == client))
            .ok_or_else(|| {
                ApiError::new(
                    ErrorCode::NotAcquired,
                    "This client has not acquired the bus, or lost it when it was disconnected",
                    "Acquire the bus before operating it.",
                )
                .on_bus(bus)
            })
    }

    /// # Errors
    ///
    /// Fails unless the client has the bus.
    pub fn check_owner(&mut self, bus: &str, client: &str) -> Result<(), ApiError> {
        self.owned(bus, client).map(|_| ())
    }

    /// Stores the voltage of the circuit until the client releases the bus.
    ///
    /// # Errors
    ///
    /// Fails if the client does not have the bus or the bridge does not support it. Then
    /// the one that was declared before is forgotten, since the circuit has another one.
    pub fn declare_voltage(
        &mut self,
        bus: &str,
        client: &str,
        millivolts: u32,
    ) -> Result<Node, ApiError> {
        let lease = self.owned(bus, client)?;
        lease.voltage_mv = None;
        // These two are the ones of the cable that the user connected, not of its chip.
        if ![RS232_MV, RS485_MV].contains(&millivolts) {
            let checked = lease.node.bridge().check_voltage(millivolts);
            checked.map_err(|error| failures::unsupported(bus, error))?;
        }
        lease.voltage_mv = Some(millivolts);
        Ok(lease.node.clone())
    }

    /// The declared voltage of a client's bus.
    ///
    /// # Errors
    ///
    /// Fails if the client does not have the bus or did not declare it.
    pub fn voltage(&mut self, bus: &str, client: &str) -> Result<u32, ApiError> {
        self.owned(bus, client)?.voltage_mv.ok_or_else(|| {
            ApiError::new(
                ErrorCode::VoltageRequired,
                "The voltage of the circuit was not declared, so nothing was sent",
                "Measure it and declare it with `--voltage 3.3` or `--voltage 5`.",
            )
            .on_bus(bus)
        })
    }

    /// The worker of a client's bus, which is started if needed.
    ///
    /// # Errors
    ///
    /// Fails if the client does not have the bus or the thread cannot start.
    pub fn worker<D: Send + 'static>(
        &mut self,
        bus: &str,
        client: &str,
        start: impl FnOnce(&Node) -> std::io::Result<Worker<D>>,
    ) -> Result<(Arc<Worker<D>>, Node), ApiError> {
        let lease = self.owned(bus, client)?;
        if let Some(device) = &lease.device {
            let device: Arc<dyn Any + Send + Sync> = device.clone();
            // A bus has one protocol, so its worker always has the same type.
            if let Ok(worker) = device.downcast::<Worker<D>>() {
                return Ok((worker, lease.node.clone()));
            }
        }
        let worker = start(&lease.node)
            .map_err(|error| failures::from_kernel(bus, lease.node.bridge(), &error))?;
        let worker = Arc::new(worker);
        lease.device = Some(worker.clone());
        Ok((worker, lease.node.clone()))
    }

    /// State of one bus.
    #[must_use]
    pub fn status(&self, bus: &str) -> BusStatus {
        let lease = self.leases.get(bus);
        let client = lease.and_then(|lease| lease.client.as_ref());
        let state = match lease {
            Some(lease) if lease.is_degraded() => BusState::Degraded,
            _ if client.is_some() => BusState::InUse,
            _ => BusState::Free,
        };
        BusStatus {
            bus: bus.into(),
            state,
            client: client.map(|c| c.label.clone()).unwrap_or_default(),
            voltage_mv: lease
                .filter(|lease| lease.client.is_some())
                .and_then(|lease| lease.voltage_mv)
                .unwrap_or_default(),
        }
    }
}

/// The error for a bus that does not exist.
#[must_use]
pub fn unknown(bus: &str) -> ApiError {
    ApiError::new(
        ErrorCode::UnknownBus,
        "There is no such bus",
        "Check the connection, and list the buses with `interpres-cli bridges`.",
    )
    .on_bus(bus)
}

#[cfg(test)]
mod tests {
    use std::{sync::mpsc, time::Duration};

    use interpres_testing::Sysfs;

    use super::*;
    use crate::worker::Failure;

    const BUS: &str = "mcp2221-usb1-2/i2c";
    const OTHER: &str = "cp2112-usb1-3/i2c";

    fn client(name: &str) -> Client {
        Client {
            name: name.into(),
            label: format!("program {name}"),
        }
    }

    fn setup() -> (Sysfs, Registry, Access) {
        let sysfs = Sysfs::new();
        sysfs.plug_mcp2221("1-2", None, 8);
        sysfs.plug_cp2112("1-3", None, 9);
        let mut registry = Registry::new(sysfs.path());
        registry.refresh();
        (sysfs, registry, Access::default())
    }

    #[test]
    fn a_bus_has_one_client_at_a_time() {
        let (_sysfs, registry, mut access) = setup();
        access
            .acquire(&registry, BUS, client("a"))
            .expect("it is free");
        access
            .acquire(&registry, BUS, client("a"))
            .expect("it is its own");
        let error = access.acquire(&registry, BUS, client("b"));
        let error = error.expect_err("it is in use");
        assert_eq!(error.code, ErrorCode::Busy);
        assert!(error.message.contains("program a"));
        assert_eq!(access.status(BUS).client, "program a");

        let error = access.release(BUS, "b").expect_err("it is not its own");
        assert_eq!(error.code, ErrorCode::NotAcquired);
        access.release(BUS, "a").expect("it is its own");
        assert_eq!(access.status(BUS).state, BusState::Free);
        access
            .acquire(&registry, BUS, client("b"))
            .expect("it is free");
    }

    #[test]
    fn a_client_that_leaves_frees_only_its_buses() {
        let (_sysfs, registry, mut access) = setup();
        for (bus, name) in [(BUS, "a"), (OTHER, "b")] {
            access
                .acquire(&registry, bus, client(name))
                .expect("it is free");
        }
        assert_eq!(access.release_client("a"), [BUS]);
        assert_eq!(access.status(OTHER).state, BusState::InUse);
    }

    #[test]
    fn an_unknown_bus_cannot_be_acquired() {
        let (_sysfs, registry, mut access) = setup();
        let error = access.acquire(&registry, "i2c-0", client("a"));
        assert_eq!(error.expect_err("unknown").code, ErrorCode::UnknownBus);
    }

    #[tokio::test]
    async fn a_stuck_bus_stays_closed_until_it_recovers_or_is_unplugged() {
        let (sysfs, mut registry, mut access) = setup();
        access
            .acquire(&registry, BUS, client("a"))
            .expect("it is free");
        let (worker, _) = access
            .worker(BUS, "a", |_| Worker::start("test", || Ok(())))
            .expect("it is its own");
        let (_unblock, blocked) = mpsc::channel::<()>();
        let result = worker
            .run(Duration::from_millis(20), move |()| {
                let _ = blocked.recv();
                Ok(())
            })
            .await;
        assert!(matches!(result, Err(Failure::TimedOut)));

        access.release(BUS, "a").expect("it is its own");
        assert_eq!(access.status(BUS).state, BusState::Degraded);
        let error = access.acquire(&registry, BUS, client("b"));
        assert_eq!(error.expect_err("stuck").code, ErrorCode::Degraded);
        access
            .acquire(&registry, OTHER, client("b"))
            .expect("the other bus works");

        // The same port and names, but a new connection.
        sysfs.unplug("1-2");
        sysfs.plug_mcp2221("1-2", None, 8);
        let changes = registry.refresh();
        let gone: Vec<_> = changes[0].bridge.buses.iter().map(|b| &*b.id).collect();
        access.forget_missing(&registry, &gone);
        access
            .acquire(&registry, BUS, client("b"))
            .expect("it starts again");
    }

    #[test]
    fn unplugging_ends_the_lease() {
        let (sysfs, mut registry, mut access) = setup();
        access
            .acquire(&registry, BUS, client("a"))
            .expect("it is free");
        sysfs.unplug("1-2");
        registry.refresh();
        assert_eq!(access.forget_missing(&registry, &[]), [BUS]);
        let error = access.release(BUS, "a").expect_err("it is gone");
        assert_eq!(error.code, ErrorCode::NotAcquired);
    }
}
