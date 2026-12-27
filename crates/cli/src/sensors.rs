// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The command `radio sensors`.

use std::{fmt::Write as _, time::Duration};

use interpres_client::{
    ApiError, Client, ErrorCode, LiveStream, RadioMessage, SensorKey, SensorsCapture,
    SensorsRequest, StreamRecord,
};
use interpres_common::{
    sensors::{key_text, value_text},
    spectrum::megahertz,
};
use serde_json::{Value, json};

use crate::{
    can::ended,
    notice,
    output::{self, Exit, Report},
    radio::receiver_json,
    uart::until,
};

/// Reads a sensor as it is shown.
pub fn key(text: &str) -> Result<SensorKey, String> {
    let (model, rest) = text.split_once('/').unwrap_or((text, ""));
    let (id, channel) = rest.split_once(':').unwrap_or((rest, ""));
    if model.is_empty() || (text.contains('/') && id.is_empty()) {
        return Err("write it as it is shown, such as Nexus-TH/92:1".into());
    }
    Ok(SensorKey {
        model: model.into(),
        id: id.into(),
        channel: channel.into(),
    })
}

/// Shows every message until the time ends. Ctrl+C stops it, and what was saved stays.
pub async fn receive(
    client: &Client,
    bus: &str,
    request: SensorsRequest,
    json: bool,
) -> Result<Report, ApiError> {
    notice::acquire(client, bus).await?;
    if request.saved.is_empty() {
        eprintln!("note: nothing is saved. Name your sensors with --save, as they are shown here.");
    }
    let (_, mut stream) = client.radio_receive(bus, request).await?;
    loop {
        let record = tokio::select! {
            record = stream.next() => record?,
            _ = tokio::signal::ctrl_c() => {
                client.radio_stop(bus).await?;
                continue;
            }
        };
        match record {
            Some(StreamRecord::End { .. }) | None => break,
            Some(record) => {
                if let Some(report) = live(record)?
                    && !output::print_now(&report, json)
                {
                    client.radio_stop(bus).await?;
                }
            }
        }
    }
    let capture = client.radio_sensors(bus).await?;
    let good = capture.complete;
    output::print_now(&Report::Sensors(capture), json);
    Ok(Report::Ended(if good { Exit::Success } else { Exit::Bus }))
}

/// Shows the sensors that another computer saves.
pub async fn follow(
    bus: &str,
    mut stream: LiveStream,
    time: Option<Duration>,
    json: bool,
) -> Result<(), ApiError> {
    until(time, async || match stream.next().await? {
        Some(StreamRecord::End { reason }) => Err(ended(bus, &reason)),
        None => Ok(false),
        Some(record) => Ok(live(record)?.is_none_or(|report| output::print_now(&report, json))),
    })
    .await
}

/// What a record says, if it says something.
fn live(record: StreamRecord) -> Result<Option<Report>, ApiError> {
    match record {
        StreamRecord::Data { time_ns, data, .. } => {
            let message = RadioMessage::decode(&data).map_err(|error| {
                let message = format!("A message was not understood: {error}");
                let action = "Install the same version of the daemon and this program.";
                ApiError::new(ErrorCode::Internal, message, action)
            })?;
            Ok(Some(Report::Live {
                json: message_json(time_ns, &message),
                text: message_text(time_ns, &message),
            }))
        }
        StreamRecord::Loss(losses) => {
            eprintln!("warning: {} messages were not shown", losses.client);
            Ok(None)
        }
        _ => Ok(None),
    }
}

fn message_json(time_ns: u64, message: &RadioMessage) -> Value {
    let sensor = message.sensor.as_ref().map(|sensor| {
        json!({
            "name": key_text(&sensor.key),
            "key": sensor.key,
            "values": sensor.values,
            "battery": sensor.battery,
            "check": sensor.check,
            "saved": sensor.saved,
        })
    });
    json!({ "time_us": time_ns / 1000, "level_db": message.level_db, "sensor": sensor })
}

/// The time of this computer, or nothing if it is not valid.
pub fn clock(time_ns: u64) -> String {
    let time = jiff::Timestamp::from_nanosecond(i128::from(time_ns));
    let time = time.map(|time| time.to_zoned_datetime(jiff::tz::TimeZone::system()));
    time.map_or_else(
        |_| String::new(),
        |time| time.strftime("%H:%M:%S").to_string(),
    )
}

