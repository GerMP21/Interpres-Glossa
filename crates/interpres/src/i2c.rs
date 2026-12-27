// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! I2C scan and reads.

use std::{
    ffi::c_ulong,
    io,
    os::fd::{AsRawFd, OwnedFd},
    time::{Duration, Instant},
};

use i2cdev::{
    core::{I2CDevice, I2CMessage, I2CTransfer},
    linux::{LinuxI2CDevice, LinuxI2CMessage},
};
use interpres_client::{
    I2cData, I2cMethod, I2cProbeFailure, I2cReadRequest, I2cScan, I2cTransferRequest,
};
use rustix::{io::Errno, ioctl};
use serde_json::{Value, json};

use crate::{authorization::WritePermit, bridges::Bridge, devices::Node, operations::Recorded};

/// 7-bit addresses that the specification does not reserve.
pub const ADDRESSES: std::ops::RangeInclusive<u8> = 0x08..=0x77;

/// Limit of a read. The MCP2221 driver itself waits up to 4 s for its bridge.
pub const READ_LIMIT: Duration = Duration::from_secs(10);
/// Limit of a write, for the same reason.
pub const WRITE_LIMIT: Duration = READ_LIMIT;
/// Limit of a scan. It stops probing earlier, after [`SCAN_BUDGET`].
pub const SCAN_LIMIT: Duration = Duration::from_secs(30);
const SCAN_BUDGET: Duration = Duration::from_secs(20);
/// A scan ends after this many failures in a row: the bus does not work.
const MAX_FAILURES: u32 = 3;

/// Longest block of the SMBus protocol.
const SMBUS_BLOCK: u32 = 32;

/// What an adapter's driver declares, as the bits of `I2C_FUNCS`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Functions(pub c_ulong);

impl Functions {
    pub const RAW: c_ulong = 0x0000_0001;
    pub const QUICK: c_ulong = 0x0001_0000;
    pub const READ_BYTE: c_ulong = 0x0002_0000;
    pub const READ_BLOCK: c_ulong = 0x0400_0000;
    pub const WRITE_BLOCK: c_ulong = 0x0800_0000;

    fn has(self, function: c_ulong) -> bool {
        self.0 & function != 0
    }
}

/// How to find out whether a device answers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Probe {
    /// Sends the address and nothing else.
    QuickWrite,
    /// Reads one byte.
    ReadByte,
}

/// An I2C adapter.
pub trait Adapter: Send {
    /// What the driver can do.
    ///
    /// # Errors
    ///
    /// Passes on the kernel's error.
    fn functions(&mut self) -> io::Result<Functions>;

    /// Checks whether a device answers.
    ///
    /// # Errors
    ///
    /// Passes on the kernel's error, which also says that nobody answered.
    fn probe(&mut self, address: u8, probe: Probe) -> io::Result<()>;

    /// Sends `register`, if it is not empty, and fills `data` in one transfer.
    ///
    /// # Errors
    ///
    /// Passes on the kernel's error.
    fn read(&mut self, address: u8, register: &[u8], data: &mut [u8]) -> io::Result<()>;

    /// Reads a block with the SMBus protocol, for adapters without raw transfers.
    ///
    /// # Errors
    ///
    /// Passes on the kernel's error.
    fn read_block(&mut self, address: u8, register: u8, length: u8) -> io::Result<Vec<u8>>;

    /// Sends `written` and then, if `data` is not empty, fills it in the same
    /// transfer.
    ///
    /// # Errors
    ///
    /// Passes on the kernel's error.
    fn write(
        &mut self,
        address: u8,
        written: &[u8],
        data: &mut [u8],
        permit: &WritePermit,
    ) -> io::Result<()>;

    /// Writes a block with the SMBus protocol, for adapters without raw transfers.
    ///
    /// # Errors
    ///
    /// Passes on the kernel's error.
    fn write_block(
        &mut self,
        address: u8,
        register: u8,
        written: &[u8],
        permit: &WritePermit,
    ) -> io::Result<()>;
}

