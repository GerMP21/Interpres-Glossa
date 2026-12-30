// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Simulated devices, only for tests. Release builds reject them.

use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    fs::{File, OpenOptions},
    io::{self, Read as _, Write as _},
    os::{fd::OwnedFd, unix::fs::OpenOptionsExt},
    path::PathBuf,
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak},
    thread,
    time::{Duration, Instant},
};

use interpres_client::{
    GpioDirection, GpioEdge, GpioLine, IrCode, IrDevice, OneWireStatus, ReceptionErrors,
    TimeSource, UartPort, UartSettings,
};
use interpres_decoders::can::parse_candump;
use rustix::{
    event::PollFlags,
    fs::OFlags,
    io::Errno,
    net::{AddressFamily, SendFlags, SocketFlags, SocketType, send, socketpair},
    pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt},
};

use crate::{
    adc::{self, Sample},
    authorization::WritePermit,
    bridges::Bridge,
    can,
    edges::{self, Edge},
    gpio,
    hardware::Adapters,
    i2c::{Adapter, Functions, Probe},
    infrared,
    jobs::lock,
    onewire,
    pwm::{self, Waveform},
    spi,
    uart::{self, now_ns},
};

#[derive(Default)]
struct I2cState {
    /// Memory of each device.
    devices: BTreeMap<u8, Vec<u8>>,
    /// Chips whose registers have 16 bits, and whether they keep what is written.
    words: BTreeMap<u8, (BTreeMap<u8, [u8; 2]>, bool)>,
    used_by_kernel: Option<u8>,
    functions: std::ffi::c_ulong,
    failure: Option<Errno>,
    /// Register whose reads fail.
    broken_register: Option<u8>,
    block_limit: Option<usize>,
    log: Vec<String>,
}

/// An I2C bus that answers like the driver of the bridge it is connected to.
#[derive(Clone)]
pub struct I2cBus(Arc<Mutex<I2cState>>);

impl Default for I2cBus {
    fn default() -> Self {
        Self::new()
    }
}

impl I2cBus {
    /// A working bus without devices.
    #[must_use]
    pub fn new() -> Self {
        let state = I2cState {
            functions: Functions::RAW
                | Functions::QUICK
                | Functions::READ_BYTE
                | Functions::READ_BLOCK
                | Functions::WRITE_BLOCK,
            ..I2cState::default()
        };
        Self(Arc::new(Mutex::new(state)))
    }

    fn state(&self) -> MutexGuard<'_, I2cState> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Connects a device with the given values from each register onwards.
    pub fn add(&self, address: u8, registers: &[(u16, &[u8])]) {
        let mut memory = vec![0; 0x1_0000];
        for (register, values) in registers {
            let start = usize::from(*register);
            memory[start..start + values.len()].copy_from_slice(values);
        }
        self.state().devices.insert(address, memory);
    }

    /// Adds a chip whose registers have 16 bits, the highest first. Without `keeps`, it
    /// ignores what is written.
    pub fn add_words(&self, address: u8, registers: &[(u8, u16)], keeps: bool) {
        let registers = registers.iter();
        let registers = registers.map(|(register, value)| (*register, value.to_be_bytes()));
        let chip = (registers.collect(), keeps);
        self.state().words.insert(address, chip);
        self.add(address, &[]);
    }

    /// Makes every operation fail, or work again.
    pub fn fail_with(&self, failure: Option<Errno>) {
        self.state().failure = failure;
    }

    /// Makes the reads that start at a register fail.
    pub fn break_register(&self, register: u8) {
        self.state().broken_register = Some(register);
    }

    pub fn set_functions(&self, functions: std::ffi::c_ulong) {
        self.state().functions = functions;
    }

    pub fn set_used_by_kernel(&self, address: u8) {
        self.state().used_by_kernel = Some(address);
    }

    /// Makes SMBus blocks end early.
    pub fn truncate_blocks(&self, length: usize) {
        self.state().block_limit = Some(length);
    }

    /// Everything that reached the bus.
    #[must_use]
    pub fn log(&self) -> Vec<String> {
        self.state().log.clone()
    }

    /// The bus as seen through a bridge.
    #[must_use]
    pub fn adapter(&self, bridge: &Bridge) -> Box<dyn Adapter> {
        Box::new(I2cAdapter {
            bus: self.clone(),
            no_answer: bridge.no_answer.unwrap_or(Errno::NXIO),
        })
    }

    /// Uses this bus for every bridge of a daemon.
    #[must_use]
    pub fn adapters(&self) -> Adapters {
        adapters(self, &GpioChip::new(4), &AdcInput::default())
    }
}

/// The Bluetooth traffic of a computer, read by the real helper program.
#[derive(Clone, Default)]
pub struct AirTraffic {
    monitor: Arc<Mutex<Option<OwnedFd>>>,
}

impl AirTraffic {
    #[must_use]
    pub fn adapters(&self) -> Adapters {
        let air = self.clone();
        Adapters {
            traffic: air.connect(),
            ..I2cBus::new().adapters()
        }
    }

    /// Starts the program for each capture, as systemd does.
    #[must_use]
    pub fn connect(self) -> crate::traffic::Connect {
        Arc::new(move || {
            let pair = |kind| socketpair(AddressFamily::UNIX, kind, SocketFlags::CLOEXEC, None);
            let (daemon, helper) = pair(SocketType::SEQPACKET)?;
            let (inside, monitor) = pair(SocketType::DGRAM)?;
            *lock(&self.monitor) = Some(monitor);
            thread::spawn(move || interpres_ble_capture::serve(&helper, || Ok(inside)));
            Ok(daemon)
        })
    }

    /// The kernel sees a packet, with the numbers of `btsnoop(7)`.
    ///
    /// # Panics
    ///
    /// Panics if there was no capture.
    pub fn send(&self, kind: u16, data: &[u8]) {
        let length = u16::try_from(data.len()).expect("it is short");
        let header = [kind, 0, length].map(u16::to_le_bytes).concat();
        let monitor = lock(&self.monitor);
        let monitor = monitor.as_ref().expect("somebody captures");
        send(monitor, &[&header, data].concat(), SendFlags::NOSIGNAL).expect("it is read");
    }

