// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Where the hardware is, and how to know that it changed.

use std::{io, os::fd::OwnedFd, path::PathBuf, sync::Arc, thread};

use rustix::{
    io::Errno,
    net::{
        AddressFamily, RecvFlags, SocketFlags, SocketType, bind,
        netlink::{self, SocketAddrNetlink},
        recv, socket_with,
    },
};
use tokio::sync::mpsc::{self, Receiver, Sender, error::TrySendError};

#[cfg(feature = "can-listen")]
use crate::can;
#[cfg(feature = "infrared")]
use crate::infrared;
#[cfg(feature = "logic-analyzer")]
use crate::logic;
#[cfg(feature = "lora-sensors")]
use crate::lora;
#[cfg(feature = "radio-spectrum")]
use crate::radio;
use crate::{adc, devices::Node, discovery::Label, gpio, i2c, onewire, pwm, spi, uart, wifi};

/// Multicast group where udev announces devices, once their permissions are set.
const UDEV_GROUP: u32 = 2;

type Open<A> = Arc<dyn Fn(&Node) -> Box<A> + Send + Sync>;

#[cfg(feature = "logic-analyzer")]
type Find = Arc<dyn Fn(&Node) -> io::Result<logic::Source> + Send + Sync>;

type Measure = Arc<dyn Fn(&Node) -> Option<u32> + Send + Sync>;

/// How to operate each kind of bus. Tests replace them with simulated ones.
#[derive(Clone)]
pub struct Adapters {
    pub i2c: Open<dyn i2c::Adapter>,
    pub gpio: Open<dyn gpio::Adapter>,
    /// Tells apart the GPIO chips of a bridge.
    pub gpio_label: Label,
    pub adc: Open<dyn adc::Adapter>,
    pub uart: Open<dyn uart::Adapter>,
    pub spi: Open<dyn spi::Adapter>,
    pub onewire: Open<dyn onewire::Adapter>,
    pub pwm: Open<dyn pwm::Adapter>,
    #[cfg(feature = "can-listen")]
    pub can: Open<dyn can::Interface>,
    #[cfg(feature = "infrared")]
    pub infrared: Open<dyn infrared::Adapter>,
    /// How `sigrok-cli` finds an analyzer.
    #[cfg(feature = "logic-analyzer")]
    pub logic: Find,
    /// Which programs use a radio receiver.
    #[cfg(feature = "radio-spectrum")]
    pub radio: Arc<dyn Fn(&Node) -> radio::Source + Send + Sync>,
    /// The program that reads a LoRa board.
    #[cfg(feature = "lora-sensors")]
    pub lora: lora::Reader,
    /// Reaches the program that reads the Bluetooth traffic.
    #[cfg(feature = "ble-capture")]
    pub traffic: crate::traffic::Connect,
    /// Signals of the `WiFi` networks in dBm, if the driver says them.
    pub wifi: wifi::Meter,
    /// Measures the circuit's voltage in millivolts, if the bridge can.
    pub target_voltage: Measure,
}

impl Adapters {
    /// The kernel's drivers.
    #[must_use]
    pub fn kernel() -> Self {
        Self {
            i2c: Arc::new(|node| Box::new(i2c::KernelAdapter::new(node))),
            gpio: Arc::new(|node| Box::new(gpio::KernelAdapter::new(node))),
            gpio_label: Arc::new(gpio::label),
            adc: Arc::new(|node| Box::new(adc::KernelAdapter::new(node))),
            uart: Arc::new(|node| Box::new(uart::KernelAdapter::new(node))),
            spi: Arc::new(|node| Box::new(spi::KernelAdapter::new(node))),
            onewire: Arc::new(|node| Box::new(onewire::KernelAdapter::new(node))),
            pwm: Arc::new(|node| Box::new(pwm::KernelAdapter::new(node))),
            #[cfg(feature = "can-listen")]
            can: Arc::new(|node| Box::new(can::KernelInterface::new(node))),
            #[cfg(feature = "infrared")]
            infrared: Arc::new(|node| Box::new(infrared::KernelAdapter::new(node))),
            #[cfg(feature = "logic-analyzer")]
            logic: Arc::new(logic::Source::of),
            #[cfg(feature = "radio-spectrum")]
            radio: Arc::new(radio::Source::usb),
            #[cfg(feature = "lora-sensors")]
            lora: lora::Reader::default(),
            #[cfg(feature = "ble-capture")]
            traffic: Arc::new(crate::traffic::helper),
            wifi: Arc::new(wifi::kernel_signals),
            // No bridge has a channel known to be connected to the circuit's supply.
            target_voltage: Arc::new(|_| None),
        }
    }
}

/// Source of devices. Tests use a directory and send the notices themselves.
pub struct Hardware {
    pub sysfs: PathBuf,
    pub adapters: Adapters,
    /// A message means that something may have changed, and everything is read
    /// again. One pending message is enough for any number of changes.
    pub changes: Receiver<()>,
}

impl Hardware {
    /// The hardware of this computer. It listens from this moment, so nothing is
    /// missed between the first scan and the first notice.
    ///
    /// # Errors
    ///
    /// Fails if the kernel does not allow listening for device changes.
    pub fn system() -> io::Result<Self> {
        let socket = socket_with(
            AddressFamily::NETLINK,
            SocketType::DGRAM,
            SocketFlags::CLOEXEC,
            Some(netlink::KOBJECT_UEVENT),
        )?;
        bind(&socket, &SocketAddrNetlink::new(0, UDEV_GROUP))?;
        let (sender, changes) = mpsc::channel(1);
        thread::Builder::new()
            .name("devices".into())
            .spawn(move || listen(&socket, &sender))?;
        Ok(Self {
            sysfs: "/sys".into(),
            adapters: Adapters::kernel(),
            changes,
        })
    }
}

/// Ends on an unexpected error, which closes the channel and stops the daemon.
fn listen(socket: &OwnedFd, sender: &Sender<()>) {
    let mut message = [0_u8; 8192];
    loop {
        match recv(socket, &mut message, RecvFlags::empty()) {
            // The content is not used: any program could have sent it.
            // `NOBUFS` means that notices were lost, so looking again is needed.
            Ok(_) | Err(Errno::NOBUFS) => {
                if let Err(TrySendError::Closed(())) = sender.try_send(()) {
                    return;
                }
            }
            Err(Errno::INTR) => {}
            Err(error) => {
                eprintln!("interpres: cannot listen for device changes: {error}");
                return;
            }
        }
    }
}