/// An adapter of this computer, already checked to belong to a bridge.
///
/// It opens the node for every operation. The kernel cannot finish removing an
/// unplugged adapter while somebody keeps its node open.
pub struct KernelAdapter(Node);

impl KernelAdapter {
    #[must_use]
    pub fn new(node: &Node) -> Self {
        Self(node.clone())
    }

    fn open(&self) -> io::Result<OwnedFd> {
        self.0.open().map(OwnedFd::from).map_err(|error| {
            // The kernel says `ENXIO` for a node without a device. During a
            // transfer the same error means that nobody answered.
            match Errno::from_io_error(&error) {
                Some(Errno::NXIO) => Errno::NODEV.into(),
                _ => error,
            }
        })
    }

    fn transfer(&self, address: u8, written: &[u8], data: &mut [u8]) -> io::Result<()> {
        let mut device = self.device(address)?;
        let mut messages = Vec::with_capacity(2);
        if !written.is_empty() {
            messages.push(LinuxI2CMessage::write(written));
        }
        if !data.is_empty() {
            messages.push(LinuxI2CMessage::read(data));
        }
        let expected = messages.len();
        let done = device.transfer(&mut messages)?;
        if done as usize != expected {
            return Err(short(done as usize, expected, "messages"));
        }
        Ok(())
    }

    /// Fails with `EBUSY` if a kernel driver is using the address.
    fn device(&self, address: u8) -> io::Result<LinuxI2CDevice> {
        let checked = self.open()?;
        // The library only accepts paths. This one leads to the node that was
        // just checked, even if its name now belongs to another device.
        let path = format!("/proc/self/fd/{}", checked.as_raw_fd());
        Ok(LinuxI2CDevice::new(path, address.into())?)
    }
}

impl Adapter for KernelAdapter {
    fn functions(&mut self) -> io::Result<Functions> {
        const I2C_FUNCS: ioctl::Opcode = 0x0705;
        let node = self.open()?;
        // SAFETY: `I2C_FUNCS` writes one `unsigned long`, and the node was checked
        // to be an I2C adapter.
        let functions = unsafe {
            let request = ioctl::Getter::<I2C_FUNCS, c_ulong>::new();
            ioctl::ioctl(&node, request)
        }?;
        Ok(Functions(functions))
    }

    fn probe(&mut self, address: u8, probe: Probe) -> io::Result<()> {
        let mut device = self.device(address)?;
        match probe {
            Probe::QuickWrite => device.smbus_write_quick(false)?,
            Probe::ReadByte => {
                device.smbus_read_byte()?;
            }
        }
        Ok(())
    }

    fn read(&mut self, address: u8, register: &[u8], data: &mut [u8]) -> io::Result<()> {
        self.transfer(address, register, data)
    }

    fn read_block(&mut self, address: u8, register: u8, length: u8) -> io::Result<Vec<u8>> {
        let mut device = self.device(address)?;
        Ok(device.smbus_read_i2c_block_data(register, length)?)
    }

    fn write(
        &mut self,
        address: u8,
        written: &[u8],
        data: &mut [u8],
        _permit: &WritePermit,
    ) -> io::Result<()> {
        self.transfer(address, written, data)
    }

    fn write_block(
        &mut self,
        address: u8,
        register: u8,
        written: &[u8],
        _permit: &WritePermit,
    ) -> io::Result<()> {
        let mut device = self.device(address)?;
        Ok(device.smbus_write_i2c_block_data(register, written)?)
    }
}

fn short(received: usize, expected: usize, unit: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::UnexpectedEof,
        format!("only {received} of {expected} {unit} were completed"),
    )
}

