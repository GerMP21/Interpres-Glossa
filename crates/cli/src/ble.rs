// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The `ble` commands. There is none to write, on purpose.

use std::{fmt::Write as _, io::IsTerminal as _, str::FromStr, time::Duration};

use clap::{Args, Subcommand};
use interpres_client::{
    ApiError, BleCharacteristic, BleDevice, BleScan, BleService, BleTraffic, Client, ErrorCode,
    LiveStream, StreamRecord,
};
use interpres_decoders::ble;
use serde_json::{Value, json};

use crate::{
    output::{self, Exit, Report, hex},
    uart::{seconds, until},
};

/// How long a device is looked for before connecting to it.
const SEARCH: Duration = Duration::from_secs(15);

#[derive(Subcommand)]
pub enum Ble {
    /// Show the devices that announce themselves nearby.
    Scan {
        #[arg(long, value_name = "SECONDS", default_value = "10", value_parser = seconds)]
        seconds: Duration,
    },
    /// Connect to a device and list its services and characteristics.
    Inspect {
        /// Address from `ble scan`.
        address: String,
    },
    /// Read a characteristic once.
    Read(Target),
    /// Show the notifications of a characteristic. This changes the subscription of
    /// the device, and nothing else.
    Watch {
        #[command(flatten)]
        target: Target,
        /// Stop after this many seconds. Without this, until Ctrl+C.
        #[arg(long, value_name = "SECONDS", value_parser = seconds)]
        seconds: Option<Duration>,
    },
    /// Record the Bluetooth traffic of one device to the session, in a file that `btmon`
    /// and Wireshark open. Start it before connecting to the device from another
    /// terminal. It leaves out other devices and keys.
    Capture {
        /// Address from `ble scan`.
        address: String,
        /// Stop after this many seconds, up to 3600. Ctrl+C stops it too.
        #[arg(long, value_name = "SECONDS", default_value = "60",
              value_parser = clap::value_parser!(u16).range(1..=3600))]
        seconds: u16,
    },
}

#[derive(Args)]
pub struct Target {
    /// Address from `ble scan`.
    address: String,
    /// UUID such as `2a19`, or handle from `ble inspect` such as `0x000b`.
    characteristic: Selector,
}

/// How the user names a characteristic.
#[derive(Clone)]
enum Selector {
    Handle(u16),
    Uuid(String),
}

impl FromStr for Selector {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let lower = text.to_ascii_lowercase();
        let number = |digits: &str| {
            let valid = (1..=4).contains(&digits.len())
                && digits.bytes().all(|byte| byte.is_ascii_hexdigit());
            valid
                .then(|| u16::from_str_radix(digits, 16).ok())
                .flatten()
        };
        if let Some(digits) = lower.strip_prefix("0x") {
            return number(digits)
                .map(Self::Handle)
                .ok_or_else(|| "a handle has up to 4 digits, such as 0x000b".into());
        }
        if let Some(short) = number(&lower).filter(|_| lower.len() == 4) {
            return Ok(Self::Uuid(ble::full(short)));
        }
        if lower.len() == 36 {
            return Ok(Self::Uuid(lower));
        }
        Err("use a UUID such as 2a19, or a handle such as 0x000b".into())
    }
}

pub async fn execute(client: &Client, command: &Ble, json: bool) -> Result<Report, ApiError> {
    let address = match command {
        Ble::Scan { seconds } => return scan(client, *seconds).await,
        Ble::Capture { address, seconds } => {
            return capture(client, address, *seconds, json).await;
        }
        Ble::Inspect { address } => address,
        Ble::Read(target) | Ble::Watch { target, .. } => &target.address,
    };
    let address = &address.to_ascii_uppercase();
    let services = connect(client, address).await?;
    let result = run(client, command, address, &services, json).await;
    // Also after a failure, so that others can use the device.
    let left = client.ble_disconnect(address).await;
    let report = result?;
    left.map(|()| report)
}

async fn scan(client: &Client, time: Duration) -> Result<Report, ApiError> {
    client.ble_start_scan().await?;
    until(Some(time), async || std::future::pending().await).await?;
    let scan = client.ble_stop_scan().await?;
    Ok(Report::Live {
        text: scan_text(&scan),
        json: json!(scan.devices.iter().map(device_json).collect::<Vec<_>>()),
    })
}

/// Waits for a capture and shows how far it is. Ctrl+C stops it, and what was captured
/// stays.
async fn capture(
    client: &Client,
    address: &str,
    seconds: u16,
    json: bool,
) -> Result<Report, ApiError> {
    eprintln!(
        "notice: the file will have everything that {address} and this computer say to each \
         other, such as its names and values. Ask whoever owns it."
    );
    let shown = std::io::stderr().is_terminal();
    let capture = client.ble_capture_traffic(address, seconds);
    tokio::pin!(capture);
    let mut ticks = tokio::time::interval(Duration::from_millis(500));
    let mut started = false;
    let result = loop {
        tokio::select! {
            result = &mut capture => break result,
            _ = tokio::signal::ctrl_c() => client.ble_stop_traffic().await?,
            _ = ticks.tick() => {
                let now = client.ble_traffic().await?.progress;
                if now.active && !started {
                    started = true;
                    eprintln!("Capturing. Connect to the device now.");
                }
                if now.active && shown {
                    eprint!("\r{:>4} s  {} packets", now.seconds, now.packets);
                }
            }
        }
    };
    if started && shown {
        eprintln!();
    }
    let traffic = result?;
    let good = traffic.problem.is_empty();
    output::print_now(
        &Report::Live {
            text: traffic_text(&traffic),
            json: json!(traffic),
        },
        json,
    );
    Ok(Report::Ended(if good { Exit::Success } else { Exit::Bus }))
}