fn message_text(time_ns: u64, message: &RadioMessage) -> String {
    let time = clock(time_ns);
    let Some(sensor) = &message.sensor else {
        return format!("{time}  something that is not a sensor, such as a remote control\n");
    };
    let values = sensor.values.iter();
    let values = values.map(|value| format!("{} {}", value.name, value_text(value)));
    let mut text = format!(
        "{time}  {:<24}  {}",
        key_text(&sensor.key),
        values.collect::<Vec<_>>().join(", ")
    );
    text.push_str(&match sensor.battery {
        None => ", battery not reported".into(),
        Some(level) if level >= 0.995 => ", battery good".into(),
        Some(level) if level <= 0.005 => ", battery low".into(),
        Some(level) => format!(", battery {:.0} %", level * 100.0),
    });
    if sensor.check.is_none() {
        text.push_str("  (unverified)");
    }
    if sensor.saved {
        text.push_str("  [saved]");
    }
    text.push('\n');
    text
}

pub fn capture_json(capture: &SensorsCapture) -> Value {
    let known = |text: &str| (!text.is_empty()).then(|| text.to_owned());
    let request = &capture.request;
    json!({
        "session": capture.session,
        "file": known(&capture.file),
        "receiver": receiver_json(&capture.receiver),
        "frequency_hz": request.frequency_hz,
        "gain_db": (!request.automatic_gain).then(|| f64::from(request.gain_tenths) / 10.0),
        "seconds": request.seconds,
        "chosen": request.saved,
        "complete": capture.complete,
        "sensors": capture.sensors,
        "saved": capture.saved,
        "not_chosen": capture.not_chosen,
        "others": capture.others,
        "not_understood": capture.not_understood,
        "not_stored": capture.not_stored,
        "sha256": known(&capture.sha256),
        "problem": known(&capture.problem),
        "action": known(&capture.action),
    })
}

pub fn capture_text(capture: &SensorsCapture) -> String {
    let state = if capture.complete { "" } else { "INCOMPLETE: " };
    let hertz = megahertz(capture.request.frequency_hz);
    let mut text = format!("\n{state}{} messages saved from {hertz}.\n", capture.saved);
    if !capture.problem.is_empty() {
        // Writing to a `String` cannot fail.
        let _ = writeln!(text, "{}. {}", capture.problem, capture.action);
    }
    let heard = capture.saved + capture.not_chosen + capture.others;
    if heard == 0 {
        text.push_str(
            "Nothing was heard. Many sensors transmit only every few minutes, so this does not \
             mean that they are off.\n",
        );
    }
    for (count, what) in [
        (capture.not_chosen, "of sensors that you did not choose"),
        (capture.others, "of something that is not a sensor"),
        (capture.not_understood, "not understood and discarded"),
        (capture.not_stored, "that did not reach the disk"),
    ] {
        if count > 0 {
            let _ = writeln!(text, "{count} more {what}.");
        }
    }
    if !capture.receiver.is_range_known() {
        text.push_str("It is not known whether this tuner reaches this frequency.\n");
    }
    let chosen = capture.request.saved.iter();
    for key in chosen.filter(|key| capture.sensors.iter().all(|own| own.key != **key)) {
        let _ = writeln!(text, "{} was not heard since you chose it.", key_text(key));
    }
    for sensor in &capture.sensors {
        let _ = writeln!(
            text,
            "\n{}  {} messages",
            key_text(&sensor.key),
            sensor.messages
        );
        let limits = sensor
            .last
            .iter()
            .zip(sensor.lowest.iter().zip(&sensor.highest));
        for (last, (lowest, highest)) in limits {
            let _ = writeln!(
                text,
                "  {:<16} last {}, from {} to {}",
                last.name,
                value_text(last),
                value_text(lowest),
                value_text(highest)
            );
        }
        if sensor.unverified > 0 {
            let _ = writeln!(
                text,
                "  {} without a check, so nothing proves that their values arrived well",
                sensor.unverified
            );
        }
    }
    if !capture.file.is_empty() {
        let _ = writeln!(
            text,
            "\nFile     {} of the session {}\nSHA-256  {}",
            capture.file, capture.session, capture.sha256
        );
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sensor_is_read_as_it_is_shown() {
        for text in ["Nexus-TH/92:1", "Acme/b7", "Acme"] {
            assert_eq!(key_text(&key(text).expect("it is valid")), text);
        }
        for text in ["", "/92", "Acme/", "Acme/:1"] {
            assert!(key(text).is_err(), "{text}");
        }
    }

    #[test]
    fn a_silent_sensor_is_not_called_off() {
        let mut capture = SensorsCapture {
            complete: true,
            ..SensorsCapture::default()
        };
        capture.request.saved = vec![key("Nexus-TH/92:1").expect("it is valid")];
        let text = capture_text(&capture);
        assert!(text.contains("does not mean that they are off"), "{text}");
        assert!(text.contains("Nexus-TH/92:1 was not heard since"), "{text}");
    }
}
