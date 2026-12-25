// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Copies of flash memories. It only sends the commands of
//! [`interpres_decoders::flash`], and none of them erases or programs.

use std::{
    fs::File,
    io::{self, Read as _, Seek as _, Write as _},
    sync::{Arc, Mutex},
    time::Duration,
};

use interpres_client::{
    ApiError, CapacitySource, ErrorCode, FlashComparison, FlashIdentity, FlashProgress,
    FlashSettings, SfdpState, SpiTransferRequest,
};
use interpres_decoders::flash::{self, Parameters, ReadCommand, Sfdp};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::{
    authorization::WritePermit,
    bridges::Bridge,
    failures,
    jobs::{Running, lock},
    operations::Recorded,
    sessions::format::hex,
    spi::{self, Adapter, Settings, ask},
    worker::Worker,
};

/// The memory must still say who it is after this many bytes, or they are not valid:
/// a clip that moved reads the same as an empty memory.
pub const BLOCK: usize = 64 * 1024;
/// Limit of each transfer.
const LIMIT: Duration = spi::LIMIT;
/// Set while a memory erases or programs.
const BUSY: u8 = 1;

type Bus = Worker<Box<dyn Adapter>>;

/// Checks the settings against the bridge. Every memory works in mode 0.
///
/// # Errors
///
/// Explains the limit of the bridge.
pub fn plan(settings: FlashSettings, bridge: &Bridge) -> Result<Settings, String> {
    let request = SpiTransferRequest {
        data: vec![flash::READ_ID],
        clock_hz: settings.clock_hz,
        signals_checked: settings.signals_checked,
        ..SpiTransferRequest::default()
    };
    spi::plan(&request, bridge)
}

/// A memory that answered.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Memory {
    pub identity: FlashIdentity,
    parameters: Parameters,
}

impl Memory {
    fn new(id: [u8; 3], sfdp: Sfdp, busy: bool) -> Self {
        let known = flash::chip(id);
        let (state, mut parameters) = match sfdp {
            Sfdp::Found(parameters) => (SfdpState::Found, parameters),
            Sfdp::Missing => (SfdpState::Missing, Parameters::default()),
            Sfdp::Damaged(_) => (SfdpState::Damaged, Parameters::default()),
        };
        let mut source = CapacitySource::Sfdp;
        if parameters.capacity.is_none() {
            parameters.capacity = known.map(|chip| chip.capacity);
            source = known.map_or(CapacitySource::Unknown, |_| CapacitySource::Datasheet);
        }
        parameters.four_byte_read |= known.is_some_and(|chip| chip.four_byte_read);
        let mut memory = Self {
            identity: FlashIdentity {
                jedec_id: id.into(),
                manufacturer: flash::manufacturer(id[0]).unwrap_or_default().into(),
                name: known.map(|chip| chip.name).unwrap_or_default().into(),
                capacity: parameters.capacity.unwrap_or_default(),
                capacity_source: source,
                sfdp: state,
                read_command: 0,
                busy,
            },
            parameters,
        };
        if let Some(capacity) = parameters.capacity {
            let command = memory.read_command(capacity);
            memory.identity.read_command = command.map(ReadCommand::code).unwrap_or_default();
        }
        memory
    }

    fn read_command(&self, capacity: u64) -> Option<ReadCommand> {
        let Parameters {
            addressing,
            four_byte_read,
            ..
        } = self.parameters;
        ReadCommand::choose(capacity, addressing, four_byte_read)
    }

    /// Decides what to copy. `declared` is the capacity that the user gave, or 0.
    ///
    /// # Errors
    ///
    /// Fails if the capacity or the command is not known, or something else uses it.
    pub fn target(&self, declared: u64) -> Result<Target, ApiError> {
        let FlashIdentity {
            capacity: own,
            capacity_source,
            busy,
            ..
        } = self.identity;
        if busy {
            return Err(ApiError::new(
                ErrorCode::Busy,
                "The memory is erasing or programming, so another chip is using it",
                "Hold the processor of the board in reset, or power it off, and try again.",
            ));
        }
        let (capacity, source) = match (own, declared) {
            (0, 0) => {
                return Err(ApiError::new(
                    ErrorCode::Unsupported,
                    "The capacity of this memory is not known",
                    "Look for it in its datasheet and give it with `--capacity`, such as \
                     `--capacity 8M`.",
                ));
            }
            (0, declared) => (declared, CapacitySource::User),
            (own, 0) => (own, capacity_source),
            (own, declared) if own == declared => (own, capacity_source),
            (own, declared) => {
                return Err(ApiError::new(
                    ErrorCode::Unsupported,
                    format!("This memory has {own} bytes, and {declared} were declared"),
                    "Repeat it without `--capacity`.",
                ));
            }
        };
        let command = self.read_command(capacity).ok_or_else(|| {
            ApiError::new(
                ErrorCode::Unsupported,
                "This memory has more than 16 MB and does not say how to read all of it",
                "Interpres does not change the mode of a memory. Send its datasheet to the \
                 project, to add it.",
            )
        })?;
        Ok(Target {
            id: self.identity.jedec_id.clone(),
            capacity,
            source,
            command,
        })
    }
}

