// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Live data through D-Bus.

mod common;

use std::{io, thread, time::Duration};

use common::{client, start};
use interpres::{
    live::{Batch, Feed, Item, Store},
    sim::I2cBus,
};
use interpres_client::{ErrorCode, StreamKind, StreamRecord};
use interpres_testing::{Bus, Sysfs};

const BUS: &str = "mcp2221-usb1-2/uart0";

struct Ticks;

impl Feed for Ticks {
    fn read(&mut self) -> io::Result<Batch> {
        thread::sleep(Duration::from_millis(2));
        Ok(Batch {
            items: vec![Item {
                time_ns: 1,
                data: vec![0xff, 0x00],
            }],
            ..Batch::default()
        })
    }
}

struct Nowhere;

impl Store for Nowhere {
    fn store(&mut self, _: &Batch, _: u64) -> io::Result<()> {
        Ok(())
    }
}

#[tokio::test]
async fn a_capture_is_shared_and_ends_with_its_owner() {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_mcp2221("1-2", None, 8);
    let (service, _changes, _polkit) = start(&bus, &sysfs, "", I2cBus::new().adapters()).await;
    let captures = service.captures();
    tokio::spawn(service.run());
    let owner = client(&bus).await;
    let viewer = client(&bus).await;

    let error = viewer.subscribe("nothing/uart").await.expect_err("unknown");
    assert_eq!(error.code, ErrorCode::UnknownBus);
    let error = viewer.subscribe(BUS).await.expect_err("no capture");
    assert_eq!(error.code, ErrorCode::NotAcquired);

    owner.acquire(BUS).await.expect("it is free");
    captures
        .start(BUS, StreamKind::Bytes, Ticks, Nowhere)
        .expect("it starts");
    let mut stream = viewer.subscribe(BUS).await.expect("it is captured");
    assert_eq!((stream.bus(), stream.kind()), (BUS, StreamKind::Bytes));
    let Some(StreamRecord::Data { data, .. }) = stream.next().await.expect("it works") else {
        panic!("data comes first");
    };
    assert_eq!(data, [0xff, 0x00]);

    owner.release(BUS).await.expect("it is its own");
    assert!(!captures.is_active(BUS));
    let end = async {
        loop {
            match stream.next().await.expect("it works") {
                Some(StreamRecord::End { reason }) => return reason,
                Some(_) => {}
                None => panic!("the end has a reason"),
            }
        }
    };
    let reason = tokio::time::timeout(Duration::from_secs(10), end).await;
    assert_eq!(reason.expect("it ends in time"), "stopped");
    assert!(stream.next().await.expect("it works").is_none());
}