    /// A device announces itself.
    pub fn announce(&self, address: [u8; 6]) {
        let mut address = address;
        address.reverse();
        let start = [0x3e, 12, 0x02, 1, 0, 1];
        self.send(3, &[&start[..], &address, &[0, 0xc0]].concat());
    }
}

/// Uses the same simulated devices for every bridge of a daemon.
#[must_use]
pub fn adapters(i2c: &I2cBus, chip: &GpioChip, input: &AdcInput) -> Adapters {
    let (i2c, chip, input) = (i2c.clone(), chip.clone(), input.clone());
    Adapters {
        infrared: Arc::new(|_| Box::new(InfraredDevice::default())),
        logic: Arc::new(|_| Err(Errno::NODEV.into())),
        radio: Arc::new(crate::radio::Source::usb),
        // No test uses the program of this computer, if it has one.
        lora: crate::lora::Reader {
            program: "/nonexistent/interpres-lora-reader".into(),
            ..crate::lora::Reader::default()
        },
        traffic: Arc::new(|| Err(Errno::NOENT.into())),
        i2c: Arc::new(move |node| i2c.adapter(node.bridge())),
        gpio: Arc::new(move |_| chip.adapter()),
        gpio_label: Arc::new(|node| std::fs::read_to_string(node.sysfs().join("label"))),
        adc: Arc::new(move |_| Box::new(input.clone())),
        uart: Arc::new(|_| Box::new(NoSerial)),
        spi: Arc::new(|_| SpiBus::default().adapter()),
        onewire: Arc::new(|_| Box::new(OneWireLine::default())),
        pwm: Arc::new(|_| Box::new(PwmChip::default().adapter())),
        can: Arc::new(|_| Box::new(CanBus::new())),
        wifi: Arc::new(|_| Vec::new()),
        target_voltage: Arc::new(|_| None),
    }
}

struct I2cAdapter {
    bus: I2cBus,
    no_answer: Errno,
}

impl I2cAdapter {
    fn device<T>(
        &self,
        address: u8,
        entry: String,
        action: impl FnOnce(&mut Vec<u8>) -> T,
    ) -> io::Result<T> {
        let mut state = self.bus.state();
        state.log.push(entry);
        if let Some(failure) = state.failure {
            return Err(failure.into());
        }
        if state.used_by_kernel == Some(address) {
            return Err(Errno::BUSY.into());
        }
        let device = state.devices.get_mut(&address);
        Ok(action(device.ok_or(self.no_answer)?))
    }
}

/// Like a chip with 8-bit registers: the first byte chooses one.
fn store(memory: &mut [u8], written: &[u8], data: &mut [u8]) {
    let start = usize::from(written[0]);
    memory[start..start + written.len() - 1].copy_from_slice(&written[1..]);
    let end = start + written.len() - 1;
    data.copy_from_slice(&memory[end..end + data.len()]);
}

impl Adapter for I2cAdapter {
    fn functions(&mut self) -> io::Result<Functions> {
        Ok(Functions(self.bus.state().functions))
    }

    fn probe(&mut self, address: u8, probe: Probe) -> io::Result<()> {
        self.device(address, format!("{probe:?} {address:02x}"), |_| ())
    }

    fn read(&mut self, address: u8, register: &[u8], data: &mut [u8]) -> io::Result<()> {
        let entry = format!("read {address:02x} {register:02x?} {}", data.len());
        let broken = self.bus.state().broken_register;
        if broken.is_some() && register.first().copied() == broken {
            return Err(Errno::REMOTEIO.into());
        }
        let start = register
            .iter()
            .fold(0, |start, byte| start << 8 | usize::from(*byte));
        let words = self.bus.state().words.get(&address).cloned();
        self.device(address, entry, |memory| {
            if let (Some((words, _)), [register]) = (&words, register) {
                let word = words.get(register).copied().unwrap_or_default();
                data.fill(0);
                data.iter_mut()
                    .zip(word)
                    .for_each(|(byte, own)| *byte = own);
                return;
            }
            for (offset, byte) in data.iter_mut().enumerate() {
                *byte = memory[(start + offset) % memory.len()];
            }
        })
    }

    fn write(
        &mut self,
        address: u8,
        written: &[u8],
        data: &mut [u8],
        _permit: &WritePermit,
    ) -> io::Result<()> {
        let entry = format!("write {address:02x} {written:02x?} {}", data.len());
        if let Some((words, true)) = self.bus.state().words.get_mut(&address)
            && let [register, high, low] = *written
        {
            words.insert(register, [high, low]);
        }
        self.device(address, entry, |memory| store(memory, written, data))
    }

    fn write_block(
        &mut self,
        address: u8,
        register: u8,
        written: &[u8],
        _permit: &WritePermit,
    ) -> io::Result<()> {
        let entry = format!("write_block {address:02x} {register:02x} {written:02x?}");
        let whole = [&[register], written].concat();
        if let Some((words, true)) = self.bus.state().words.get_mut(&address)
            && let [high, low] = *written
        {
            words.insert(register, [high, low]);
        }
        self.device(address, entry, |memory| store(memory, &whole, &mut []))
    }

    fn read_block(&mut self, address: u8, register: u8, length: u8) -> io::Result<Vec<u8>> {
        let mut data = vec![0; length.into()];
        self.read(address, &[register], &mut data)?;
        data.truncate(self.bus.state().block_limit.unwrap_or(usize::MAX));
        Ok(data)
    }
}

/// What is connected to a simulated SPI bus.
#[derive(Default)]
enum Chip {
    /// The data line stays high.
    #[default]
    Nothing,
    /// The output joined to the input.
    Joined,
    Flash(Flash),
}

/// A flash memory that can only be identified and read.
#[derive(Clone, Default)]
pub struct Flash {
    pub identity: [u8; 3],
    /// It starts again at its end.
    pub memory: Vec<u8>,
    /// What it says about itself, or nothing.
    pub parameters: Vec<u8>,
    /// Whether it is programming.
    pub busy: bool,
    /// Address of a byte that changes each time it is read.
    pub unstable: Option<usize>,
}

