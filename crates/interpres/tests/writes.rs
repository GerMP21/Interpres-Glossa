// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Authorization, voltage and record of writes, through the API.

mod common;

use common::{client, serve_with_polkit};
use interpres::{hardware::Adapters, sim::I2cBus};
use interpres_client::{
    ApiError, Client, ErrorCode, I2cMessage, I2cTransferRequest, OBJECT_PATH, bus_path,
};
use interpres_testing::{Answer, Bus, Polkit, Sysfs};
use rustix::io::Errno;
use tokio::sync::mpsc::Sender;

const BUS: &str = "mcp2221-usb1-2/i2c";

struct Setup {
    bus: Bus,
    i2c: I2cBus,
    polkit: Polkit,
    _sysfs: Sysfs,
    _service: Sender<()>,
}

async fn setup(change: impl FnOnce(&mut Adapters)) -> Setup {
    let bus = Bus::start_for_current_user();
    let sysfs = Sysfs::new();
    sysfs.plug_mcp2221("1-2", None, 8);
    let i2c = I2cBus::new();
    for address in [0x4f, 0x50, 0x57, 0x58, 0x76] {
        i2c.add(address, &[]);
    }
    let mut adapters = i2c.adapters();
    change(&mut adapters);
    let (service, polkit) = serve_with_polkit(&bus, &sysfs, "", adapters).await;
    Setup {
        bus,
        i2c,
        polkit,
        _sysfs: sysfs,
        _service: service,
    }
}

impl Setup {
    /// A client with the bus and a declared voltage.
    async fn ready(&self) -> Client {
        let client = client(&self.bus).await;
        client.acquire(BUS).await.expect("it is free");
        client.declare_voltage(BUS, 3300).await.expect("valid");
        client
    }

    fn log(&self) -> Vec<String> {
        let sessions = std::fs::read_dir(self.bus.directory().join("sessions")).expect("exists");
        let mut lines = Vec::new();
        for session in sessions {
            let path = session.expect("it is readable").path();
            if let Ok(text) = std::fs::read_to_string(path.join("escrituras.log")) {
                lines.extend(text.lines().map(str::to_owned));
            }
        }
        lines
    }
}

fn write_to(address: u8) -> I2cTransferRequest {
    I2cTransferRequest {
        address,
        messages: vec![I2cMessage::write([0xf4, 0x27])],
        clock_hz: 0,
        memory_confirmed: false,
    }
}

async fn write(client: &Client) -> Result<(), ApiError> {
    client.i2c_transfer(BUS, &write_to(0x76)).await.map(|_| ())
}

#[tokio::test]
async fn the_first_write_of_each_client_and_session_is_confirmed() {
    let setup = setup(|_| ()).await;
    let first = setup.ready().await;
    write(&first).await.expect("it is allowed");
    write(&first).await.expect("it is allowed");
    let confirmations = setup.polkit.confirmations();
    assert_eq!(confirmations.len(), 1, "only the first one");
    assert_eq!(confirmations[0]["bus"], BUS);
    assert!(confirmations[0]["client"].contains("PID"));

    first.close_session().await.expect("it closes");
    write(&first).await.expect("it is allowed");
    assert_eq!(setup.polkit.confirmations().len(), 2, "another session");

    first.release(BUS).await.expect("it is its own");
    write(&setup.ready().await).await.expect("it is allowed");
    assert_eq!(setup.polkit.confirmations().len(), 3, "another client");
}

#[tokio::test]
async fn a_declined_write_does_not_reach_the_bus() {
    let setup = setup(|_| ()).await;
    let client = setup.ready().await;
    setup.polkit.answer(Answer::Decline);
    let error = write(&client).await.expect_err("it is declined");
    assert_eq!(error.code, ErrorCode::PermissionDenied);
    assert!(error.message.contains("declined"), "{error}");

    setup.polkit.answer(Answer::NoAgent);
    let error = write(&client).await.expect_err("nobody can be asked");
    assert_eq!(error.code, ErrorCode::PermissionDenied);
    assert!(error.action.contains("polkit agent"), "{error}");
    assert_eq!(setup.i2c.log(), Vec::<String>::new());
    assert_eq!(setup.log(), Vec::<String>::new());
}

#[tokio::test]
async fn a_voltage_is_needed_and_compared_with_the_measured_one() {
    let setup = setup(|adapters| {
        adapters.target_voltage = std::sync::Arc::new(|_| Some(3280));
    })
    .await;
    let client = client(&setup.bus).await;
    client.acquire(BUS).await.expect("it is free");
    let error = write(&client).await.expect_err("there is no voltage");
    assert_eq!(error.code, ErrorCode::VoltageRequired);
    assert!(error.action.contains("--voltage"), "{error}");
    assert_eq!(setup.polkit.confirmations().len(), 0, "nobody is bothered");
    assert_eq!(setup.i2c.log(), Vec::<String>::new());

    let error = client.declare_voltage(BUS, 12_000).await;
    assert_eq!(error.expect_err("invalid").code, ErrorCode::Unsupported);
    let check = client.declare_voltage(BUS, 3300).await.expect("valid");
    assert_eq!((check.measured_mv, check.warning.as_str()), (3280, ""));
    let check = client.declare_voltage(BUS, 5000).await.expect("valid");
    assert!(check.warning.contains("3.28 V"), "{}", check.warning);
    write(&client)
        .await
        .expect("it is a warning, not a barrier");

    client.release(BUS).await.expect("it is its own");
    client.acquire(BUS).await.expect("it is free");
    let error = write(&client).await.expect_err("it was for the last use");
    assert_eq!(error.code, ErrorCode::VoltageRequired);
}

