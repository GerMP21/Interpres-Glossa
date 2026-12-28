// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! How PWM signals are written and shown. The daemon and the kernel use nanoseconds.

use interpres_client::{ApiError, PwmSignal};

/// What everybody who turns on a signal must know.
pub const SLEEP_WARNING: &str = "It goes on while the computer sleeps, if the USB port keeps its \
                                 power. It stops when the program that asked for it ends.";

const SECOND: f64 = 1e9;

/// What was asked, in nanoseconds.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Wanted {
    pub period_ns: u64,
    pub pulse_ns: u64,
}

/// A time such as `1.5ms`, with a unit.
///
/// # Errors
///
/// Says what is wrong.
pub fn parse_time(text: &str) -> Result<u64, String> {
    let units = [
        ("ns", 1.0),
        ("us", 1e3),
        ("µs", 1e3),
        ("ms", 1e6),
        ("s", SECOND),
    ];
    let mut known = units.iter();
    let found = known.find_map(|(unit, size)| Some((text.strip_suffix(unit)?, size)));
    let (number, size) = found.ok_or("it needs a unit: `ns`, `us`, `ms` or `s`")?;
    whole(positive(number)? * size)
}

/// A frequency in hertz, such as `50` or `1.5`, as a period.
///
/// # Errors
///
/// Says what is wrong.
pub fn parse_frequency(text: &str) -> Result<u64, String> {
    whole(SECOND / positive(text.strip_suffix("Hz").unwrap_or(text))?)
}

/// A part of the period, such as `7.5` or `7.5%`, as a pulse.
///
/// # Errors
///
/// Says what is wrong.
pub fn parse_duty(text: &str, period_ns: u64) -> Result<u64, String> {
    let percent = positive(text.strip_suffix('%').unwrap_or(text))?;
    if percent > 100.0 {
        return Err("it is a percentage, from 0 to 100".into());
    }
    whole(period_ns as f64 * percent / 100.0)
}

fn positive(text: &str) -> Result<f64, String> {
    // Neither `inf` nor `1e9`, which nobody writes on purpose.
    let digits = text.bytes().all(|own| own.is_ascii_digit() || own == b'.');
    let number = text.parse().ok().filter(|_| digits);
    let number: f64 = number.ok_or_else(|| format!("`{text}` is not a number"))?;
    if number > 0.0 {
        Ok(number)
    } else {
        Err("it must be more than 0".into())
    }
}

fn whole(ns: f64) -> Result<u64, String> {
    // Far beyond what any bridge makes, and exact.
    if ns.round() < 1.0 || ns > 1e15 {
        return Err("it is out of range".into());
    }
    Ok(ns.round() as u64)
}

/// A time with every digit, such as `19.99996 ms`.
#[must_use]
pub fn time_text(ns: u64) -> String {
    let (size, unit) = match ns {
        0..1_000 => return format!("{ns} ns"),
        1_000..1_000_000 => (1_000, "µs"),
        1_000_000..1_000_000_000 => (1_000_000, "ms"),
        _ => (1_000_000_000_u64, "s"),
    };
    let digits = size.ilog10() as usize;
    let text = format!("{}.{:0digits$}", ns / size, ns % size);
    format!("{} {unit}", trimmed(&text))
}

fn trimmed(text: &str) -> &str {
    text.trim_end_matches('0').trim_end_matches('.')
}

/// The frequency of a period, with six digits.
#[must_use]
pub fn frequency_text(period_ns: u64) -> String {
    let hz = SECOND / period_ns.max(1) as f64;
    let (number, unit) = match hz {
        1e6.. => (hz / 1e6, "MHz"),
        1e3.. => (hz / 1e3, "kHz"),
        _ => (hz, "Hz"),
    };
    let decimals = match number {
        100.0.. => 3,
        10.0.. => 4,
        _ => 5,
    };
    format!("{} {unit}", trimmed(&format!("{number:.decimals$}")))
}

/// The part of the period that is high.
#[must_use]
pub fn duty_text(period_ns: u64, pulse_ns: u64) -> String {
    let percent = pulse_ns as f64 / period_ns.max(1) as f64 * 100.0;
    format!("{} %", trimmed(&format!("{percent:.4}")))
}

/// A signal in both ways: `1.5 ms every 20 ms (50 Hz, 7.5 %)`.
#[must_use]
pub fn signal_text(period_ns: u64, pulse_ns: u64) -> String {
    format!(
        "{} every {} ({}, {})",
        time_text(pulse_ns),
        time_text(period_ns),
        frequency_text(period_ns),
        duty_text(period_ns, pulse_ns)
    )
}

/// Asks for a signal only if the bridge still makes what the user saw.
///
/// # Errors
///
/// Passes on the errors of the daemon, or says that the answer is another one, after
/// releasing the channel.
pub async fn turn_on(
    client: &interpres_client::Client,
    bus: &str,
    wanted: Wanted,
    seen: PwmSignal,
) -> Result<PwmSignal, ApiError> {
    let Wanted {
        period_ns,
        pulse_ns,
    } = wanted;
    let made = client
        .pwm_set(bus, seen.channel, period_ns, pulse_ns)
        .await?;
    if made == seen {
        return Ok(made);
    }
    client.pwm_release(bus, seen.channel).await?;
    Err(ApiError::new(
        interpres_client::ErrorCode::BusFailure,
        "The bridge made another signal, and not the one that was shown, so it was turned off",
        "Try again, and look at the new values.",
    )
    .on_bus(bus))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_need_a_unit_and_keep_every_digit() {
        for (text, ns) in [
            ("20ms", 20_000_000),
            ("1.5ms", 1_500_000),
            ("1500us", 1_500_000),
            ("0.5µs", 500),
            ("20ns", 20),
            ("0.1s", 100_000_000),
        ] {
            assert_eq!(parse_time(text), Ok(ns), "{text}");
        }
        for text in [
            "20", "ms", "-1ms", "0ms", "1e3ms", "infs", "0.1ns", "1 ms", "",
        ] {
            assert!(parse_time(text).is_err(), "{text}");
        }
        assert_eq!(parse_frequency("50"), Ok(20_000_000));
        assert_eq!(parse_frequency("50Hz"), Ok(20_000_000));
        assert!(parse_frequency("0").is_err());
        assert_eq!(parse_duty("7.5", 20_000_000), Ok(1_500_000));
        assert_eq!(parse_duty("100%", 20_000_000), Ok(20_000_000));
        assert!(parse_duty("101", 20_000_000).is_err());
    }

    #[test]
    fn a_signal_is_shown_in_both_ways() {
        for (period, pulse, text) in [
            (20_000_000, 1_500_000, "1.5 ms every 20 ms (50 Hz, 7.5 %)"),
            (
                19_999_960,
                1_499_780,
                "1.49978 ms every 19.99996 ms (50.0001 Hz, 7.4989 %)",
            ),
            (1_000, 250, "250 ns every 1 µs (1 MHz, 25 %)"),
            (1_000_000_000, 1_000_000_000, "1 s every 1 s (1 Hz, 100 %)"),
        ] {
            assert_eq!(signal_text(period, pulse), text);
        }
    }
}