impl Recorded for Memory {
    fn read(&self) -> &[u8] {
        &self.identity.jedec_id
    }

    fn details(&self) -> Value {
        let FlashIdentity {
            manufacturer,
            name,
            capacity,
            capacity_source,
            sfdp,
            busy,
            ..
        } = &self.identity;
        json!({
            "manufacturer": manufacturer,
            "name": name,
            "capacity": capacity,
            "capacity_source": capacity_source,
            "sfdp": sfdp,
            "busy": busy,
        })
    }
}

fn silent() -> ApiError {
    ApiError::new(
        ErrorCode::NoResponse,
        "No response observed: the data line did not change",
        "Check the clip, its orientation, the power of the memory and that CS, CLK, MOSI and \
         MISO are not swapped.",
    )
}

/// Asks a memory who it is.
///
/// # Errors
///
/// Passes on the kernel's error, or says that nothing answered.
pub fn identify(
    adapter: &mut dyn Adapter,
    settings: &Settings,
    permit: &WritePermit,
) -> io::Result<Memory> {
    let mut read = |command: &[u8], length| ask(adapter, settings, command, length, permit);
    let id = read(&[flash::READ_ID], 3)?;
    if flash::is_silence(&id) {
        return Err(io::Error::other(silent()));
    }
    let id = [id[0], id[1], id[2]];
    let sfdp = flash::sfdp(|address, length| read(&flash::sfdp_command(address), length))?;
    let status = read(&[flash::READ_STATUS], 1)?;
    Ok(Memory::new(id, sfdp, status[0] & BUSY != 0))
}

/// What will be copied, and how.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Target {
    id: Vec<u8>,
    pub capacity: u64,
    pub source: CapacitySource,
    pub command: ReadCommand,
}

/// Why a copy ended early.
#[derive(Debug)]
pub enum End {
    Stopped,
    Failed(ApiError),
}

/// The file, and what is known about it.
struct Store {
    file: File,
    hash: Sha256,
    valid: u64,
    different: u64,
    first_difference: u64,
}

impl Store {
    fn append(&mut self, data: &[u8]) -> io::Result<()> {
        if let Err(error) = self.file.write_all(data) {
            // Only whole blocks stay, so the hash is the one of the file.
            self.file.set_len(self.valid)?;
            return Err(error);
        }
        self.hash.update(data);
        self.valid += data.len() as u64;
        Ok(())
    }

    fn compare(&mut self, start: u64, data: &[u8]) -> io::Result<()> {
        let mut stored = vec![0; data.len()];
        self.file.read_exact(&mut stored)?;
        let different = |(_, (one, other)): &(u64, (&u8, &u8))| one != other;
        for (address, _) in (start..).zip(stored.iter().zip(data)).filter(different) {
            if self.different == 0 {
                self.first_difference = address;
            }
            self.different += 1;
        }
        Ok(())
    }
}

/// Uses the disk without stopping the rest of the daemon.
async fn on_disk<T: Send + 'static>(
    bus: &str,
    store: &Arc<Mutex<Store>>,
    action: impl FnOnce(&mut Store) -> io::Result<T> + Send + 'static,
) -> Result<T, End> {
    let store = Arc::clone(store);
    let result = tokio::task::spawn_blocking(move || action(&mut lock(&store))).await;
    result.map_err(io::Error::other).flatten().map_err(|error| {
        let mut failure = ApiError::new(
            ErrorCode::NotRecorded,
            format!("The copy could not be stored: {error}"),
            "Check the disk space and the sessions directory.",
        )
        .on_bus(bus);
        failure.errno = error.raw_os_error();
        End::Failed(failure)
    })
}

/// A copy that ended, well or not.
#[derive(Debug)]
pub struct Copied {
    pub valid: u64,
    pub sha256: String,
    pub comparison: FlashComparison,
    pub first_difference: u64,
    pub different: u64,
    pub end: Option<End>,
}