impl Flash {
    /// Parameters with a capacity in bytes, in the form of JESD216.
    #[must_use]
    pub fn parameters(capacity: u32, four_byte_read: bool) -> Vec<u8> {
        let mut data = b"SFDP\x06\x01\x01\xff".to_vec();
        data.extend([0x00, 0x06, 0x01, 0x10, 0x30, 0, 0, 0xff]);
        data.extend([0x84, 0x00, 0x01, 0x02, 0x80, 0, 0, 0xff]);
        data.resize(0x30, 0xff);
        data.extend(0xfff9_20e5_u32.to_le_bytes());
        data.extend((capacity * 8 - 1).to_le_bytes());
        data.resize(0x80, 0xff);
        data.extend([u8::from(four_byte_read), 0, 0, 0xff]);
        data
    }

    fn content(&mut self, start: usize, answer: &mut [u8]) {
        let size = self.memory.len().max(1);
        for (offset, byte) in answer.iter_mut().enumerate() {
            let address = (start + offset) % size;
            *byte = self.memory.get(address).copied().unwrap_or(0xff);
            if self.unstable == Some(address) {
                self.memory[address] = !*byte;
            }
        }
    }

    fn answer(&mut self, sent: &[u8]) -> Vec<u8> {
        let mut answer = vec![0xff; sent.len()];
        let address = |bytes: &[u8]| {
            let join = |value, byte: &u8| value << 8 | usize::from(*byte);
            bytes.iter().fold(0, join)
        };
        match sent {
            [0x9f, ..] => {
                for (byte, own) in answer[1..].iter_mut().zip(self.identity) {
                    *byte = own;
                }
            }
            [0x05, ..] => answer[1..].fill(self.busy.into()),
            [0x5a, place @ ..] if place.len() > 4 => {
                let own = self.parameters.iter().skip(address(&place[..3]));
                for (byte, own) in answer[5..].iter_mut().zip(own) {
                    *byte = *own;
                }
            }
            [0x03, place @ ..] if place.len() > 3 => {
                self.content(address(&place[..3]), &mut answer[4..]);
            }
            [0x13, place @ ..] if place.len() > 4 => {
                self.content(address(&place[..4]), &mut answer[5..]);
            }
            _ => {}
        }
        answer
    }
}

#[derive(Default)]
struct SpiState {
    chip: Chip,
    failure: Option<Errno>,
    /// Transfers that still work before something happens.
    remaining: Option<(usize, Accident)>,
    log: Vec<String>,
}

/// Something that happens in the middle of a copy.
#[derive(Clone, Copy)]
pub enum Accident {
    /// The clip moves, and the data line stays high.
    Lifted,
    Failed(Errno),
    /// Each transfer takes this long from now on.
    Slow(std::time::Duration),
}

/// An SPI bus with one chip select.
#[derive(Clone, Default)]
pub struct SpiBus(Arc<Mutex<SpiState>>);

impl SpiBus {
    fn with(chip: Chip) -> Self {
        let state = SpiState {
            chip,
            ..SpiState::default()
        };
        Self(Arc::new(Mutex::new(state)))
    }

    /// With the output joined to the input.
    #[must_use]
    pub fn joined() -> Self {
        Self::with(Chip::Joined)
    }

    /// With a flash memory that can only be identified and read.
    #[must_use]
    pub fn flash(identity: [u8; 3], memory: &[u8]) -> Self {
        Self::memory(Flash {
            identity,
            memory: memory.into(),
            ..Flash::default()
        })
    }

    /// The same, with every detail.
    #[must_use]
    pub fn memory(flash: Flash) -> Self {
        Self::with(Chip::Flash(flash))
    }

    /// Makes something happen after some more transfers.
    pub fn after(&self, transfers: usize, accident: Accident) {
        self.state().remaining = Some((transfers, accident));
    }

    fn state(&self) -> MutexGuard<'_, SpiState> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Makes every transfer fail, or work again.
    pub fn fail_with(&self, failure: Option<Errno>) {
        self.state().failure = failure;
    }

    /// Every transfer that reached the bus.
    #[must_use]
    pub fn log(&self) -> Vec<String> {
        self.state().log.clone()
    }

    #[must_use]
    pub fn adapter(&self) -> Box<dyn spi::Adapter> {
        Box::new(self.clone())
    }

    /// Uses this bus for every bridge of a daemon.
    #[must_use]
    pub fn adapters(&self) -> Adapters {
        let bus = self.clone();
        Adapters {
            spi: Arc::new(move |_| bus.adapter()),
            ..I2cBus::new().adapters()
        }
    }
}

impl Chip {
    fn answer(&mut self, sent: &[u8]) -> Vec<u8> {
        match self {
            Self::Nothing => vec![0xff; sent.len()],
            Self::Joined => sent.into(),
            Self::Flash(flash) => flash.answer(sent),
        }
    }
}

impl spi::Adapter for SpiBus {
    fn transfer(
        &mut self,
        settings: &spi::Settings,
        data: &[u8],
        _permit: &WritePermit,
    ) -> io::Result<(Vec<u8>, u32)> {
        let mut state = self.state();
        // The content of a whole memory would fill this.
        let entry = match data.len() {
            0..=300 => format!("mode {} {data:02x?}", settings.mode),
            length => format!("mode {} {:02x?} {length}", settings.mode, &data[..5]),
        };
        state.log.push(entry);
        if let Some((remaining, accident)) = state.remaining {
            if remaining > 0 {
                state.remaining = Some((remaining - 1, accident));
            } else {
                match accident {
                    Accident::Lifted => state.chip = Chip::Nothing,
                    Accident::Failed(error) => state.failure = Some(error),
                    Accident::Slow(time) => std::thread::sleep(time),
                }
            }
        }
        if let Some(failure) = state.failure {
            return Err(failure.into());
        }
        let clock = settings.clock_hz.unwrap_or(1_000_000);
        Ok((state.chip.answer(data), clock))
    }
}