fn traffic_text(traffic: &BleTraffic) -> String {
    let now = &traffic.progress;
    let mut text = String::new();
    // Writing to a `String` cannot fail.
    let _ = writeln!(text, "{} packets in {} s.", now.packets, now.seconds);
    let _ = writeln!(
        text,
        "Left out: {} of other devices or unknown, and {} that can have keys.",
        now.others, now.keys
    );
    if now.lost > 0 {
        let _ = writeln!(text, "INCOMPLETE: {} packets were lost.", now.lost);
    }
    if traffic.was_connected {
        let _ = writeln!(
            text,
            "The device was already connected, so what that connection carried is not here. \
             Disconnect it before you capture."
        );
    }
    match traffic.end.as_str() {
        "size" => text.push_str("It ended because the file reached its largest size.\n"),
        "failed" => {
            let _ = writeln!(text, "{}. {}", traffic.problem, traffic.action);
        }
        _ => {}
    }
    let _ = writeln!(
        text,
        "File     {} of the session {}",
        traffic.file, traffic.session
    );
    let _ = writeln!(text, "SHA-256  {}", traffic.sha256);
    text
}

/// Connects, looking for the device first if nobody heard it.
async fn connect(client: &Client, address: &str) -> Result<Vec<BleService>, ApiError> {
    match client.ble_connect(address).await {
        Err(error) if error.code == ErrorCode::NoResponse => {}
        other => return other,
    }
    eprintln!("Looking for {address}...");
    client.ble_start_scan().await?;
    let search = until(Some(SEARCH), async || {
        tokio::time::sleep(Duration::from_millis(200)).await;
        let scan = client.ble_devices().await?;
        Ok(!scan.devices.iter().any(|found| found.address == address))
    });
    let searched = search.await;
    client.ble_stop_scan().await?;
    searched?;
    client.ble_connect(address).await
}

async fn run(
    client: &Client,
    command: &Ble,
    address: &str,
    services: &[BleService],
    json: bool,
) -> Result<Report, ApiError> {
    match command {
        Ble::Scan { .. } | Ble::Capture { .. } => Ok(Report::Nothing),
        Ble::Inspect { .. } => Ok(Report::Live {
            text: services_text(services),
            json: json!(services),
        }),
        Ble::Read(target) => {
            let found = find(services, &target.characteristic)?;
            let value = client.ble_read(address, found.handle).await?;
            Ok(Report::Live {
                text: format!("{}\n", value_text(&value)),
                json: json!({ "handle": found.handle, "uuid": found.uuid, "data": hex(&value) }),
            })
        }
        Ble::Watch { target, seconds } => {
            let handle = find(services, &target.characteristic)?.handle;
            let mut stream = client.ble_subscribe(address, handle).await?;
            eprintln!("Subscribed. Waiting for notifications.");
            let mut first = None;
            until(*seconds, async || {
                show_next(&mut stream, &mut first, json).await
            })
            .await?;
            client.ble_unsubscribe(address, handle).await?;
            Ok(Report::Nothing)
        }
    }
}

fn find<'a>(
    services: &'a [BleService],
    selector: &Selector,
) -> Result<&'a BleCharacteristic, ApiError> {
    let all = services.iter().flat_map(|service| &service.characteristics);
    let found: Vec<_> = all
        .filter(|characteristic| match selector {
            Selector::Handle(handle) => characteristic.handle == *handle,
            Selector::Uuid(uuid) => characteristic.uuid.eq_ignore_ascii_case(uuid),
        })
        .collect();
    match found[..] {
        [one] => Ok(one),
        [] => Err(ApiError::new(
            ErrorCode::Unsupported,
            "The device does not have that characteristic",
            "See the ones it has with `interpres-cli ble inspect`.",
        )),
        _ => {
            let handles: Vec<_> = found
                .iter()
                .map(|one| format!("0x{:04x}", one.handle))
                .collect();
            Err(ApiError::new(
                ErrorCode::Unsupported,
                "The device has several characteristics with that UUID",
                format!("Use the handle of one: {}.", handles.join(", ")),
            ))
        }
    }
}