#[tokio::test]
async fn every_attempt_is_logged_once_with_its_result() {
    let setup = setup(|_| ()).await;
    let client = setup.ready().await;
    write(&client).await.expect("it works");
    let silence = client.i2c_transfer(BUS, &write_to(0x20)).await;
    assert_eq!(silence.expect_err("nobody").code, ErrorCode::NoResponse);
    setup.i2c.fail_with(Some(Errno::TIMEDOUT));
    let error = write(&client).await.expect_err("it takes too long");
    assert_eq!(error.code, ErrorCode::Timeout);

    // Reads are not writes, even if they send a register.
    setup.i2c.fail_with(None);
    let read = I2cTransferRequest {
        messages: vec![I2cMessage::read(1)],
        ..write_to(0x76)
    };
    client.i2c_transfer(BUS, &read).await.expect("it works");

    let log = setup.log();
    assert_eq!(log.len(), 3, "{log:#?}");
    assert!(log[0].contains("i2c.write address=0x76 data=f427 voltage=3.3V result=ok"));
    assert!(log[0].contains("PID"));
    assert!(log[1].contains("address=0x20") && log[1].contains("result=error no_response"));
    assert!(log[2].contains("result=unknown timeout"), "{}", log[2]);
    // Four operations and four messages on the bus: nothing was repeated.
    assert_eq!(setup.i2c.log().len(), 4);
}

#[tokio::test]
async fn memories_need_their_own_confirmation() {
    let setup = setup(|_| ()).await;
    let client = setup.ready().await;
    for (address, memory) in [(0x4f, false), (0x50, true), (0x57, true), (0x58, false)] {
        let mut request = write_to(address);
        let result = client.i2c_transfer(BUS, &request).await;
        assert_eq!(result.is_err(), memory, "0x{address:02x}");
        if let Err(error) = result {
            assert_eq!(error.code, ErrorCode::ConfirmationRequired);
            assert!(error.message.contains("memory"), "{error}");
            request.memory_confirmed = true;
            client.i2c_transfer(BUS, &request).await.expect("confirmed");
        }
    }
    assert_eq!(setup.log().len(), 4);
}

#[tokio::test]
async fn combinations_beyond_the_bridge_are_rejected() {
    let setup = setup(|_| ()).await;
    let client = setup.ready().await;
    let transfer = async |messages: Vec<I2cMessage>| {
        let request = I2cTransferRequest {
            messages,
            ..write_to(0x76)
        };
        client.i2c_transfer(BUS, &request).await
    };
    let (write, read) = (I2cMessage::write([0xf4]), I2cMessage::read(2));
    transfer(vec![I2cMessage::write([0xf4, 0x27, 0x28])])
        .await
        .expect("it works");
    let data = transfer(vec![write.clone(), read.clone()]).await;
    assert_eq!(data.expect("it works").data, [0x27, 0x28]);
    for messages in [
        vec![write.clone(), read.clone(), read.clone()],
        vec![read.clone(), write],
        vec![read; 2],
        vec![],
    ] {
        let error = transfer(messages).await.expect_err("not supported");
        assert_eq!(error.code, ErrorCode::Unsupported);
        assert!(
            error.message.contains("a write followed by a read"),
            "{error}"
        );
    }
    assert_eq!(setup.i2c.log().len(), 2);
}

#[tokio::test]
async fn the_log_cannot_be_deleted_through_the_api() {
    let setup = setup(|_| ()).await;
    let connection = setup.bus.connect().await;
    let call = async |path: &str, interface: &str, method: &str| {
        connection
            .call_method(Some("eco.interpres"), path, Some(interface), method, &())
            .await
    };
    let error = call(OBJECT_PATH, "eco.interpres.Daemon", "DeleteSession").await;
    let error = error.expect_err("it does not exist").to_string();
    assert!(error.contains("UnknownMethod"), "{error}");
    for path in [OBJECT_PATH, &bus_path(BUS)] {
        let xml = call(path, "org.freedesktop.DBus.Introspectable", "Introspect").await;
        let xml: String = xml.expect("it answers").body().deserialize().expect("text");
        for word in ["delete", "remove", "clear", "erase", "edit"] {
            assert!(!xml.to_lowercase().contains(word), "{word}");
        }
    }
}