/// Chooses how to probe an address, as `i2cdetect` does. Memories usually live in
/// the two ranges that are read, because some take a quick write as a real one.
fn choose_probe(functions: Functions, address: u8) -> Option<Probe> {
    let read = functions
        .has(Functions::READ_BYTE)
        .then_some(Probe::ReadByte);
    let quick = functions.has(Functions::QUICK).then_some(Probe::QuickWrite);
    match address {
        0x30..=0x37 | 0x50..=0x5f => read.or(quick),
        _ => quick.or(read),
    }
}

/// Looks for devices at every address.
///
/// # Errors
///
/// Fails if the bus does not work at all or the bridge is disconnected.
pub fn scan(adapter: &mut dyn Adapter, bridge: &Bridge) -> io::Result<I2cScan> {
    let functions = adapter.functions()?;
    let started = Instant::now();
    let mut scan = I2cScan::default();
    let mut absent = 0;
    let mut failures_in_a_row = 0;
    let mut first_failure = None;
    for address in ADDRESSES {
        if failures_in_a_row == MAX_FAILURES || started.elapsed() > SCAN_BUDGET {
            scan.untested.push(address);
            continue;
        }
        let probe = choose_probe(functions, address).ok_or(Errno::OPNOTSUPP)?;
        if probe == Probe::ReadByte {
            scan.probed_by_reading.push(address);
        }
        let Err(error) = adapter.probe(address, probe) else {
            scan.present.push(address);
            failures_in_a_row = 0;
            continue;
        };
        let errno = Errno::from_io_error(&error);
        match errno {
            Some(Errno::NODEV) => return Err(error),
            Some(Errno::BUSY) => scan.used_by_kernel.push(address),
            _ if errno.is_some() && errno == bridge.no_answer => absent += 1,
            _ => {
                scan.failed.push(I2cProbeFailure {
                    address,
                    errno: error.raw_os_error().unwrap_or_default(),
                    message: error.to_string(),
                });
                first_failure.get_or_insert(error);
                failures_in_a_row += 1;
                continue;
            }
        }
        failures_in_a_row = 0;
    }
    let answers = scan.present.len() + scan.used_by_kernel.len();
    if let Some(error) = first_failure
        && answers + absent == 0
    {
        return Err(error);
    }
    scan.notes.push(
        "Scanning sends traffic to every address, and can change the state of some devices.".into(),
    );
    if answers == 0 && bridge.no_answer_is_ambiguous {
        scan.notes.push(
            "No response observed. This bridge reports silence and a stuck bus the same way, so \
             there may be no devices or the bus may be stuck."
                .into(),
        );
    }
    if !scan.untested.is_empty() {
        scan.notes
            .push("The scan is incomplete: some addresses were not tested.".into());
    }
    Ok(scan)
}

fn check_address(address: u8) -> Result<(), String> {
    if ADDRESSES.contains(&address) {
        return Ok(());
    }
    Err(format!(
        "0x{address:02x} is not a usable address: they go from 0x08 to 0x77"
    ))
}

/// Whether memories usually have this address. It does not prove that it is one.
#[must_use]
pub fn may_be_memory(address: u8) -> bool {
    (0x50..=0x57).contains(&address)
}

/// What a transfer writes and how many bytes it reads.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Transfer {
    pub address: u8,
    pub written: Vec<u8>,
    pub read_length: usize,
}