#[derive(Clone, Default)]
struct Line {
    output: bool,
    /// Level that something outside gives to an input.
    outside: bool,
    /// Level that something outside forces on an output.
    forced: Option<bool>,
    driven: bool,
    other_function: bool,
    release_fails: bool,
    only_output: bool,
}

/// A chip with GPIO lines. Like the real ones, a line stays as it was left.
#[derive(Clone)]
pub struct GpioChip(Arc<Mutex<Vec<Line>>>, Arc<Queue>);

/// What Linux keeps for whoever watches some lines.
#[derive(Default)]
struct Queue {
    watched: Mutex<Watched>,
    changed: Condvar,
}

#[derive(Default)]
struct Watched {
    /// Nobody watches without any line. Each one has the number of its last edge.
    lines: BTreeMap<u32, u32>,
    edge: Option<GpioEdge>,
    waiting: VecDeque<Edge>,
    gone: bool,
}

struct GpioSource(Arc<Queue>);

impl edges::Source for GpioSource {
    fn read(&mut self, limit: Duration) -> io::Result<Vec<Edge>> {
        let watched = lock(&self.0.watched);
        let empty = |own: &mut Watched| own.waiting.is_empty() && !own.gone;
        let waited = self.0.changed.wait_timeout_while(watched, limit, empty);
        let (mut watched, _) = waited.unwrap_or_else(PoisonError::into_inner);
        if watched.gone {
            return Err(Errno::NODEV.into());
        }
        Ok(watched.waiting.drain(..).collect())
    }
}

impl Drop for GpioSource {
    fn drop(&mut self) {
        *lock(&self.0.watched) = Watched::default();
    }
}

impl GpioChip {
    /// A chip whose lines are low inputs.
    #[must_use]
    pub fn new(lines: usize) -> Self {
        Self(
            Arc::new(Mutex::new(vec![Line::default(); lines])),
            Arc::default(),
        )
    }

    fn lines(&self) -> MutexGuard<'_, Vec<Line>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Gives a level to an input.
    pub fn drive(&self, line: usize, high: bool) {
        let before = std::mem::replace(&mut self.lines()[line].outside, high);
        let mut watched = lock(&self.1.watched);
        let wanted = match watched.edge {
            Some(GpioEdge::Rising) => high,
            Some(GpioEdge::Falling) => !high,
            _ => true,
        };
        let line = line as u32;
        let Some(last) = watched.lines.get_mut(&line) else {
            return;
        };
        if before == high || !wanted {
            return;
        }
        *last += 1;
        let edge = Edge {
            line,
            rising: high,
            time_ns: now_ns(),
            number: *last,
        };
        // Like Linux, which forgets the oldest one.
        if watched.waiting.len() == edges::BUFFER as usize {
            watched.waiting.pop_front();
        }
        watched.waiting.push_back(edge);
        self.1.changed.notify_all();
    }

    /// Drops some edges of a line that is watched, as Linux does without room.
    pub fn drop_edges(&self, line: u32, count: u32) {
        if let Some(last) = lock(&self.1.watched).lines.get_mut(&line) {
            *last += count;
        }
    }

    /// Takes the chip away from whoever watches it.
    pub fn unplug(&self) {
        lock(&self.1.watched).gone = true;
        self.1.changed.notify_all();
    }

    /// Whether somebody watches some lines.
    #[must_use]
    pub fn is_watched(&self) -> bool {
        !lock(&self.1.watched).lines.is_empty()
    }

    /// Forces a level even against an output.
    pub fn force(&self, line: usize, high: bool) {
        self.lines()[line].forced = Some(high);
    }

    pub fn set_other_function(&self, line: usize) {
        self.lines()[line].other_function = true;
    }

    pub fn only_output(&self, line: usize) {
        self.lines()[line].only_output = true;
    }

    pub fn fail_release(&self, line: usize) {
        self.lines()[line].release_fails = true;
    }

    /// Lines that are outputs at this moment.
    #[must_use]
    pub fn outputs(&self) -> Vec<usize> {
        let lines = self.lines();
        (0..lines.len()).filter(|n| lines[*n].output).collect()
    }

    #[must_use]
    pub fn adapter(&self) -> Box<dyn gpio::Adapter> {
        Box::new(GpioAdapter {
            chip: self.clone(),
            outputs: BTreeSet::new(),
        })
    }
}

struct GpioAdapter {
    chip: GpioChip,
    outputs: BTreeSet<u32>,
}

impl GpioAdapter {
    fn line<T>(&self, line: u32, action: impl FnOnce(&mut Line) -> T) -> io::Result<T> {
        let mut lines = self.chip.lines();
        let line = lines.get_mut(line as usize).ok_or(Errno::INVAL)?;
        if line.other_function {
            return Err(Errno::NOENT.into());
        }
        Ok(action(line))
    }
}

impl gpio::Adapter for GpioAdapter {
    fn lines(&mut self) -> io::Result<Vec<GpioLine>> {
        let lines = self.chip.lines();
        let describe = |(number, line): (u32, &Line)| GpioLine {
            line: number,
            name: format!("GP{number}"),
            direction: if line.output {
                GpioDirection::Output
            } else {
                GpioDirection::Input
            },
            used_by: if self.outputs.contains(&number) {
                "interpres".into()
            } else {
                String::new()
            },
        };
        Ok((0..).zip(lines.iter()).map(describe).collect())
    }

    fn get(&mut self, line: u32) -> io::Result<bool> {
        self.line(line, |line| match line.forced {
            Some(level) => level,
            None if line.output => line.driven,
            None => line.outside,
        })
    }

    fn set(&mut self, line: u32, high: bool, _permit: &WritePermit) -> io::Result<()> {
        self.line(line, |line| {
            line.output = true;
            line.driven = high;
        })?;
        self.outputs.insert(line);
        Ok(())
    }

    fn outputs(&self) -> Vec<u32> {
        self.outputs.iter().copied().collect()
    }

    fn release(&mut self, line: u32) -> io::Result<gpio::Left> {
        let left = self.line(line, |line| {
            if line.release_fails {
                return Err(io::Error::from(Errno::IO));
            }
            if line.only_output {
                line.driven = false;
                return Ok(gpio::Left::Low);
            }
            line.output = false;
            Ok(gpio::Left::Input)
        })??;
        self.outputs.remove(&line);
        Ok(left)
    }

