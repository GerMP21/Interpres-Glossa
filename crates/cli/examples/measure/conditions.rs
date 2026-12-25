// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What the computer was like, since it changes the results.

use std::{fs, path::Path, thread, time::Duration};

use serde::Serialize;

/// Part of the processors that other programs can use before a result means nothing.
pub const HIGHEST_LOAD: f64 = 0.25;

#[derive(Clone, Debug, Serialize)]
pub struct Conditions {
    pub kernel: String,
    pub processor: String,
    pub power_profile: String,
    pub governor: String,
    /// `online`, `battery` or `unknown`.
    pub power: String,
    /// Part of the processors in use just before, from 0 to 1.
    pub load: f64,
}

fn text(path: impl AsRef<Path>) -> String {
    let text = fs::read_to_string(path).unwrap_or_default();
    match text.trim() {
        "" => "unknown".into(),
        text => text.into(),
    }
}

/// Time that the processors worked and time that passed, in the units of the kernel.
fn processor_time(stat: &str) -> Option<(u64, u64)> {
    let line = stat.lines().next()?.strip_prefix("cpu ")?;
    let times: Vec<u64> = line
        .split_whitespace()
        .take(8)
        .map(|time| time.parse().ok())
        .collect::<Option<_>>()?;
    let total = times.iter().sum();
    // Neither doing nothing nor waiting for a disk.
    let idle = times.get(3)? + times.get(4)?;
    Some((total - idle, total))
}

/// Part of the processors that was in use between two readings of `/proc/stat`.
#[must_use]
pub fn load_between(before: &str, after: &str) -> Option<f64> {
    let (busy, total) = processor_time(before)?;
    let (busy_after, total_after) = processor_time(after)?;
    let passed = total_after
        .checked_sub(total)
        .filter(|passed| *passed > 0)?;
    #[expect(clippy::cast_precision_loss, reason = "they are small")]
    let load = busy_after.saturating_sub(busy) as f64 / passed as f64;
    Some(load)
}

/// Fails if other programs use so much that the result would describe them.
pub fn accept(load: Option<f64>) -> Result<f64, String> {
    match load {
        Some(load) if load <= HIGHEST_LOAD => Ok(load),
        Some(load) => Err(format!(
            "other programs use {:.0} % of the processors and the most accepted is {:.0} %; \
             close them and measure again",
            load * 100.0,
            HIGHEST_LOAD * 100.0
        )),
        None => Err("the load of the computer is unknown, so nothing was measured".into()),
    }
}

/// Watches the computer for a time and describes it.
pub fn check(watch: Duration) -> Result<Conditions, String> {
    let before = text("/proc/stat");
    thread::sleep(watch);
    let load = accept(load_between(&before, &text("/proc/stat")))?;
    let processor = text("/proc/cpuinfo")
        .lines()
        .find_map(|line| line.strip_prefix("model name")?.split_once(": "))
        .map_or_else(|| "unknown".into(), |(_, name)| name.to_owned());
    let supplies = fs::read_dir("/sys/class/power_supply")
        .into_iter()
        .flatten();
    let power = supplies
        .flatten()
        .filter(|supply| text(supply.path().join("type")) == "Mains")
        .map(|supply| text(supply.path().join("online")))
        .next()
        .map_or(
            "unknown",
            |online| if online == "1" { "online" } else { "battery" },
        );
    Ok(Conditions {
        kernel: text("/proc/sys/kernel/osrelease"),
        processor,
        power_profile: text("/sys/firmware/acpi/platform_profile"),
        governor: text("/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor"),
        power: power.into(),
        load,
    })
}