/// Checks a transfer against what the bridge can do, before touching the bus. `clock_hz`
/// is the clock of the bus now, if it is known.
///
/// # Errors
///
/// Explains what is wrong with the request.
pub fn plan(
    request: &I2cTransferRequest,
    bridge: &Bridge,
    clock_hz: Option<u32>,
) -> Result<Transfer, String> {
    let limits = bridge.i2c.as_ref().ok_or("The bridge has no I2C")?;
    check_address(request.address)?;
    if request.clock_hz != 0 {
        limits.check_clock(request.clock_hz, clock_hz)?;
    }
    let kinds: Vec<_> = request
        .messages
        .iter()
        .map(|message| (!message.data.is_empty(), message.read_length > 0))
        .collect();
    let (written, read_length) = match kinds[..] {
        [(true, false)] => (request.messages[0].data.clone(), 0),
        [(false, true)] => (Vec::new(), request.messages[0].read_length),
        [(true, false), (false, true)] => (
            request.messages[0].data.clone(),
            request.messages[1].read_length,
        ),
        _ => {
            return Err(
                "The bridge accepts a write, a read, or a write followed by a read, \
                 and none can be empty"
                    .into(),
            );
        }
    };
    let read_length = usize::try_from(read_length).unwrap_or(usize::MAX);
    limits.check_transfer(written.len(), read_length)?;
    Ok(Transfer {
        address: request.address,
        written,
        read_length,
    })
}

/// Reads without choosing a register.
///
/// # Errors
///
/// Passes on the kernel's error.
pub fn receive(adapter: &mut dyn Adapter, transfer: &Transfer) -> io::Result<I2cData> {
    if !adapter.functions()?.has(Functions::RAW) {
        return Err(Errno::OPNOTSUPP.into());
    }
    let mut data = vec![0; transfer.read_length];
    adapter.read(transfer.address, &[], &mut data)?;
    Ok(I2cData {
        data,
        method: I2cMethod::Raw,
    })
}

/// Writes, and then reads if the transfer asks for it. It is sent only once.
///
/// # Errors
///
/// Passes on the kernel's error.
pub fn send(
    adapter: &mut dyn Adapter,
    transfer: &Transfer,
    permit: &WritePermit,
) -> io::Result<I2cData> {
    let functions = adapter.functions()?;
    let Transfer {
        address,
        written,
        read_length,
    } = transfer;
    if functions.has(Functions::RAW) {
        let mut data = vec![0; *read_length];
        adapter.write(*address, written, &mut data, permit)?;
        return Ok(I2cData {
            data,
            method: I2cMethod::Raw,
        });
    }
    match written.as_slice() {
        [register, block @ ..]
            if functions.has(Functions::WRITE_BLOCK)
                && *read_length == 0
                && (1..=SMBUS_BLOCK as usize).contains(&block.len()) =>
        {
            adapter.write_block(*address, *register, block, permit)?;
        }
        _ => return Err(Errno::OPNOTSUPP.into()),
    }
    Ok(I2cData {
        data: Vec::new(),
        method: I2cMethod::Smbus,
    })
}

/// Checks a read against what the bridge can do, before touching the bus.
///
/// # Errors
///
/// Explains what is wrong with the request.
pub fn check(
    request: &I2cReadRequest,
    bridge: &Bridge,
    clock_hz: Option<u32>,
) -> Result<(), String> {
    let limits = bridge.i2c.as_ref().ok_or("The bridge has no I2C")?;
    check_address(request.address)?;
    match request.register_bytes {
        0 if request.register == 0 => {}
        1 if request.register <= 0xff => {}
        2 => {}
        _ => {
            return Err(format!(
                "Register 0x{:x} does not fit in {} bytes",
                request.register, request.register_bytes
            ));
        }
    }
    if request.clock_hz != 0 {
        limits.check_clock(request.clock_hz, clock_hz)?;
    }
    if request.length == 0 {
        return Err("At least one byte must be read".into());
    }
    let length = usize::try_from(request.length).unwrap_or(usize::MAX);
    limits.check_transfer(request.register_bytes.into(), length)
}

/// The bytes that select a register, the highest first.
#[must_use]
pub fn register(request: &I2cReadRequest) -> Vec<u8> {
    let bytes = request.register.to_be_bytes();
    bytes[2 - usize::from(request.register_bytes.min(2))..].to_vec()
}