    fn watch(&mut self, lines: &[u32], edge: GpioEdge) -> io::Result<Box<dyn edges::Source>> {
        for line in lines {
            self.line(*line, |line| {
                if line.output {
                    Err(Errno::BUSY)
                } else {
                    Ok(())
                }
            })??;
        }
        let mut watched = lock(&self.chip.1.watched);
        if !watched.lines.is_empty() {
            return Err(Errno::BUSY.into());
        }
        *watched = Watched {
            lines: lines.iter().map(|line| (*line, 0)).collect(),
            edge: Some(edge),
            ..Watched::default()
        };
        Ok(Box::new(GpioSource(Arc::clone(&self.chip.1))))
    }

    fn watched(&self) -> Vec<u32> {
        lock(&self.chip.1.watched).lines.keys().copied().collect()
    }
}

/// Analog channels with fixed samples.
#[derive(Clone, Default)]
pub struct AdcInput(Arc<Mutex<BTreeMap<u32, Sample>>>);

impl AdcInput {
    pub fn set(&self, channel: u32, raw: i64, scale: Option<f64>) {
        let mut channels = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let offset = 0.0;
        channels.insert(channel, Sample { raw, scale, offset });
    }
}

impl adc::Adapter for AdcInput {
    fn channels(&mut self) -> io::Result<Vec<u32>> {
        let channels = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(channels.keys().copied().collect())
    }

    fn sample(&mut self, channel: u32) -> io::Result<Sample> {
        let channels = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(*channels.get(&channel).ok_or(Errno::NOENT)?)
    }
}

/// A 1-Wire line with DS18B20 thermometers and other devices.
#[derive(Clone, Default)]
pub struct OneWireLine(Arc<Mutex<OneWireState>>);

#[derive(Default)]
struct OneWireState {
    off: bool,
    problem: String,
    /// The answer of each device, by its number.
    devices: BTreeMap<[u8; 8], [u8; 9]>,
    /// Exchanges until every device leaves.
    left: Option<usize>,
    log: Vec<String>,
}

impl OneWireLine {
    /// Connects a device that answers these bytes.
    pub fn add(&self, number: [u8; 8], memory: [u8; 9]) {
        lock(&self.0).devices.insert(number, memory);
    }

    /// Connects a DS18B20 of 12 bits with this temperature, in sixteenths of a degree.
    pub fn thermometer(&self, number: [u8; 8], sixteenths: i16) {
        let [low, high] = sixteenths.to_le_bytes();
        let mut memory = [low, high, 0x4b, 0x46, 0x7f, 0xff, 0x0c, 0x10, 0];
        memory[8] = interpres_decoders::onewire::crc(&memory[..8]);
        self.add(number, memory);
    }

    /// Everybody leaves after this many exchanges.
    pub fn leave_after(&self, exchanges: usize) {
        lock(&self.0).left = Some(exchanges);
    }

    pub fn turn(&self, on: bool) {
        lock(&self.0).off = !on;
    }

    /// The kernel does not let programs use it.
    pub fn refuse(&self, problem: &str) {
        lock(&self.0).problem = problem.into();
    }

    /// Everything that was sent.
    #[must_use]
    pub fn log(&self) -> Vec<String> {
        lock(&self.0).log.clone()
    }
}

impl onewire::Adapter for OneWireLine {
    fn status(&mut self) -> io::Result<OneWireStatus> {
        let state = lock(&self.0);
        Ok(OneWireStatus {
            on: !state.off,
            switch: "/sys/simulated/onewire".into(),
            problem: state.problem.clone(),
        })
    }

    fn search(&mut self, _: &WritePermit) -> io::Result<Vec<[u8; 8]>> {
        let mut state = lock(&self.0);
        state.log.push("search".into());
        Ok(state.devices.keys().copied().collect())
    }

    fn exchange(&mut self, written: &[u8], length: usize, _: &WritePermit) -> io::Result<Vec<u8>> {
        let mut state = lock(&self.0);
        let bytes: Vec<_> = written.iter().map(|byte| format!("{byte:02x}")).collect();
        state
            .log
            .push(format!("reset {} r:{length}", bytes.concat()));
        if let Some(left) = &mut state.left {
            if *left == 0 {
                state.devices.clear();
            } else {
                *left -= 1;
            }
        }
        if state.devices.is_empty() {
            return Err(onewire::no_answer());
        }
        // Without the one that was called, the line stays high.
        let called = state
            .devices
            .iter()
            .find(|(own, _)| written[1..9] == own[..]);
        let memory = called.map_or([0xff; 9], |(_, memory)| *memory);
        Ok(memory[..length].into())
    }
}

/// The signals of a bridge, which rounds down to steps of 20 ns.
#[derive(Clone, Default)]
pub struct PwmChip(Arc<Mutex<PwmState>>);

#[derive(Default)]
struct PwmState {
    on: BTreeMap<u32, Waveform>,
    /// Pins that something else has.
    taken: BTreeSet<u32>,
    /// What the next signal fails with, and whether it is on anyway.
    failure: Option<(Errno, bool)>,
    /// The driver says that it makes something else.
    wrong: bool,
    release_fails: BTreeSet<u32>,
    delay: Duration,
    log: Vec<String>,
}

impl PwmChip {
    /// Signals that are on at this moment.
    #[must_use]
    pub fn on(&self) -> Vec<(u32, Waveform)> {
        let state = lock(&self.0);
        state.on.iter().map(|(own, wave)| (*own, *wave)).collect()
    }

    /// Everything that changed a pin.
    #[must_use]
    pub fn log(&self) -> Vec<String> {
        lock(&self.0).log.clone()
    }

    /// Another program takes the pin of a channel.
    pub fn take(&self, channel: u32) {
        lock(&self.0).taken.insert(channel);
    }

    /// The next signal fails, although it can be on.
    pub fn fail(&self, errno: Errno, on: bool) {
        lock(&self.0).failure = Some((errno, on));
    }

    /// From now on, the driver announces another pulse.
    pub fn lie(&self) {
        lock(&self.0).wrong = true;
    }

