// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The `radio` commands.

use std::{
    fmt::Write as _,
    io::{self, IsTerminal as _},
    time::Duration,
};

use clap::Subcommand;
use interpres_client::{
    ApiError, Client, ErrorCode, LiveStream, RadioReceiver, SensorKey, SensorsRequest,
    SpectrumCapture, SpectrumRequest, SpectrumSweep, StreamRecord,
};
use interpres_common::spectrum::{megahertz, rounded, usual_step};
use serde_json::{Value, json};

use crate::{
    can::ended,
    logic::with_unit,
    notice,
    output::{self, Exit, Report},
    sensors,
    uart::until,
};

#[derive(Subcommand)]
pub enum Radio {
    /// Show the tuner of a receiver, the frequencies that it reaches and its gains.
    Show {
        /// Bus from `bridges`, such as `rtlsdr-00000001/radio`.
        bus: String,
    },
    /// Measure the levels of a range to the session, and show what stood out.
    Spectrum {
        /// Bus from `bridges`, such as `rtlsdr-00000001/radio`.
        bus: String,
        /// Start of the range, such as 433M or 433.5M.
        #[arg(long, value_parser = frequency)]
        from: u64,
        /// End of the range. It can be up to 100 MHz wide.
        #[arg(long, value_parser = frequency)]
        to: u64,
        /// Distance between two levels, such as 10k. Without it, 400 parts of the range.
        #[arg(long, value_parser = frequency)]
        step: Option<u64>,
        /// Gain in dB from `radio show`, or `auto`. Without it, the highest one.
        #[arg(long, value_parser = gain, allow_hyphen_values = true)]
        gain: Option<Gain>,
        /// How long, such as 30s or 5m, up to 60m.
        #[arg(long, value_parser = duration, default_value = "10s")]
        time: u32,
    },
    /// Read thermometers, weather stations, tires and other sensors of 433 or 915 MHz.
    /// Only the ones that you name with `--save` go to the session.
    Sensors {
        /// Bus from `bridges`, such as `rtlsdr-00000001/radio`.
        bus: String,
        /// Frequency in the center, such as 433.92M, 868.3M or 915M.
        #[arg(long, value_parser = frequency, default_value = "433.92M")]
        frequency: u64,
        /// Sensor to save, as it is shown: `MODEL`, `MODEL/ID` or `MODEL/ID:CHANNEL`. It
        /// can be repeated.
        #[arg(long, value_parser = sensors::key)]
        save: Vec<SensorKey>,
        /// Gain in dB from `radio show`, or `auto`.
        #[arg(long, value_parser = gain, allow_hyphen_values = true, default_value = "auto")]
        gain: Gain,
        /// How long, such as 5m or 2h, up to 24h.
        #[arg(long, value_parser = duration, default_value = "5m")]
        time: u32,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Gain {
    Automatic,
    Tenths(i32),
}

/// Reads hertz with a unit and up to six decimals.
fn frequency(text: &str) -> Result<u64, String> {
    let help = "write a frequency with k or M, such as 433.92M";
    let (number, size) = match text.char_indices().last() {
        Some((at, 'M')) => (&text[..at], 1_000_000),
        Some((at, 'k')) => (&text[..at], 1000),
        _ => (text, 1_u64),
    };
    let (whole, decimals) = number.split_once('.').unwrap_or((number, "0"));
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    if !digits(whole) || !digits(decimals) || decimals.len() > 6 {
        return Err(help.into());
    }
    let part = |text: &str| text.parse::<u64>().map_err(|_| help.to_owned());
    let scale = 10_u64.pow(decimals.len() as u32);
    let hertz = part(whole)?.checked_mul(size);
    let hertz = hertz.and_then(|hz| hz.checked_add(part(decimals).ok()? * size / scale));
    hertz.filter(|hz| *hz > 0).ok_or_else(|| help.into())
}

fn gain(text: &str) -> Result<Gain, String> {
    if text == "auto" {
        return Ok(Gain::Automatic);
    }
    let gain = text.parse::<f64>().ok().filter(|gain| gain.abs() < 1000.0);
    let gain = gain.ok_or("write a gain of `radio show`, such as 19.7, or `auto`")?;
    Ok(Gain::Tenths((gain * 10.0).round() as i32))
}

pub fn duration(text: &str) -> Result<u32, String> {
    let units = [("s", 1), ("m", 60), ("h", 3600)];
    let seconds = with_unit(text, &units, "write a number with s, m or h, such as 30s")?;
    u32::try_from(seconds).map_err(|_| "it is out of range".into())
}

pub async fn execute(client: &Client, command: &Radio, json: bool) -> Result<Report, ApiError> {
    let (bus, request, gain) = match command {
        Radio::Show { bus } => {
            notice::acquire(client, bus).await?;
            return Ok(Report::Radio(client.radio_describe(bus).await?));
        }
        Radio::Sensors {
            bus,
            frequency,
            save,
            gain,
            time,
        } => {
            let request = SensorsRequest {
                frequency_hz: *frequency,
                automatic_gain: *gain == Gain::Automatic,
                gain_tenths: match gain {
                    Gain::Automatic => 0,
                    Gain::Tenths(tenths) => *tenths,
                },
                seconds: *time,
                saved: save.clone(),
            };
            return sensors::receive(client, bus, request, json).await;
        }
        Radio::Spectrum {
            bus,
            from,
            to,
            step,
            gain,
            time,
        } => {
            // The daemon says which ones it accepts.
            let request = SpectrumRequest {
                low_hz: *from,
                high_hz: *to,
                step_hz: u32::try_from(step.unwrap_or(usual_step(*from, *to).into()))
                    .unwrap_or(u32::MAX),
                seconds: *time,
                ..SpectrumRequest::default()
            };
            (bus, request, *gain)
        }
    };
    notice::acquire(client, bus).await?;
    let gain = match gain {
        Some(gain) => gain,
        None => {
            let gains = client.radio_describe(bus).await?.gains_tenths;
            let highest = gains.into_iter().max();
            highest.map_or(Gain::Automatic, Gain::Tenths)
        }
    };
    let request = match gain {
        Gain::Automatic => SpectrumRequest {
            automatic_gain: true,
            ..request
        },
        Gain::Tenths(gain_tenths) => SpectrumRequest {
            gain_tenths,
            ..request
        },
    };
    let (_, stream) = client.radio_capture(bus, request).await?;
    wait(client, bus, stream).await?;
    let capture = client.radio_result(bus).await?;
    let good = capture.complete;
    output::print_now(&Report::Spectrum(capture), json);
    Ok(Report::Ended(if good { Exit::Success } else { Exit::Bus }))
}

/// Waits for the end of a capture and shows how it goes. Ctrl+C stops it, and what was
/// measured stays.
async fn wait(client: &Client, bus: &str, mut stream: LiveStream) -> Result<(), ApiError> {
    let shown = io::stderr().is_terminal();
    let mut started = false;
    loop {
        let record = tokio::select! {
            record = stream.next() => record?,
            _ = tokio::signal::ctrl_c() => {
                client.radio_stop(bus).await?;
                continue;
            }
        };
        match record {
            Some(StreamRecord::Data { data, .. }) if shown => {
                started = true;
                // The spaces clear what a longer line left.
                eprint!("\r{:<70}", sweep_text(&sweep(&data)?));
            }
            Some(StreamRecord::End { .. }) | None => break,
            Some(_) => {}
        }
    }
    if started {
        eprintln!();
    }
    Ok(())
}

fn sweep(data: &[u8]) -> Result<SpectrumSweep, ApiError> {
    SpectrumSweep::decode(data).map_err(|error| {
        let message = format!("A sweep was not understood: {error}");
        let action = "Install the same version of the daemon and this program.";
        ApiError::new(ErrorCode::Internal, message, action)
    })
}

fn sweep_text(sweep: &SpectrumSweep) -> String {
    let certain = sweep.levels().filter(|(_, _, doubtful)| !doubtful);
    let strongest = certain.max_by(|a, b| a.1.total_cmp(&b.1));
    let (hz, level, _) = strongest.unwrap_or_default();
    format!(
        "Sweep {}  strongest {} at {level:.1} dB",
        sweep.number,
        megahertz(hz)
    )
}

/// Shows the spectrum that another computer measures.
pub async fn follow(
    bus: &str,
    mut stream: LiveStream,
    time: Option<Duration>,
    json: bool,
) -> Result<(), ApiError> {
    until(time, async || {
        let record = match stream.next().await? {
            Some(StreamRecord::Data { time_ns, data, .. }) => {
                let sweep = sweep(&data)?;
                Report::Live {
                    json: sweep_json(time_ns, &sweep),
                    text: format!("{}\n", sweep_text(&sweep)),
                }
            }
            Some(StreamRecord::Loss(losses)) => {
                eprintln!("warning: {} sweeps were not shown", losses.client);
                return Ok(true);
            }
            Some(StreamRecord::End { reason }) => {
                return Err(ended(bus, &reason));
            }
            Some(_) => return Ok(true),
            None => return Ok(false),
        };
        Ok(output::print_now(&record, json))
    })
    .await
}

fn sweep_json(time_ns: u64, sweep: &SpectrumSweep) -> Value {
    let parts = sweep.parts.iter().map(|part| {
        let levels = part.levels.iter().map(|level| rounded(*level));
        json!({
            "low_hz": part.low_hz,
            "step_hz": part.step_hz,
            "samples": part.samples,
            "levels_db": levels.collect::<Vec<_>>(),
        })
    });
    json!({
        "time_us": time_ns / 1000,
        "sweep": sweep.number,
        "parts": parts.collect::<Vec<_>>(),
    })
}

fn ranges_text(receiver: &RadioReceiver) -> String {
    let ranges = receiver.ranges_hz.iter();
    let ranges = ranges.map(|(low, high)| format!("{} to {}", megahertz(*low), megahertz(*high)));
    ranges.collect::<Vec<_>>().join(" and ")
}

fn decibels(tenths: i32) -> f64 {
    f64::from(tenths) / 10.0
}

pub fn receiver_json(receiver: &RadioReceiver) -> Value {
    let ranges = receiver.ranges_hz.iter();
    let ranges = ranges.map(|(low, high)| json!({ "low_hz": low, "high_hz": high }));
    let gains = receiver.gains_tenths.iter().copied().map(decibels);
    json!({
        "tuner": receiver.tuner,
        "typical_ranges": receiver.is_range_known().then(|| ranges.collect::<Vec<_>>()),
        "gains_db": gains.collect::<Vec<_>>(),
        "program": receiver.program,
        "program_sha256": receiver.program_sha256,
    })
}

pub fn receiver_text(receiver: &RadioReceiver) -> String {
    let range = if receiver.is_range_known() {
        format!("{}, usually", ranges_text(receiver))
    } else {
        "unknown for this tuner".into()
    };
    let gains = receiver.gains_tenths.iter();
    let gains: Vec<_> = gains.map(|g| format!("{:.1}", decibels(*g))).collect();
    format!(
        "Tuner    {}\nReaches  {range}\nGains    {} dB\nProgram  {}\n",
        receiver.tuner,
        gains.join(", "),
        receiver.program
    )
}

pub fn capture_json(capture: &SpectrumCapture) -> Value {
    let known = |text: &str| (!text.is_empty()).then(|| text.to_owned());
    let request = &capture.request;
    let peaks = capture
        .peaks
        .iter()
        .map(|peak| json!({ "hz": peak.hz, "level_db": peak.level_db, "doubtful": peak.doubtful }));
    json!({
        "session": capture.session,
        "file": known(&capture.file),
        "receiver": receiver_json(&capture.receiver),
        "low_hz": request.low_hz,
        "high_hz": request.high_hz,
        "step_hz": request.step_hz,
        "gain_db": (!request.automatic_gain).then(|| decibels(request.gain_tenths)),
        "seconds": request.seconds,
        "complete": capture.complete,
        "sweeps": capture.sweeps,
        "cut": capture.cut,
        "not_stored": capture.not_stored,
        "calibrated": false,
        "floor_db": (capture.sweeps > 1).then_some(capture.floor_db),
        "peaks": peaks.collect::<Vec<_>>(),
        "sha256": known(&capture.sha256),
        "problem": known(&capture.problem),
        "action": known(&capture.action),
    })
}

pub fn capture_text(capture: &SpectrumCapture) -> String {
    let request = &capture.request;
    let mut text = format!(
        "{} to {} with the tuner {}, ",
        megahertz(request.low_hz),
        megahertz(request.high_hz),
        capture.receiver.tuner
    );
    // Writing to a `String` cannot fail.
    let _ = if request.automatic_gain {
        writeln!(
            text,
            "automatic gain.\nIts levels cannot be compared with those of another capture."
        )
    } else {
        writeln!(text, "gain {:.1} dB.", decibels(request.gain_tenths))
    };
    if !capture.receiver.is_range_known() {
        text.push_str("It is not known whether this tuner reaches these frequencies.\n");
    }
    let state = if capture.complete { "" } else { "INCOMPLETE: " };
    let _ = writeln!(text, "{state}{} sweeps.", capture.sweeps);
    for (count, what) in [
        (capture.cut, "were cut and discarded"),
        (capture.not_stored, "did not reach the disk"),
    ] {
        if count > 0 {
            let _ = writeln!(text, "{count} more {what}.");
        }
    }
    if !capture.problem.is_empty() {
        let _ = writeln!(text, "{}. {}", capture.problem, capture.action);
    }
    if capture.sweeps < 2 {
        text.push_str("There are no levels to compare: the first sweep does not count.\n");
    } else if capture.peaks.is_empty() {
        text.push_str("\nNo signal was observed. A short or weak one can be missed.\n");
    } else {
        text.push_str("\nFrequency        Highest level\n");
        for peak in &capture.peaks {
            let doubt = if peak.doubtful { "  (?)" } else { "" };
            let level = format!("{:.1} dB", peak.level_db);
            let line = format!("{:<15}  {level:>9}{doubt}", megahertz(peak.hz));
            let _ = writeln!(text, "{line}");
        }
        let _ = writeln!(text, "{:<15}  {:>6.1} dB", "Usual level", capture.floor_db);
        if capture.peaks.iter().any(|peak| peak.doubtful) {
            text.push_str(
                "(?) The receiver itself can have produced it. Measure again with a range that \
                 starts a little higher: a real signal stays at its frequency.\n",
            );
        }
        text.push_str("A short or weak signal can be missed.\n");
    }
    text.push_str("The levels are relative and not calibrated.\n");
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
    fn frequencies_gains_and_times_are_understood() {
        assert_eq!(frequency("433M"), Ok(433_000_000));
        assert_eq!(frequency("433.92M"), Ok(433_920_000));
        assert_eq!(frequency("12.5k"), Ok(12_500));
        assert_eq!(frequency("433920000"), Ok(433_920_000));
        for text in [
            "",
            "M",
            "0",
            "-1M",
            "4.M",
            "1G",
            "1.1234567M",
            "99999999999999999M",
            "é",
        ] {
            assert!(frequency(text).is_err(), "{text}");
        }
        assert_eq!(gain("auto"), Ok(Gain::Automatic));
        assert_eq!(gain("-9.9"), Ok(Gain::Tenths(-99)));
        assert!(gain("high").is_err() && gain("nan").is_err());
        assert_eq!(duration("5m"), Ok(300));
        assert!(duration("10").is_err());
    }

    #[test]
    fn silence_is_not_claimed() {
        let capture = SpectrumCapture {
            sweeps: 5,
            complete: true,
            ..SpectrumCapture::default()
        };
        let text = capture_text(&capture);
        assert!(text.contains("No signal was observed. A short"), "{text}");
        assert!(text.contains("not calibrated") && !text.contains("dBm"));
        assert!(text.contains("It is not known whether"), "{text}");
    }
}