/// Reads exactly the requested bytes.
///
/// # Errors
///
/// Passes on the kernel's error. Receiving fewer bytes is also an error.
pub fn read(adapter: &mut dyn Adapter, request: &I2cReadRequest) -> io::Result<I2cData> {
    let functions = adapter.functions()?;
    let register = register(request);
    let length = request.length as usize;
    if functions.has(Functions::RAW) {
        let mut data = vec![0; length];
        adapter.read(request.address, &register, &mut data)?;
        return Ok(I2cData {
            data,
            method: I2cMethod::Raw,
        });
    }
    let (&[register], true, true) = (
        register.as_slice(),
        request.length <= SMBUS_BLOCK,
        functions.has(Functions::READ_BLOCK),
    ) else {
        return Err(Errno::OPNOTSUPP.into());
    };
    let block = u8::try_from(request.length).map_err(io::Error::other)?;
    let data = adapter.read_block(request.address, register, block)?;
    if data.len() != length {
        return Err(short(data.len(), length, "bytes"));
    }
    Ok(I2cData {
        data,
        method: I2cMethod::Smbus,
    })
}

impl Recorded for I2cScan {
    fn details(&self) -> Value {
        json!(self)
    }
}

impl Recorded for I2cData {
    fn read(&self) -> &[u8] {
        &self.data
    }

    fn details(&self) -> Value {
        json!({ "method": self.method })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{bridges, sim::I2cBus};

    fn mcp2221() -> &'static Bridge {
        bridges::find(0x04d8, 0x00dd).expect("it is in the table")
    }