    /// The release of a channel fails once.
    pub fn fail_release(&self, channel: u32) {
        lock(&self.0).release_fails.insert(channel);
    }

    /// Starting a signal takes this long.
    pub fn delay(&self, time: Duration) {
        lock(&self.0).delay = time;
    }

    /// A program that opens it.
    #[must_use]
    pub fn adapter(&self) -> impl pwm::Adapter + use<> {
        PwmAdapter {
            chip: self.clone(),
            kept: BTreeSet::new(),
        }
    }
}

struct PwmAdapter {
    chip: PwmChip,
    kept: BTreeSet<u32>,
}

impl pwm::Adapter for PwmAdapter {
    fn round(&mut self, channel: u32, wanted: Waveform) -> io::Result<Waveform> {
        if lock(&self.chip.0).taken.contains(&channel) {
            return Err(Errno::BUSY.into());
        }
        Ok(Waveform {
            period_ns: wanted.period_ns / 20 * 20,
            pulse_ns: wanted.pulse_ns / 20 * 20,
        })
    }

    fn set(&mut self, channel: u32, wanted: Waveform, _: &WritePermit) -> io::Result<()> {
        let real = self.round(channel, wanted)?;
        let mut state = lock(&self.chip.0);
        let (pulse, period) = (real.pulse_ns, real.period_ns);
        state.log.push(format!("set {channel} {pulse}/{period}"));
        let delay = state.delay;
        let failure = state.failure.take();
        if failure.is_none_or(|(_, on)| on) {
            state.on.insert(channel, real);
            self.kept.insert(channel);
        }
        drop(state);
        std::thread::sleep(delay);
        failure.map_or(Ok(()), |(errno, _)| Err(errno.into()))
    }

    fn get(&mut self, channel: u32) -> io::Result<Waveform> {
        let state = lock(&self.chip.0);
        let mut real = *state.on.get(&channel).ok_or(Errno::INVAL)?;
        if state.wrong {
            real.pulse_ns += 20;
        }
        Ok(real)
    }

    fn kept(&self) -> Vec<u32> {
        self.kept.iter().copied().collect()
    }

    fn release(&mut self, channel: u32) -> io::Result<()> {
        let mut state = lock(&self.chip.0);
        if !self.kept.contains(&channel) {
            return Ok(());
        }
        if state.release_fails.remove(&channel) {
            return Err(Errno::IO.into());
        }
        state.log.push(format!("release {channel}"));
        state.on.remove(&channel);
        self.kept.remove(&channel);
        Ok(())
    }
}

/// Like Linux, which frees every channel of a node that is closed.
impl Drop for PwmAdapter {
    fn drop(&mut self) {
        let mut state = lock(&self.chip.0);
        for channel in &self.kept {
            state.log.push(format!("close {channel}"));
            state.on.remove(channel);
        }
    }
}

/// A transceiver that hears what it is told to, and remembers what it sent.
#[derive(Clone)]
pub struct InfraredDevice(Arc<Mutex<InfraredState>>);

struct InfraredState {
    can: IrDevice,
    heard: VecDeque<IrCode>,
    sent: Vec<(Vec<u32>, u32)>,
}

impl Default for InfraredDevice {
    fn default() -> Self {
        Self::new(true, true)
    }
}

impl InfraredDevice {
    #[must_use]
    pub fn new(receives: bool, sends: bool) -> Self {
        let can = IrDevice {
            receives,
            sends,
            sets_carrier: sends,
        };
        Self(Arc::new(Mutex::new(InfraredState {
            can,
            heard: VecDeque::new(),
            sent: Vec::new(),
        })))
    }

    /// Somebody presses a button: these times and then silence.
    pub fn press(&self, times: &[u32]) {
        let mut code = infrared::Assembler::default();
        for (index, time) in times.iter().enumerate() {
            let pulse = if index % 2 == 0 { 0x0100_0000 } else { 0 };
            code.add(pulse | time);
        }
        lock(&self.0).heard.extend(code.finish(true));
    }

    /// Every code that was sent, with its carrier.
    #[must_use]
    pub fn sent(&self) -> Vec<(Vec<u32>, u32)> {
        lock(&self.0).sent.clone()
    }
}

impl infrared::Adapter for InfraredDevice {
    fn describe(&mut self) -> io::Result<IrDevice> {
        Ok(lock(&self.0).can)
    }

    fn record(&mut self, wait: Duration) -> io::Result<IrCode> {
        let heard = lock(&self.0).heard.pop_front();
        heard.ok_or_else(|| infrared::nothing_seen(wait))
    }

    fn send(&mut self, times: &[u32], carrier_hz: u32, _: &WritePermit) -> io::Result<()> {
        lock(&self.0).sent.push((times.into(), carrier_hz));
        Ok(())
    }
}

#[derive(Default)]
struct SerialState {
    max_baud: Option<u32>,
    errors: Option<ReceptionErrors>,
    greeting: Vec<u8>,
    answer: Option<(Vec<u8>, Vec<u8>)>,
    /// What a receiver gets at each speed.
    by_speed: BTreeMap<u32, (Vec<u8>, ReceptionErrors)>,
    baud: u32,
    /// Whether the port was opened without permission to write.
    only_listens: bool,
}

/// A device at the other end of a serial cable, made with a pseudoterminal. The
/// kernel interface is real; the electrical errors are not.
#[derive(Clone)]
pub struct SerialLine {
    device: Arc<File>,
    path: PathBuf,
    state: Arc<Mutex<SerialState>>,
}

impl Default for SerialLine {
    fn default() -> Self {
        Self::new()
    }
}

impl SerialLine {
    /// # Panics
    ///
    /// Panics if the system cannot create a pseudoterminal.
    #[must_use]
    pub fn new() -> Self {
        let flags = OpenptFlags::RDWR | OpenptFlags::NOCTTY | OpenptFlags::CLOEXEC;
        let device = openpt(flags).expect("a pseudoterminal is created");
        grantpt(&device).expect("it is ours");
        unlockpt(&device).expect("it is unlocked");
        let path = ptsname(&device, Vec::new()).expect("it has a name");
        Self {
            device: Arc::new(device.into()),
            path: path.into_string().expect("it is text").into(),
            state: Arc::default(),
        }
    }

