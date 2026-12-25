// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Infrared through the API, with a simulated transceiver.

mod common;

use std::sync::Arc;

use common::{client, serve_with_polkit};
use interpres::sim::{I2cBus, InfraredDevice};
use interpres_client::{Client, ErrorCode, IrCode};
use interpres_testing::{Answer, Bus, Polkit, Sysfs};
use tokio::sync::mpsc::Sender;

const IR: &str = "mceusb-0001/ir";
const ON: &str = "ir = true";

struct Setup {
    bus: Bus,
    client: Client,
    polkit: Polkit,
    _sysfs: Sysfs,
    _service: Sender<()>,
}

async fn setup(device: &InfraredDevice, flags: &str) -> Setup {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_infrared("1-2", Some("0001"), 0);
    let mut adapters = I2cBus::new().adapters();
    let device = device.clone();
    adapters.infrared = Arc::new(move |_| Box::new(device.clone()));
    let (service, polkit) = serve_with_polkit(&bus, &sysfs, flags, adapters).await;
    let client = client(&bus).await;
    client.acquire(IR).await.expect("it is free");
    Setup {
        bus,
        client,
        polkit,
        _sysfs: sysfs,
        _service: service,
    }
}

impl Setup {
    fn file(&self, name: &str) -> String {
        let sessions = std::fs::read_dir(self.bus.directory().join("sessions")).expect("exists");
        sessions
            .map(|session| {
                let path = session.expect("it is readable").path().join(name);
                std::fs::read_to_string(path).unwrap_or_default()
            })
            .collect()
    }
}

fn button() -> Vec<u32> {
    let mut times = vec![9000, 4500];
    times.extend([560, 1690].repeat(16));
    times.push(560);
    times
}

#[tokio::test]
async fn a_code_is_sent_once_as_it_was_recorded() {
    let device = InfraredDevice::default();
    let setup = setup(&device, ON).await;
    device.press(&button());
    let code = setup.client.ir_record(IR, 5).await.expect("it is heard");
    assert!(code.complete);
    assert_eq!(code.times_us, button());
    assert!(setup.polkit.confirmations().is_empty(), "it only listened");
    assert!(device.sent().is_empty());

    setup.client.ir_send(IR, &code).await.expect("allowed");
    assert_eq!(device.sent(), [(button(), 38_000)]);
    assert_eq!(setup.polkit.confirmations().len(), 1);
    let writes = setup.file("escrituras.log");
    assert_eq!(writes.matches("ir.send").count(), 1, "{writes}");
    assert!(setup.file("transacciones.jsonl").contains("ir.record"));
}

#[tokio::test]
async fn what_is_incomplete_or_declined_is_never_sent() {
    let device = InfraredDevice::default();
    let setup = setup(&device, ON).await;
    device.press(&[9000, 4500, 560]);
    let cut = setup.client.ir_record(IR, 5).await.expect("it is heard");
    assert!(!cut.complete);
    let error = setup.client.ir_send(IR, &cut).await.expect_err("it is cut");
    assert_eq!(error.code, ErrorCode::Unsupported);
    assert!(error.message.contains("incomplete"), "{error}");
    assert!(setup.polkit.confirmations().is_empty());

    setup.polkit.answer(Answer::Decline);
    let code = IrCode {
        complete: true,
        times_us: button(),
        ..cut
    };
    let error = setup.client.ir_send(IR, &code).await.expect_err("declined");
    assert_eq!(error.code, ErrorCode::PermissionDenied);
    assert!(device.sent().is_empty());
    assert!(!setup.file("escrituras.log").contains("ir.send"));
}

#[tokio::test]
async fn it_is_off_by_default_and_silence_is_said() {
    let device = InfraredDevice::new(true, false);
    let off = setup(&device, "").await;
    for error in [
        off.client.ir_describe(IR).await.expect_err("it is off"),
        off.client.ir_record(IR, 1).await.expect_err("it is off"),
    ] {
        assert!(error.action.contains("ir = true"), "{error}");
    }

    let on = setup(&device, ON).await;
    let what = on.client.ir_describe(IR).await.expect("it answers");
    assert!(what.receives && !what.sends);
    let error = on
        .client
        .ir_record(IR, 1)
        .await
        .expect_err("nobody pressed");
    assert_eq!(error.code, ErrorCode::NoResponse);
    let error = on.client.ir_record(IR, 31).await.expect_err("too long");
    assert_eq!(error.code, ErrorCode::Unsupported);
}