    fn cp2112() -> &'static Bridge {
        bridges::find(0x10c4, 0xea90).expect("it is in the table")
    }

    fn request(length: u32) -> I2cReadRequest {
        I2cReadRequest {
            address: 0x76,
            register: 0xd0,
            register_bytes: 1,
            length,
            clock_hz: 0,
        }
    }

    #[test]
    fn a_scan_finds_the_sensor_and_says_how() {
        let bus = I2cBus::new();
        bus.add(0x76, &[(0xd0, &[0x60])]);
        let scan = scan(&mut *bus.adapter(mcp2221()), mcp2221()).expect("it works");
        assert_eq!(scan.present, [0x76]);
        assert_eq!((scan.failed.len(), scan.untested.len()), (0, 0));
        let read: Vec<u8> = (0x30..=0x37).chain(0x50..=0x5f).collect();
        assert_eq!(scan.probed_by_reading, read);
        assert!(scan.notes[0].contains("traffic"));
        assert_eq!(bus.log().len(), ADDRESSES.count());
    }

    #[test]
    fn a_bridge_without_quick_write_reads_every_address() {
        let bus = I2cBus::new();
        bus.set_functions(Functions::RAW | Functions::READ_BYTE);
        let scan = scan(&mut *bus.adapter(cp2112()), cp2112()).expect("it works");
        assert_eq!(scan.probed_by_reading.len(), ADDRESSES.count());
    }

    #[test]
    fn a_bus_that_does_not_work_is_an_error_and_not_an_empty_list() {
        let bus = I2cBus::new();
        bus.fail_with(Some(Errno::IO));
        let error = scan(&mut *bus.adapter(mcp2221()), mcp2221()).expect_err("it fails");
        assert_eq!(Errno::from_io_error(&error), Some(Errno::IO));
        // It gives up instead of insisting 112 times.
        assert_eq!(bus.log().len(), MAX_FAILURES as usize);
    }

    #[test]
    fn an_empty_scan_is_inconclusive_only_on_a_cp2112() {
        let bus = I2cBus::new();
        let on = |bridge| scan(&mut *bus.adapter(bridge), bridge).expect("it works");
        assert!(on(cp2112()).notes[1].contains("may be stuck"));
        assert_eq!(on(mcp2221()).notes.len(), 1);
    }

    #[test]
    fn an_address_used_by_the_kernel_is_not_a_failure() {
        let bus = I2cBus::new();
        bus.set_used_by_kernel(0x50);
        let scan = scan(&mut *bus.adapter(mcp2221()), mcp2221()).expect("it works");
        assert_eq!(scan.used_by_kernel, [0x50]);
        assert!(scan.present.is_empty());
    }

    #[test]
    fn a_bridge_disconnected_during_a_scan_ends_it() {
        let bus = I2cBus::new();
        bus.fail_with(Some(Errno::NODEV));
        assert!(scan(&mut *bus.adapter(mcp2221()), mcp2221()).is_err());
        assert_eq!(bus.log().len(), 1);
    }

    #[test]
    fn the_method_follows_what_the_adapter_declares() {
        let bus = I2cBus::new();
        bus.add(0x76, &[(0xd0, &[0x60, 0x58])]);
        let mut adapter = bus.adapter(mcp2221());
        let raw = read(&mut *adapter, &request(2)).expect("it reads");
        assert_eq!((raw.data, raw.method), (vec![0x60, 0x58], I2cMethod::Raw));

        bus.set_functions(Functions::READ_BLOCK);
        let smbus = read(&mut *adapter, &request(2)).expect("it reads");
        assert_eq!(smbus.data, [0x60, 0x58]);
        assert_eq!(smbus.method, I2cMethod::Smbus);

        // Never split to make it fit.
        let error = read(&mut *adapter, &request(33)).expect_err("too long");
        assert_eq!(Errno::from_io_error(&error), Some(Errno::OPNOTSUPP));
        bus.truncate_blocks(1);
        let error = read(&mut *adapter, &request(2)).expect_err("it is short");
        assert!(error.to_string().contains("only 1 of 2 bytes"), "{error}");
    }

    #[test]
    fn a_write_uses_what_the_adapter_declares() {
        let bus = I2cBus::new();
        bus.add(0x76, &[]);
        let permit = WritePermit::for_tests("x/i2c", "session");
        let mut adapter = bus.adapter(mcp2221());
        let mut transfer = Transfer {
            address: 0x76,
            written: vec![0xf4, 0x27, 0x28],
            read_length: 0,
        };
        let raw = send(&mut *adapter, &transfer, &permit).expect("it writes");
        assert_eq!(raw.method, I2cMethod::Raw);
        bus.set_functions(Functions::WRITE_BLOCK);
        let smbus = send(&mut *adapter, &transfer, &permit).expect("it writes");
        assert_eq!(smbus.method, I2cMethod::Smbus);
        assert_eq!(
            bus.log(),
            ["write 76 [f4, 27, 28] 0", "write_block 76 f4 [27, 28]"]
        );

        // SMBus blocks have 32 bytes, and nothing is split to make it fit.
        transfer.written = vec![0; 34];
        assert!(send(&mut *adapter, &transfer, &permit).is_err());
        assert_eq!(bus.log().len(), 2);
    }

    #[test]
    fn a_wide_register_is_sent_with_its_high_byte_first() {
        let mut request = request(1);
        request.register = 0x0102;
        request.register_bytes = 2;
        assert_eq!(register(&request), [1, 2]);
        request.register_bytes = 0;
        assert!(register(&request).is_empty());
    }

    #[test]
    fn impossible_requests_are_explained() {
        let error = |change: fn(&mut I2cReadRequest), bridge| {
            let mut request = request(2);
            change(&mut request);
            check(&request, bridge, Some(400_000)).expect_err("it is not possible")
        };
        assert!(error(|r| r.length = 600, cp2112()).contains("512"));
        assert!(error(|r| r.length = 8193, mcp2221()).contains("8192"));
        assert!(error(|r| r.length = 0, mcp2221()).contains("one byte"));
        assert!(error(|r| r.address = 0x03, mcp2221()).contains("0x03"));
        assert!(error(|r| r.register = 0x100, mcp2221()).contains("does not fit"));
        assert!(error(|r| r.clock_hz = 100_000, mcp2221()).contains("400 kHz"));
        assert_eq!(check(&request(512), cp2112(), Some(100_000)), Ok(()));
    }
}