    fn state(&self) -> MutexGuard<'_, SerialState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Makes the driver use this speed when a higher one is requested.
    pub fn limit_speed(&self, baud: u32) {
        self.state().max_baud = Some(baud);
    }

    /// Makes the driver count errors.
    pub fn set_errors(&self, errors: ReceptionErrors) {
        self.state().errors = Some(errors);
    }

    /// Sends something once, when the port is opened.
    pub fn greet(&self, bytes: &[u8]) {
        self.state().greeting = bytes.into();
    }

    /// Gives other bytes at a speed, again and again, instead of what is sent.
    pub fn at_speed(&self, baud: u32, bytes: Vec<u8>, errors: ReceptionErrors) {
        self.state().by_speed.insert(baud, (bytes, errors));
    }

    /// Answers a transmission.
    pub fn answer(&self, question: &[u8], answer: &[u8]) {
        self.state().answer = Some((question.into(), answer.into()));
    }

    /// Sends bytes from the device.
    ///
    /// # Panics
    ///
    /// Panics if the pseudoterminal fails.
    pub fn send(&self, bytes: &[u8]) {
        (&*self.device).write_all(bytes).expect("it accepts them");
    }

    /// Whether the port was opened without permission to write the last time.
    #[must_use]
    pub fn was_opened_to_listen(&self) -> bool {
        self.state().only_listens
    }

    /// Takes what the device already received.
    #[must_use]
    pub fn pending(&self) -> Vec<u8> {
        self.take(Duration::ZERO)
    }

    /// Waits until the device receives so many bytes.
    ///
    /// # Panics
    ///
    /// Panics if they take too long.
    #[must_use]
    pub fn received(&self, count: usize) -> Vec<u8> {
        let start = Instant::now();
        let mut all = Vec::new();
        while all.len() < count {
            assert!(start.elapsed() < Duration::from_secs(10), "{all:02x?}");
            all.extend(self.take(Duration::from_millis(20)));
        }
        all
    }

    fn take(&self, limit: Duration) -> Vec<u8> {
        if !uart::wait(&self.device, PollFlags::IN, limit).unwrap_or_default() {
            return Vec::new();
        }
        let mut buffer = vec![0; 4096];
        // It fails when nobody has the other end open.
        let received = (&*self.device).read(&mut buffer).unwrap_or_default();
        buffer.truncate(received);
        buffer
    }

    #[must_use]
    pub fn adapter(&self) -> Box<dyn uart::Adapter> {
        Box::new(SerialAdapter(self.clone()))
    }
}

struct SerialAdapter(SerialLine);

impl SerialAdapter {
    fn file(&self, settings: &UartSettings, write: bool) -> io::Result<File> {
        let line = &self.0;
        let file = OpenOptions::new()
            .read(true)
            .write(write)
            .custom_flags((OFlags::NOCTTY | OFlags::NONBLOCK).bits() as i32)
            .open(&line.path)?;
        let mut state = line.state();
        if let Some(baud) = state.max_baud {
            let baud = baud.min(settings.baud);
            uart::check(settings, &UartSettings { baud, ..*settings })?;
        }
        state.only_listens = !write;
        Ok(file)
    }

    /// Finishes what both ways to open have in common.
    fn opened(
        &self,
        settings: &UartSettings,
        port: &mut UartPort,
        receiver: Box<dyn uart::Receiver>,
    ) -> Box<dyn uart::Receiver> {
        let line = &self.0;
        port.errors_available = line.state().errors.is_some();
        line.state().baud = settings.baud;
        let greeting = std::mem::take(&mut line.state().greeting);
        line.send(&greeting);
        // This does not keep the device connected.
        Box::new(SerialReceiver {
            inner: receiver,
            state: Arc::clone(&line.state),
        })
    }
}

impl uart::Adapter for SerialAdapter {
    fn open_to_lend(&mut self, settings: &UartSettings) -> io::Result<uart::Lent> {
        uart::open_to_lend(self.file(settings, true)?, settings)
    }

    fn open_to_listen(&mut self, settings: &UartSettings) -> io::Result<uart::Started> {
        let mut started = uart::open_to_listen(self.file(settings, false)?, settings)?;
        started.receiver = self.opened(settings, &mut started.port, started.receiver);
        Ok(started)
    }

    fn open(&mut self, settings: &UartSettings) -> io::Result<uart::Opened> {
        let mut opened = uart::open(self.file(settings, true)?, settings)?;
        opened.receiver = self.opened(settings, &mut opened.port, opened.receiver);
        let line = &self.0;
        opened.transmitter = Box::new(SerialTransmitter {
            inner: opened.transmitter,
            device: Arc::downgrade(&line.device),
            state: Arc::clone(&line.state),
        });
        Ok(opened)
    }
}

struct SerialReceiver {
    inner: Box<dyn uart::Receiver>,
    state: Arc<Mutex<SerialState>>,
}

impl uart::Receiver for SerialReceiver {
    fn receive(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if state.by_speed.is_empty() {
            drop(state);
            return self.inner.receive(buffer);
        }
        let bytes = state
            .by_speed
            .get(&state.baud)
            .map(|(bytes, _)| bytes.clone());
        drop(state);
        thread::sleep(Duration::from_millis(20));
        let bytes = bytes.unwrap_or_default();
        let length = bytes.len().min(buffer.len());
        buffer[..length].copy_from_slice(&bytes[..length]);
        Ok(length)
    }

    fn errors(&mut self) -> io::Result<Option<ReceptionErrors>> {
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let here = state.by_speed.get(&state.baud).map(|(_, errors)| *errors);
        Ok(here.or(state.errors))
    }

    fn change_speed(&mut self, baud: u32) -> io::Result<()> {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if state.max_baud.is_some_and(|max| baud > max) {
            return Err(io::Error::new(io::ErrorKind::Unsupported, "too fast"));
        }
        state.baud = baud;
        self.inner.change_speed(baud)
    }
}

