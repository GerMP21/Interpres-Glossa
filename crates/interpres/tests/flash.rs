// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Copies of flash memories, through the API and down to the files.

mod common;

use std::{path::PathBuf, time::Duration};

use common::{client, serve_with_polkit};
use interpres::sim::{Accident, Flash, SpiBus};
use interpres_client::{
    ApiError, CapacitySource, Client, ErrorCode, FlashComparison, FlashDump, FlashDumpRequest,
    FlashSettings, SfdpState, SpiTransferRequest,
};
use interpres_testing::{Answer, Bus, Polkit, Sysfs};
use rustix::io::Errno;
use serde_json::Value;
use sha2::{Digest, Sha256};
use tokio::sync::mpsc::Sender;

const BUS: &str = "simulated-0001/spi";
const KIB: usize = 1024;

struct Setup {
    bus: Bus,
    spi: SpiBus,
    polkit: Polkit,
    sysfs: Sysfs,
    _service: Sender<()>,
}

/// Bytes that are different in each part, so a wrong address is noticed.
fn content(size: usize) -> Vec<u8> {
    (0..size)
        .map(|at| (at ^ at >> 8 ^ at >> 16) as u8)
        .collect()
}

/// A memory that says its capacity.
fn memory(size: usize) -> Flash {
    Flash {
        identity: [0xef, 0x40, 0x13],
        memory: content(size),
        parameters: Flash::parameters(size.try_into().expect("it is small"), size > 16 << 20),
        ..Flash::default()
    }
}

async fn setup(spi: SpiBus) -> Setup {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_spi("1-5", Some("0001"), 0, 1);
    let (service, polkit) = serve_with_polkit(&bus, &sysfs, "", spi.adapters()).await;
    Setup {
        bus,
        spi,
        polkit,
        sysfs,
        _service: service,
    }
}

impl Setup {
    async fn ready(&self) -> Client {
        let client = client(&self.bus).await;
        client.acquire(BUS).await.expect("it is free");
        client.declare_voltage(BUS, 3300).await.expect("valid");
        client
    }

    async fn dump(&self) -> Result<FlashDump, ApiError> {
        let client = self.ready().await;
        client.flash_dump(BUS, &FlashDumpRequest::default()).await
    }

    fn path(&self, dump: &FlashDump) -> PathBuf {
        let sessions = self.bus.directory().join("sessions");
        sessions.join(&dump.session).join(&dump.file)
    }

    /// The bytes of a copy, whose hash and size must be the ones that were said.
    fn file(&self, dump: &FlashDump) -> Vec<u8> {
        let file = std::fs::read(self.path(dump)).expect("it exists");
        assert_eq!(file.len() as u64, dump.valid_bytes);
        let hash = interpres::sessions::format::hex(&Sha256::digest(&file));
        assert_eq!(hash, dump.sha256);
        file
    }

    /// The last record of the session of a copy.
    fn record(&self, dump: &FlashDump) -> Value {
        let path = self.path(dump).with_file_name("transacciones.jsonl");
        let text = std::fs::read_to_string(path).expect("it exists");
        serde_json::from_str(text.lines().last().expect("a line")).expect("it is JSON")
    }
}

#[tokio::test]
async fn a_known_memory_is_copied_and_compared() {
    let setup = setup(SpiBus::memory(memory(200 * KIB))).await;
    let dump = setup.dump().await.expect("it works");
    assert!(dump.is_verified());
    assert_eq!(dump.capacity_source, CapacitySource::Sfdp);
    assert!(setup.file(&dump) == content(200 * KIB));
    // One confirmation for everything, and one record for all the transfers.
    assert_eq!(setup.polkit.confirmations().len(), 1);
    let record = setup.record(&dump);
    assert_eq!(record["operation"], "flash.dump");
    assert_eq!(record["voltage_mv"], 3300);
    assert_eq!(record["parameters"]["file"], "memoria-1.bin");
    assert_eq!(record["details"]["complete"], true);
    assert_eq!(record["details"]["comparison"], "identical");
    assert_eq!(record["details"]["sha256"], dump.sha256);
    // Only commands that read were sent.
    for entry in setup.spi.log() {
        let command = entry.split(['[', ',', ']']).nth(1).expect("a command");
        assert!(["9f", "5a", "05", "03"].contains(&command), "{entry}");
    }
}

#[tokio::test]
async fn a_memory_of_more_than_16_mb_is_read_whole() {
    let size = (16 << 20) + 70 * KIB;
    let setup = setup(SpiBus::memory(memory(size))).await;
    let client = setup.ready().await;
    let request = FlashDumpRequest {
        once: true,
        ..FlashDumpRequest::default()
    };
    let dump = client.flash_dump(BUS, &request).await.expect("it works");
    assert_eq!(dump.identity.read_command, 0x13);
    assert!(dump.is_complete() && !dump.is_verified());
    assert_eq!(dump.comparison, FlashComparison::NotDone);
    assert!(setup.file(&dump) == content(size));
}

