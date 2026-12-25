// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! A daemon with simulated hardware, shared by the integration tests.

#![allow(dead_code, reason = "each test program uses a part")]

use interpres::{
    flags,
    hardware::{Adapters, Hardware},
    operations::Operator,
    service::Service,
    sessions::Recorder,
};
use interpres_client::Client;
use interpres_testing::{Bus, Polkit, Sysfs};
use tokio::sync::mpsc::{self, Sender};
use zbus::connection;

/// Runs the service. Dropping the sender stops it.
pub async fn serve(bus: &Bus, sysfs: &Sysfs, flags: &str, adapters: Adapters) -> Sender<()> {
    serve_with_polkit(bus, sysfs, flags, adapters).await.0
}

/// The same, with control over the answers of polkit.
pub async fn serve_with_polkit(
    bus: &Bus,
    sysfs: &Sysfs,
    flags: &str,
    adapters: Adapters,
) -> (Sender<()>, Polkit) {
    let (service, sender, polkit) = start(bus, sysfs, flags, adapters).await;
    tokio::spawn(service.run());
    (sender, polkit)
}

/// The same, before it runs.
pub async fn start(
    bus: &Bus,
    sysfs: &Sysfs,
    flags: &str,
    adapters: Adapters,
) -> (Service, Sender<()>, Polkit) {
    let polkit = Polkit::start(bus).await;
    let path = bus.directory().join("flags.toml");
    std::fs::write(&path, flags).expect("the flags are written");
    let (sender, changes) = mpsc::channel(1);
    let hardware = Hardware {
        sysfs: sysfs.path().into(),
        changes,
        adapters,
    };
    let service = Service::start(
        connection::Builder::address(bus.address()),
        flags::load(&path).expect("the flags are valid"),
        hardware,
        Operator::new(Recorder::new(bus.directory().join("sessions")).expect("it works")),
    )
    .await
    .expect("the service starts");
    (service, sender, polkit)
}

pub async fn client(bus: &Bus) -> Client {
    Client::with_connection(&bus.connect().await)
        .await
        .expect("the daemon answers")
}
