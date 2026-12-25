// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The `flash` commands. None of them erases or programs.

use std::{
    fmt::Write as _,
    io::{self, IsTerminal as _},
    time::Duration,
};

use clap::{Args, Subcommand};
use interpres_client::{
    ApiError, CapacitySource, Client, FlashComparison, FlashDump, FlashDumpRequest, FlashIdentity,
    FlashSettings, SfdpState,
};

use crate::{
    agent::Agent,
    i2c::{declare, millivolts},
    notice,
    output::{self, Exit, Report},
};

#[derive(Args)]
pub struct Connection {
    /// Bus from `bridges`, such as `ch341a-usb1-3/spi`.
    bus: String,
    /// Voltage of the circuit: 3.3 or 5.
    #[arg(long, value_parser = millivolts)]
    voltage: Option<u32>,
    /// Highest clock in Hz. Without it, the one of the bridge.
    #[arg(long, value_name = "HZ", value_parser = clap::value_parser!(u32).range(1..))]
    clock: Option<u32>,
    /// Accept that you measured CS, CLK and MOSI and they are right for the chip.
    #[arg(long)]
    signals_checked: bool,
}

#[derive(Subcommand)]
pub enum Flash {
    /// Ask a flash memory which one it is, after a confirmation.
    Identify {
        #[command(flatten)]
        connection: Connection,
    },
    /// Copy a whole flash memory to the session, and read it again to compare.
    Dump {
        #[command(flatten)]
        connection: Connection,
        /// Capacity from the datasheet, such as 8M or 512K, if the memory is not known.
        #[arg(long, value_parser = bytes)]
        capacity: Option<u64>,
        /// Read it only once. A bad contact may go unnoticed.
        #[arg(long)]
        once: bool,
    },
}

/// A number of bytes, with K or M for 1024 and 1024 × 1024.
fn bytes(text: &str) -> Result<u64, String> {
    let (digits, unit) = match text.as_bytes().last() {
        Some(b'K') => (&text[..text.len() - 1], 1 << 10),
        Some(b'M') => (&text[..text.len() - 1], 1 << 20),
        _ => (text, 1),
    };
    let number: u64 = digits
        .parse()
        .map_err(|_| "write bytes, or use K or M, such as 8M")?;
    let bytes = number.checked_mul(unit).filter(|bytes| *bytes > 0);
    bytes.ok_or_else(|| "it is out of range".into())
}

pub async fn execute(client: &Client, command: &Flash, json: bool) -> Result<Report, ApiError> {
    let (Flash::Identify { connection } | Flash::Dump { connection, .. }) = command;
    let bus = connection.bus.as_str();
    notice::acquire(client, bus).await?;
    declare(client, bus, connection.voltage).await?;
    let settings = FlashSettings {
        clock_hz: connection.clock.unwrap_or_default(),
        signals_checked: connection.signals_checked,
    };
    let _agent = Agent::start(&client.name());
    let Flash::Dump { capacity, once, .. } = command else {
        return Ok(Report::Flash(client.flash_identify(bus, &settings).await?));
    };
    let request = FlashDumpRequest {
        settings,
        capacity: capacity.unwrap_or_default(),
        once: *once,
    };
    let dump = copy(client, bus, &request).await?;
    let good = dump.is_complete() && dump.comparison != FlashComparison::Different;
    output::print_now(&Report::FlashDump(dump), json);
    Ok(Report::Ended(if good { Exit::Success } else { Exit::Bus }))
}

/// Waits for a copy and shows how far it is. Ctrl+C stops it, and what was read stays.
async fn copy(
    client: &Client,
    bus: &str,
    request: &FlashDumpRequest,
) -> Result<FlashDump, ApiError> {
    let shown = io::stderr().is_terminal();
    let dump = client.flash_dump(bus, request);
    tokio::pin!(dump);
    let mut ticks = tokio::time::interval(Duration::from_millis(500));
    let mut started = false;
    let result = loop {
        tokio::select! {
            result = &mut dump => break result,
            _ = tokio::signal::ctrl_c() => client.flash_stop(bus).await?,
            _ = ticks.tick(), if shown => {
                let progress = client.flash_progress(bus).await?;
                let (what, done) = match progress.compared {
                    0 => ("Reading", progress.read),
                    compared => ("Comparing", compared),
                };
                // There is no capacity until the memory answers.
                if let Some(percent) = (done * 100).checked_div(progress.capacity) {
                    started = true;
                    eprint!("\r{what:<9} {percent:>3} %  {done} of {} bytes", progress.capacity);
                }
            }
        }
    };
    if started {
        eprintln!();
    }
    result
}

