// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The daemon, on buses that the kernel simulates. Only `tests/vm` runs it.
//!
//! Its arguments are nodes such as `i2c-0`, `gpiochip0` or `can0`. They belong to no
//! USB bridge, so the daemon refuses them. Here a copy of sysfs says that they do, and
//! everything else is what a bridge uses: the same drivers, service and permissions.

use std::{
    env, fs, io,
    path::Path,
    sync::{Arc, Mutex, PoisonError},
};

use interpres::{
    authorization::WritePermit,
    can::{Interface, KernelInterface, Receiver, State},
    devices::Node,
    flags,
    hardware::{Adapters, Hardware},
    i2c::{Adapter, Functions, KernelAdapter, Probe},
    operations::Operator,
    service::Service,
    sessions::Recorder,
};
use interpres_testing::Sysfs;
use rustix::io::Errno;
use tokio::{
    signal::unix::{SignalKind, signal},
    sync::mpsc,
};
use zbus::connection;

/// A virtual interface has no controller to configure, and reaches no wire. What it
/// receives comes from the kernel like the frames of an adapter.
struct Virtual {
    kernel: KernelInterface,
    /// Whether it is up, and the speed that was asked for.
    asked: Mutex<(bool, Option<u32>)>,
}

impl Virtual {
    fn ask(&self, change: impl FnOnce(&mut (bool, Option<u32>))) {
        change(&mut self.asked.lock().unwrap_or_else(PoisonError::into_inner));
    }
}

impl Interface for Virtual {
    fn state(&self) -> io::Result<State> {
        // It fails if the interface disappears, as with a real one.
        let state = self.kernel.state()?;
        assert_eq!(state.announces_listen_only, None, "it is not virtual");
        let mut asked = (false, None);
        self.ask(|current| asked = *current);
        Ok(State {
            up: asked.0,
            announces_listen_only: Some(true),
            listen_only: true,
            bitrate: asked.1,
        })
    }

    fn configure(&self, bitrate: u32) -> io::Result<()> {
        self.ask(|asked| asked.1 = Some(bitrate));
        Ok(())
    }

    fn bring_up(&self) -> io::Result<()> {
        self.kernel.bring_up()?;
        self.ask(|asked| asked.0 = true);
        Ok(())
    }

    fn bring_down(&self) -> io::Result<()> {
        self.ask(|asked| asked.0 = false);
        self.kernel.bring_down()
    }

    fn receiver(&self) -> io::Result<Box<dyn Receiver>> {
        self.kernel.receiver()
    }
}

/// `i2c-stub` says that the adapter does not exist when nobody has an address. The
/// driver of the MCP2221 says that nobody answered.
struct Stub(KernelAdapter);

fn no_answer<T>(result: io::Result<T>) -> io::Result<T> {
    result.map_err(|error| match Errno::from_io_error(&error) {
        Some(Errno::NODEV) => Errno::NXIO.into(),
        _ => error,
    })
}

impl Adapter for Stub {
    fn functions(&mut self) -> io::Result<Functions> {
        self.0.functions()
    }

    fn probe(&mut self, address: u8, probe: Probe) -> io::Result<()> {
        no_answer(self.0.probe(address, probe))
    }

    fn read(&mut self, address: u8, register: &[u8], data: &mut [u8]) -> io::Result<()> {
        no_answer(self.0.read(address, register, data))
    }

    fn read_block(&mut self, address: u8, register: u8, length: u8) -> io::Result<Vec<u8>> {
        no_answer(self.0.read_block(address, register, length))
    }

    fn write(
        &mut self,
        address: u8,
        written: &[u8],
        data: &mut [u8],
        permit: &WritePermit,
    ) -> io::Result<()> {
        no_answer(self.0.write(address, written, data, permit))
    }

    fn write_block(
        &mut self,
        address: u8,
        register: u8,
        written: &[u8],
        permit: &WritePermit,
    ) -> io::Result<()> {
        no_answer(self.0.write_block(address, register, written, permit))
    }
}

/// Says that a GPIO chip is the one of a Raspberry Pi Pico, which announces edges and has
/// lost none.
fn add_pico(sysfs: &Sysfs, position: usize, chip: &str) {
    let port = format!("1-{}", position + 1);
    let usb = sysfs.plug(&port, "1d50", "6170", Some(chip));
    let gpio = format!("{usb}/{port}:1.0/dln2-gpio.1.auto");
    let path = format!("{gpio}/{chip}");
    sysfs.write(&usb, "bcdDevice", "0015");
    sysfs.write(&gpio, "edges_lost", "0");
    sysfs.bind(&gpio, "pico-gpio");
    sysfs.node("bus/gpio/devices", &path);
    let real = Path::new("/sys/bus/gpio/devices").join(chip).join("dev");
    let number = fs::read_to_string(real).expect("the chip exists");
    sysfs.write(&path, "dev", number.trim());
}

/// Adds a node of this computer to the copy, in the place that a bridge gives it. With
/// `pico:` before its name, that bridge is a Pico.
fn add(sysfs: &Sysfs, position: usize, name: &str) {
    if let Some(chip) = name.strip_prefix("pico:") {
        return add_pico(sysfs, position, chip);
    }
    let port = format!("1-{}", position + 1);
    let (list, identifiers, place) = if name.starts_with("i2c-") {
        ("class/i2c-dev", ("04d8", "00dd"), format!("{name}/i2c-dev"))
    } else if name.starts_with("gpiochip") {
        ("bus/gpio/devices", ("04d8", "00dd"), "hid".into())
    } else if name.starts_with("lirc") {
        ("class/lirc", ("0471", "0815"), "rc/rc0".into())
    } else {
        ("class/net", ("1d50", "606f"), "net".into())
    };
    let usb = sysfs.plug(&port, identifiers.0, identifiers.1, Some(name));
    let path = format!("{usb}/{port}:1.0/{place}/{name}");
    sysfs.node(list, &path);
    for attribute in ["dev", "ifindex", "dev_port"] {
        let real = Path::new("/sys").join(list).join(name).join(attribute);
        if let Ok(value) = fs::read_to_string(real) {
            sysfs.write(&path, attribute, value.trim());
        }
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let sysfs = Sysfs::new();
    for (position, name) in env::args().skip(1).enumerate() {
        add(&sysfs, position, &name);
    }
    let mut adapters = Adapters::kernel();
    adapters.i2c = Arc::new(|node: &Node| Box::new(Stub(KernelAdapter::new(node))));
    adapters.can = Arc::new(|node: &Node| {
        Box::new(Virtual {
            kernel: KernelInterface::new(node),
            asked: Mutex::default(),
        })
    });
    let (sender, changes) = mpsc::channel(1);
    let hardware = Hardware {
        sysfs: sysfs.path().into(),
        adapters,
        changes,
    };
    let recorder = Recorder::new(Path::new("/var/lib/interpres/sessions")).expect("it is ours");
    let operator = Operator::new(recorder);
    let service = Service::start(
        connection::Builder::system(),
        flags::load(Path::new(flags::DEFAULT_PATH)).expect("they are valid"),
        hardware,
        operator.clone(),
    )
    .await
    .expect("it is published on the system bus");
    let stopper = service.stopper();
    let mut terminate = signal(SignalKind::terminate()).expect("signals work");
    tokio::select! {
        result = service.run() => result.expect("it runs until the signal"),
        _ = terminate.recv() => {}
    }
    stopper.stop().await;
    let closed = operator.recorder(Recorder::close).await;
    closed.expect("the session is closed");
    // Bridges stay connected until here.
    drop(sender);
}
