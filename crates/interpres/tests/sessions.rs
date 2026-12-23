// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: GPL-3.0-or-later

//! Finding, reading, annotating and exporting sessions through the API.

mod common;

use std::fs::File;

use common::{client, serve_with_polkit};
use interpres::sim::I2cBus;
use interpres_api::{ErrorCode, RecordFilter, SessionFilter, SessionState, package};
use interpres_testing::{Bus, Sysfs};

#[tokio::test]
async fn a_session_is_found_annotated_and_exported() {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    let (_service, _polkit) = serve_with_polkit(&bus, &sysfs, "", I2cBus::new().adapters()).await;
    let client = client(&bus).await;
    let id = client.open_session("Pump").await.expect("it opens").id;
    let notes = client.annotate_session(&id, "Pump 2", "Cable").await;
    assert_eq!(notes.expect("it is stored").name, "Pump 2");
    let filter = |text: &str| SessionFilter {
        text: text.into(),
        ..SessionFilter::default()
    };
    let found = client.find_sessions(&filter("pump 2")).await.expect("ok");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].info.state, SessionState::Open);
    assert_eq!(
        (&*found[0].info.name, &*found[0].notes.text),
        ("Pump", "Cable")
    );
    assert!(
        client
            .find_sessions(&filter("other"))
            .await
            .expect("ok")
            .is_empty()
    );
    let wrong = SessionFilter {
        from: "23/12".into(),
        ..SessionFilter::default()
    };
    let error = client.find_sessions(&wrong).await.expect_err("not a day");
    assert_eq!(error.code, ErrorCode::Unsupported);
    let records = client.session_records(&id, 0, 10, RecordFilter::All).await;
    assert_eq!(records.expect("it is empty"), []);
    let records = client.session_records("../x", 0, 10, RecordFilter::All);
    assert!(records.await.is_err());
    let long = "x".repeat(201);
    let error = client.annotate_session(&id, &long, "").await;
    assert_eq!(error.expect_err("too long").code, ErrorCode::Unsupported);

    client.close_session().await.expect("it closes");
    let path = bus.directory().join("package.tar.zst");
    let file = File::create_new(&path).expect("it is new");
    let exported = client.export_session(&id, file.into()).await.expect("ok");
    let checked = package::verify(&path).expect("it can be read");
    assert_eq!((checked.session, checked.hash), (id, exported.hash));
    assert_eq!(checked.problems, [""; 0]);
}