struct SerialTransmitter {
    inner: Box<dyn uart::Transmitter>,
    device: Weak<File>,
    state: Arc<Mutex<SerialState>>,
}

impl uart::Transmitter for SerialTransmitter {
    fn send(&mut self, data: &[u8], limit: Duration, permit: &WritePermit) -> io::Result<()> {
        self.inner.send(data, limit, permit)?;
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((question, answer)) = &state.answer
            && question == data
            && let Some(device) = self.device.upgrade()
        {
            (&*device).write_all(answer)?;
        }
        Ok(())
    }
}

/// For the tests that do not use serial ports.
struct NoSerial;

impl uart::Adapter for NoSerial {
    fn open_to_lend(&mut self, _: &UartSettings) -> io::Result<uart::Lent> {
        Err(Errno::NODEV.into())
    }

    fn open(&mut self, _: &UartSettings) -> io::Result<uart::Opened> {
        Err(Errno::NODEV.into())
    }

    fn open_to_listen(&mut self, _: &UartSettings) -> io::Result<uart::Started> {
        Err(Errno::NODEV.into())
    }
}

#[derive(Default)]
struct CanState {
    kernel: can::State,
    announced: Option<bool>,
    ignores_mode: bool,
    forced_bitrate: Option<u32>,
    adapter_clock: bool,
    frames: VecDeque<can::Received>,
    lost: u64,
    log: Vec<String>,
}

/// A CAN interface that answers like the kernel. It cannot receive anything from
/// the program that listens.
#[derive(Clone)]
pub struct CanBus(Arc<Mutex<CanState>>);

impl Default for CanBus {
    fn default() -> Self {
        Self::new()
    }
}

impl CanBus {
    /// An adapter with a listen-only mode, and a silent bus.
    #[must_use]
    pub fn new() -> Self {
        Self(Arc::new(Mutex::new(CanState {
            announced: Some(true),
            ..CanState::default()
        })))
    }

    fn state(&self) -> MutexGuard<'_, CanState> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    #[must_use]
    pub fn interface(&self) -> Arc<dyn can::Interface> {
        Arc::new(self.clone())
    }

    /// Adapters with this bus as their only CAN interface.
    #[must_use]
    pub fn adapters(&self) -> Adapters {
        let bus = self.clone();
        Adapters {
            can: Arc::new(move |_| Box::new(bus.clone())),
            ..I2cBus::new().adapters()
        }
    }

    /// What the driver says about the listen-only mode.
    pub fn announce(&self, listen_only: Option<bool>) {
        self.state().announced = listen_only;
    }

    /// Makes the driver accept the mode without applying it.
    pub fn ignore_the_mode(&self) {
        self.state().ignores_mode = true;
    }

    /// Makes the controller use this speed whatever is requested.
    pub fn force_bitrate(&self, bitrate: u32) {
        self.state().forced_bitrate = Some(bitrate);
    }

    /// What another program could do.
    pub fn leave_up_in_normal_mode(&self) {
        let mut state = self.state();
        state.kernel.up = true;
        state.kernel.listen_only = false;
    }

    pub fn use_adapter_clock(&self) {
        self.state().adapter_clock = true;
    }

    /// Puts a frame on the bus, as `candump` writes it.
    pub fn send(&self, frame: &str) {
        self.send_at(frame, 0);
    }

    /// The same, with the time of the adapter's clock.
    ///
    /// # Panics
    ///
    /// Panics if it is not a frame.
    pub fn send_at(&self, frame: &str, adapter_ns: u64) {
        let line = format!("(0.000000) can0 {frame}");
        let (_, _, frame) = parse_candump(&line).expect("it is a frame");
        self.state().frames.push_back(can::Received {
            frame,
            system_ns: can::now_ns(),
            adapter_ns: (adapter_ns != 0).then_some(adapter_ns),
        });
    }

    /// Makes the kernel discard frames.
    pub fn lose(&self, frames: u64) {
        self.state().lost += frames;
    }

    #[must_use]
    pub fn is_up(&self) -> bool {
        self.state().kernel.up
    }

    /// Requests to the kernel, in order.
    #[must_use]
    pub fn log(&self) -> Vec<String> {
        self.state().log.clone()
    }
}

impl can::Interface for CanBus {
    fn state(&self) -> io::Result<can::State> {
        let mut state = CanBus::state(self);
        state.log.push("state".into());
        Ok(can::State {
            announces_listen_only: state.announced,
            ..state.kernel
        })
    }

    fn configure(&self, bitrate: u32) -> io::Result<()> {
        let mut state = CanBus::state(self);
        state.log.push(format!("configure {bitrate}"));
        if state.kernel.up {
            return Err(Errno::BUSY.into());
        }
        state.kernel.listen_only = !state.ignores_mode;
        state.kernel.bitrate = Some(state.forced_bitrate.unwrap_or(bitrate));
        Ok(())
    }

    fn bring_up(&self) -> io::Result<()> {
        let mut state = CanBus::state(self);
        state.log.push("up".into());
        state.kernel.up = true;
        Ok(())
    }

    fn bring_down(&self) -> io::Result<()> {
        let mut state = CanBus::state(self);
        state.log.push("down".into());
        state.kernel.up = false;
        Ok(())
    }

    fn receiver(&self) -> io::Result<Box<dyn can::Receiver>> {
        CanBus::state(self).log.push("receive".into());
        Ok(Box::new(self.clone()))
    }
}

impl can::Receiver for CanBus {
    fn receive(&mut self, wait: Duration) -> io::Result<Option<can::Received>> {
        let end = Instant::now() + wait;
        loop {
            let mut state = self.state();
            if !state.kernel.up {
                return Err(Errno::NETDOWN.into());
            }
            let received = state.frames.pop_front();
            if received.is_some() || Instant::now() >= end {
                return Ok(received);
            }
            drop(state);
            thread::sleep(Duration::from_millis(1));
        }
    }

    fn lost(&mut self) -> u64 {
        std::mem::take(&mut self.state().lost)
    }

    fn time_source(&self) -> TimeSource {
        if self.state().adapter_clock {
            TimeSource::Adapter
        } else {
            TimeSource::System
        }
    }
}