/// Returns whether to continue.
async fn show_next(
    stream: &mut LiveStream,
    first: &mut Option<u64>,
    json: bool,
) -> Result<bool, ApiError> {
    Ok(match stream.next().await? {
        Some(StreamRecord::Data { time_ns, data, .. }) => {
            let since = time_ns.saturating_sub(*first.get_or_insert(time_ns));
            let since = Duration::from_nanos(since).as_secs_f64();
            let text = format!("{since:>10.3}  {}\n", value_text(&data));
            let value = json!({ "time_us": time_ns / 1000, "data": hex(&data) });
            output::print_now(&Report::Live { json: value, text }, json)
        }
        Some(StreamRecord::Loss(losses)) if json => {
            let value = json!({ "lost": {
                "by_this_program": losses.client,
                "by_interpres": losses.source,
                "unknown_amount": losses.source_unknown,
            }});
            let text = String::new();
            output::print_now(&Report::Live { json: value, text }, true)
        }
        Some(StreamRecord::Loss(losses)) => {
            eprintln!(
                "warning: {} notifications were not shown and {} were lost",
                losses.client, losses.source
            );
            true
        }
        Some(StreamRecord::End { reason }) => {
            return Err(ApiError::new(
                ErrorCode::Disconnected,
                format!("The notifications ended: {reason}"),
                "Bring the device closer. What arrived is in the session.",
            ));
        }
        Some(StreamRecord::Hello { .. } | StreamRecord::Errors(_)) => true,
        None => false,
    })
}

/// The bytes, and also the text if they are one.
fn value_text(value: &[u8]) -> String {
    if value.is_empty() {
        return "(empty)".into();
    }
    let bytes: Vec<_> = value.iter().map(|byte| format!("{byte:02x}")).collect();
    let bytes = bytes.join(" ");
    let printable = |byte: &u8| byte.is_ascii_graphic() || *byte == b' ';
    match std::str::from_utf8(value) {
        Ok(text) if value.len() > 1 && value.iter().all(printable) => {
            format!("{bytes}  \"{text}\"")
        }
        _ => bytes,
    }
}

/// The number of a standard UUID, or all of another one.
fn uuid_text(uuid: &str) -> String {
    ble::short(uuid).map_or_else(|| uuid.into(), |short| format!("{short:04x}"))
}

fn device_json(device: &BleDevice) -> Value {
    json!({
        "address": device.address,
        "address_type": device.address_type,
        "name": (!device.name.is_empty()).then_some(&device.name),
        "rssi_dbm": device.rssi_known.then_some(device.rssi_dbm),
        "services": device.services,
        "last_seen": (!device.last_seen.is_empty()).then_some(&device.last_seen),
        "connected": device.connected,
    })
}

fn scan_text(scan: &BleScan) -> String {
    if scan.devices.is_empty() {
        return "No device was heard. It may be asleep, far away or connected to another \
                one.\n"
            .into();
    }
    let mut text = String::from("Address             Signal  Name\n");
    for device in &scan.devices {
        let signal = if device.rssi_known {
            format!("{} dBm", device.rssi_dbm)
        } else {
            "-".into()
        };
        let mut name = if device.name.is_empty() {
            "(no name)".to_owned()
        } else {
            device.name.clone()
        };
        let services = device.services.iter();
        let services: Vec<_> = services.filter_map(|uuid| ble::service(uuid)).collect();
        if !services.is_empty() {
            let _ = write!(name, "  [{}]", services.join(", "));
        }
        if device.connected {
            name.push_str("  connected");
        }
        // Writing to a `String` cannot fail.
        let _ = writeln!(text, "{:<17}  {signal:>7}  {name}", device.address);
    }
    text
}

fn services_text(services: &[BleService]) -> String {
    if services.is_empty() {
        return "The device does not offer any service.\n".into();
    }
    let mut text = String::new();
    for service in services {
        let _ = writeln!(
            text,
            "{}  {}",
            uuid_text(&service.uuid),
            named(&service.name)
        );
        for one in &service.characteristics {
            let _ = writeln!(
                text,
                "  0x{:04x}  {}  {}  [{}]",
                one.handle,
                uuid_text(&one.uuid),
                named(&one.name),
                one.operations.join(", ")
            );
        }
    }
    text
}

fn named(name: &str) -> &str {
    if name.is_empty() {
        "(not a standard one)"
    } else {
        name
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_characteristic_is_named_by_uuid_or_by_handle() {
        assert!(matches!("0x000b".parse(), Ok(Selector::Handle(0x0b))));
        assert!(matches!("2A19".parse(), Ok(Selector::Uuid(u)) if u == ble::full(0x2a19)));
        let own = "6E400001-B5A3-F393-E0A9-E50E24DCCA9E";
        assert!(matches!(own.parse(), Ok(Selector::Uuid(u)) if u == own.to_lowercase()));
        for wrong in ["", "0x", "b", "0x12345", "+a19", "battery"] {
            assert!(wrong.parse::<Selector>().is_err(), "{wrong}");
        }
    }

    #[test]
    fn values_show_their_text_only_if_all_of_it_is_text() {
        assert_eq!(value_text(b"v1.2"), "76 31 2e 32  \"v1.2\"");
        assert_eq!(value_text(&[0x57]), "57");
        assert_eq!(value_text(&[0x1b, 0x41]), "1b 41");
        assert_eq!(value_text(&[]), "(empty)");
    }
}