#[tokio::test]
async fn identities_are_known_unknown_silent_or_damaged() {
    let identify = async |spi: SpiBus| {
        let setup = setup(spi).await;
        let client = setup.ready().await;
        client.flash_identify(BUS, &FlashSettings::default()).await
    };
    let known = identify(SpiBus::flash([0xef, 0x40, 0x18], &[])).await;
    let known = known.expect("it answers");
    assert_eq!(known.manufacturer, "Winbond");
    assert_eq!(known.capacity, 16 << 20);
    assert_eq!(known.capacity_source, CapacitySource::Datasheet);
    assert_eq!(known.sfdp, SfdpState::Missing);

    let unknown = identify(SpiBus::flash([0x12, 0x34, 0x56], &[])).await;
    let unknown = unknown.expect("it answers");
    assert_eq!(unknown.jedec_id, [0x12, 0x34, 0x56]);
    assert_eq!((&*unknown.manufacturer, unknown.capacity), ("", 0));

    let mut damaged = memory(64 * KIB);
    damaged.parameters.truncate(0x20);
    let damaged = identify(SpiBus::memory(damaged)).await.expect("it answers");
    assert_eq!(damaged.sfdp, SfdpState::Damaged);
    assert_eq!(damaged.capacity_source, CapacitySource::Unknown);

    for silent in [SpiBus::default(), SpiBus::flash([0; 3], &[])] {
        let error = identify(silent).await.expect_err("nobody is there");
        assert_eq!(error.code, ErrorCode::NoResponse);
        assert!(error.action.contains("clip"));
    }
}

#[tokio::test]
async fn a_capacity_is_never_guessed() {
    let setup = setup(SpiBus::flash([0x12, 0x34, 0x56], &content(64 * KIB))).await;
    let client = setup.ready().await;
    let request = |capacity| FlashDumpRequest {
        capacity,
        ..FlashDumpRequest::default()
    };
    let error = client.flash_dump(BUS, &request(0)).await;
    assert!(error.expect_err("unknown").action.contains("--capacity"));
    // Nor how to read more than what the usual command reaches.
    let error = client.flash_dump(BUS, &request(32 << 20)).await;
    assert_eq!(error.expect_err("unknown").code, ErrorCode::Unsupported);
    let dump = client.flash_dump(BUS, &request(64 * KIB as u64)).await;
    let dump = dump.expect("it is declared");
    assert_eq!(dump.capacity_source, CapacitySource::User);
    // Nothing remains of the ones that did not start.
    assert_eq!(dump.file, "memoria-1.bin");

    let setup = self::setup(SpiBus::memory(memory(64 * KIB))).await;
    let client = setup.ready().await;
    let error = client.flash_dump(BUS, &request(KIB as u64)).await;
    let error = error.expect_err("the memory says another one");
    assert!(error.message.contains("65536"), "{}", error.message);
}

#[tokio::test]
async fn a_different_second_reading_is_unreliable() {
    let mut unstable = memory(200 * KIB);
    unstable.unstable = Some(0x1_2345);
    let setup = setup(SpiBus::memory(unstable)).await;
    let dump = setup.dump().await.expect("it ends");
    assert_eq!(dump.comparison, FlashComparison::Different);
    assert!(dump.is_complete() && !dump.is_verified());
    assert_eq!((dump.first_difference, dump.different_bytes), (0x1_2345, 1));
    let details = &setup.record(&dump)["details"];
    assert_eq!(details["first_difference"], 0x1_2345);
}

#[tokio::test]
async fn an_interrupted_copy_is_partial_with_its_valid_bytes() {
    // What identifies the memory takes some transfers, and each block 17 or 18.
    for (after, accident) in [
        (8, Accident::Failed(Errno::NODEV)),
        (30, Accident::Failed(Errno::NODEV)),
        (30, Accident::Lifted),
        (60, Accident::Lifted),
    ] {
        let setup = setup(SpiBus::memory(memory(256 * KIB))).await;
        setup.spi.after(after, accident);
        let dump = setup.dump().await.expect("a partial copy is an answer");
        assert!(!dump.is_complete(), "{after}");
        assert_eq!(dump.comparison, FlashComparison::NotDone);
        assert!(!dump.problem.is_empty());
        // Never the bytes of a line without a chip.
        let file = setup.file(&dump);
        assert_eq!(file.len() % (64 * KIB), 0);
        assert!(file == content(256 * KIB)[..file.len()]);
        assert_eq!(file.is_empty(), after == 8);
        let record = setup.record(&dump);
        assert_ne!(record["result"], "ok");
        assert_eq!(record["details"]["complete"], false);
        assert_eq!(record["details"]["valid_bytes"], dump.valid_bytes);
    }
    // The first reading is whole, and the second one is not.
    let setup = setup(SpiBus::memory(memory(256 * KIB))).await;
    setup.spi.after(100, Accident::Lifted);
    let dump = setup.dump().await.expect("it is an answer");
    assert!(dump.is_complete() && !dump.is_verified());
    assert!(dump.problem.contains("stopped identifying itself"));
}