impl Copied {
    #[must_use]
    pub fn details(&self, capacity: u64) -> Value {
        json!({
            "complete": self.valid == capacity,
            "valid_bytes": self.valid,
            "sha256": self.sha256,
            "comparison": self.comparison,
            "first_difference": (self.different > 0).then_some(self.first_difference),
            "different_bytes": self.different,
            "stopped": matches!(self.end, Some(End::Stopped)),
        })
    }
}

/// Reads a memory to a file.
pub struct Copier<'a> {
    pub bus: &'a str,
    pub bridge: &'static Bridge,
    pub worker: &'a Bus,
    pub settings: Settings,
    pub target: &'a Target,
    pub permit: Arc<WritePermit>,
    pub running: &'a Running<FlashProgress>,
}

impl Copier<'_> {
    /// Reads everything once, or twice to compare. What is valid stays in the file.
    pub async fn run(&self, file: File, once: bool) -> Copied {
        let store = Arc::new(Mutex::new(Store {
            file,
            hash: Sha256::new(),
            valid: 0,
            different: 0,
            first_difference: 0,
        }));
        self.running.progress().capacity = self.target.capacity;
        let mut comparison = FlashComparison::NotDone;
        let mut end = self.pass(&store, false).await.err();
        // Whatever the end, what is valid must reach the disk.
        let synced = on_disk(self.bus, &store, |store| {
            store.file.sync_all()?;
            store.file.rewind()
        });
        if let Err(error) = synced.await {
            end.get_or_insert(error);
        }
        if end.is_none() && !once {
            end = self.pass(&store, true).await.err();
            let different = lock(&store).different > 0;
            if different {
                comparison = FlashComparison::Different;
            } else if end.is_none() {
                comparison = FlashComparison::Identical;
            }
        }
        let store = lock(&store);
        Copied {
            valid: store.valid,
            sha256: hex(&store.hash.clone().finalize()),
            comparison,
            first_difference: store.first_difference,
            different: store.different,
            end,
        }
    }

    async fn pass(&self, store: &Arc<Mutex<Store>>, compare: bool) -> Result<(), End> {
        let mut start = 0;
        while start < self.target.capacity {
            let data = self.block(start, compare).await?;
            let length = data.len() as u64;
            on_disk(self.bus, store, move |store| {
                if compare {
                    store.compare(start, &data)
                } else {
                    store.append(&data)
                }
            })
            .await?;
            start += length;
        }
        Ok(())
    }

    /// Reads a block that the memory confirmed.
    async fn block(&self, start: u64, compare: bool) -> Result<Vec<u8>, End> {
        let length = (self.target.capacity - start).min(BLOCK as u64) as usize;
        let mut data = Vec::with_capacity(length);
        while data.len() < length {
            if self.running.is_stopped() {
                return Err(End::Stopped);
            }
            let address = start + data.len() as u64;
            let address = u32::try_from(address).map_err(|_| {
                let message = "The address does not fit in 4 bytes";
                End::Failed(failures::unsupported(self.bus, message))
            })?;
            let command = self.target.command.frame(address);
            let limit = self.bridge.spi.as_ref().map_or(0, |spi| spi.max_transfer);
            let room = limit.saturating_sub(command.len()).max(1);
            let part = room.min(length - data.len());
            data.extend(self.ask(command, part).await?);
            let mut progress = self.running.progress();
            let done = start + data.len() as u64;
            if compare {
                progress.compared = done;
            } else {
                progress.read = done;
            }
        }
        let id = self.ask(vec![flash::READ_ID], 3).await?;
        if id != self.target.id {
            let error = ApiError::new(
                ErrorCode::NoResponse,
                format!(
                    "The memory stopped identifying itself after 0x{start:x}: {} arrived instead \
                     of {}",
                    hex(&id),
                    hex(&self.target.id)
                ),
                "Check the clip and the power, and copy it again.",
            );
            return Err(End::Failed(error.on_bus(self.bus)));
        }
        Ok(data)
    }

    async fn ask(&self, command: Vec<u8>, length: usize) -> Result<Vec<u8>, End> {
        let (settings, permit) = (self.settings, Arc::clone(&self.permit));
        let transfer = move |adapter: &mut Box<dyn Adapter>| {
            ask(&mut **adapter, &settings, &command, length, &permit)
        };
        let result = self.worker.run(LIMIT, transfer).await;
        result.map_err(|failure| {
            End::Failed(failures::explain(self.bus, self.bridge, LIMIT, &failure))
        })
    }
}