fn source(source: CapacitySource) -> &'static str {
    match source {
        CapacitySource::Sfdp => "the memory says it",
        CapacitySource::Datasheet => "from its datasheet",
        CapacitySource::User => "declared by you",
        CapacitySource::Unknown => "unknown",
    }
}

pub fn identity_text(identity: &FlashIdentity) -> String {
    let id: Vec<_> = identity
        .jedec_id
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let or_unknown = |text: &str| match text {
        "" => "not known".to_owned(),
        text => text.to_owned(),
    };
    let mut text = format!(
        "JEDEC ID      {}\nManufacturer  {}\nMemory        {}\nCapacity      ",
        id.join(" "),
        or_unknown(&identity.manufacturer),
        or_unknown(&identity.name),
    );
    // Writing to a `String` cannot fail.
    let _ = match identity.capacity {
        0 => writeln!(
            text,
            "not known. Give it to `flash dump` with `--capacity`."
        ),
        capacity => writeln!(
            text,
            "{capacity} bytes, {}",
            source(identity.capacity_source)
        ),
    };
    if identity.sfdp == SfdpState::Damaged {
        text.push_str("What the memory says about itself is not valid, so it was not used.\n");
    }
    if identity.capacity > 0 && identity.read_command == 0 {
        text.push_str("It does not say how to read all of it, so it cannot be copied.\n");
    }
    if identity.busy {
        text.push_str("It is erasing or programming, so another chip is using it.\n");
    }
    text
}

pub fn dump_text(dump: &FlashDump) -> String {
    let mut text = identity_text(&dump.identity);
    text.push('\n');
    let mut line = |line: String| {
        text.push_str(&line);
        text.push('\n');
    };
    if dump.capacity_source == CapacitySource::User {
        line(format!(
            "You declared {} bytes. If the memory has another capacity, the copy is wrong.",
            dump.capacity
        ));
    }
    if !dump.is_complete() {
        line(format!(
            "PARTIAL: {} of {} bytes are valid.",
            dump.valid_bytes, dump.capacity
        ));
    }
    match dump.comparison {
        FlashComparison::Identical => line("Verified: two readings were identical.".into()),
        FlashComparison::Different => line(format!(
            "UNRELIABLE: the second reading was different, for the first time at 0x{:x}, in {} \
             bytes. Check the contact and that nothing else uses the memory.",
            dump.first_difference, dump.different_bytes
        )),
        FlashComparison::NotDone if dump.is_complete() => {
            line("Not verified: a second reading was not completed.".into());
        }
        FlashComparison::NotDone => {}
    }
    if !dump.problem.is_empty() {
        line(format!("{}. {}", dump.problem, dump.action));
    }
    line(format!(
        "File     {} of the session {}",
        dump.file, dump.session
    ));
    line(format!("SHA-256  {}", dump.sha256));
    line(
        "To take it out: `interpres-cli session close` and `interpres-cli session export`.".into(),
    );
    text
}

#[cfg(test)]
mod tests {
    use super::bytes;

    #[test]
    fn capacities_can_have_a_unit() {
        assert_eq!(bytes("8M"), Ok(8 << 20));
        assert_eq!(bytes("512K"), Ok(512 << 10));
        assert_eq!(bytes("100"), Ok(100));
        for text in [
            "",
            "M",
            "0",
            "-1",
            "8MB",
            "1.5M",
            "99999999999999999M",
            "8é",
        ] {
            assert!(bytes(text).is_err(), "{text}");
        }
    }
}