#[tokio::test]
async fn a_copy_can_be_stopped_and_protects_its_bus_and_session() {
    let setup = setup(SpiBus::memory(memory(1024 * KIB))).await;
    setup
        .spi
        .after(40, Accident::Slow(Duration::from_millis(20)));
    let client = setup.ready().await;
    let request = FlashDumpRequest::default();
    let dump = client.flash_dump(BUS, &request);
    let meanwhile = async {
        while client.flash_progress(BUS).await.expect("it works").read < 100 * KIB as u64 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        let transfer = SpiTransferRequest {
            data: vec![0x9f, 0],
            ..SpiTransferRequest::default()
        };
        let transfer = client.spi_transfer(BUS, &transfer).await;
        assert_eq!(transfer.expect_err("busy").code, ErrorCode::Busy);
        let second = client.flash_dump(BUS, &request).await;
        assert_eq!(second.expect_err("busy").code, ErrorCode::Busy);
        let closed = client.close_session().await.expect_err("in use");
        assert_eq!(closed.code, ErrorCode::Busy);
        let other = common::client(&setup.bus).await;
        let stopped = other.flash_stop(BUS).await.expect_err("not its own");
        assert_eq!(stopped.code, ErrorCode::NotAcquired);
        client.flash_stop(BUS).await.expect("it is its own");
    };
    let (dump, ()) = tokio::join!(dump, meanwhile);
    let dump = dump.expect("it is an answer");
    assert!(!dump.is_complete() && dump.valid_bytes > 0);
    setup.file(&dump);
    assert_eq!(setup.record(&dump)["details"]["stopped"], true);
    let progress = client.flash_progress(BUS).await.expect("it works");
    assert_eq!(progress.capacity, 0);
    client.close_session().await.expect("nothing uses it now");
}

#[tokio::test]
async fn a_client_that_leaves_ends_its_copy() {
    let setup = setup(SpiBus::memory(memory(1024 * KIB))).await;
    setup
        .spi
        .after(20, Accident::Slow(Duration::from_millis(20)));
    let watcher = client(&setup.bus).await;
    let leaver = setup.ready().await;
    let request = FlashDumpRequest::default();
    tokio::select! {
        _ = leaver.flash_dump(BUS, &request) => panic!("it is slower"),
        () = async {
            while watcher.flash_progress(BUS).await.expect("it works").read == 0 {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        } => {}
    }
    drop(leaver);
    let ended = async {
        while watcher.close_session().await.is_err() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    let ended = tokio::time::timeout(Duration::from_secs(10), ended).await;
    ended.expect("the copy ended");
    watcher.acquire(BUS).await.expect("the bus is free");
}

#[tokio::test]
async fn nothing_is_copied_without_voltage_confirmation_or_a_quiet_memory() {
    let setup = setup(SpiBus::memory(Flash {
        busy: true,
        ..memory(64 * KIB)
    }))
    .await;
    let client = client(&setup.bus).await;
    client.acquire(BUS).await.expect("it is free");
    let request = FlashDumpRequest::default();
    let error = client.flash_dump(BUS, &request).await;
    assert_eq!(error.expect_err("none").code, ErrorCode::VoltageRequired);
    client.declare_voltage(BUS, 3300).await.expect("valid");
    setup.polkit.answer(Answer::Decline);
    let error = client.flash_dump(BUS, &request).await;
    assert_eq!(error.expect_err("no").code, ErrorCode::PermissionDenied);
    assert!(setup.spi.log().is_empty());
    setup.polkit.answer(Answer::Allow);
    let error = client.flash_dump(BUS, &request).await.expect_err("busy");
    assert_eq!(error.code, ErrorCode::Busy);
    assert!(error.action.contains("reset"));
}

#[tokio::test]
async fn there_is_no_way_to_erase() {
    let setup = setup(SpiBus::memory(memory(64 * KIB))).await;
    let connection = setup.bus.connect().await;
    let path = interpres_client::bus_path(BUS);
    for method in ["Erase", "Program", "Write"] {
        let answer = connection
            .call_method(
                Some(interpres_client::BUS_NAME),
                &*path,
                Some("eco.interpres.Flash"),
                method,
                &(),
            )
            .await;
        let error = answer.expect_err("it does not exist").to_string();
        assert!(error.contains("UnknownMethod"), "{error}");
    }
    assert!(setup.spi.log().is_empty());
    let _ = &setup.sysfs;
}
