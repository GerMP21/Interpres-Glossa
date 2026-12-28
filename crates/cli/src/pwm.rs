// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The `pwm` commands.

use std::time::Duration;

use clap::{ArgGroup, Args, Subcommand};
use interpres_client::{ApiError, Client, ErrorCode, PwmChannel, PwmSignal};
use interpres_common::pwm::{self, SLEEP_WARNING, Wanted, signal_text};

use crate::{
    agent::Agent,
    gpio::keep,
    i2c::{declare, millivolts},
    notice,
    output::{self, Report},
    script::confirm,
};

#[derive(Subcommand)]
pub enum Pwm {
    /// List the channels with their pins, and the signals of this program.
    Show {
        /// Bus from `bridges`, such as `pico-e660/pwm`.
        bus: String,
    },
    /// Show the signal that the bridge would make, without making it.
    Round {
        /// Bus from `bridges`, such as `pico-e660/pwm`.
        bus: String,
        /// Number of the channel, from 0.
        channel: u32,
        #[command(flatten)]
        shape: Shape,
    },
    /// Make a signal, after a confirmation, until this command ends.
    Set {
        /// Bus from `bridges`, such as `pico-e660/pwm`.
        bus: String,
        /// Number of the channel, from 0.
        channel: u32,
        #[command(flatten)]
        shape: Shape,
        /// Voltage of the circuit: 3.3 or 5.
        #[arg(long, value_parser = millivolts)]
        voltage: Option<u32>,
        /// Seconds to keep it. Without this, until Ctrl+C.
        #[arg(long, value_name = "SECONDS", value_parser = crate::gpio::seconds)]
        hold: Option<Duration>,
        /// Accept the values that the bridge can make without asking.
        #[arg(long)]
        yes: bool,
    },
}

/// The two ways to describe a signal.
#[derive(Args)]
#[command(group(ArgGroup::new("repetition").required(true)), group(ArgGroup::new("high").required(true)))]
pub struct Shape {
    /// Time between two pulses, such as `20ms`.
    #[arg(long, value_name = "TIME", group = "repetition", value_parser = pwm::parse_time)]
    period: Option<u64>,
    /// Pulses in each second, such as `50`.
    #[arg(long, value_name = "HERTZ", group = "repetition", value_parser = pwm::parse_frequency)]
    frequency: Option<u64>,
    /// Time that the pin is high in each period, such as `1.5ms`.
    #[arg(long, value_name = "TIME", group = "high", value_parser = pwm::parse_time)]
    pulse: Option<u64>,
    /// Part of the period that the pin is high, such as `7.5`.
    #[arg(long, value_name = "PERCENT", group = "high")]
    duty: Option<String>,
}

impl Shape {
    fn wanted(&self) -> Result<Wanted, ApiError> {
        let period_ns = self.period.or(self.frequency).unwrap_or_default();
        let pulse_ns = match (&self.pulse, &self.duty) {
            (Some(pulse), _) => *pulse,
            (None, duty) => {
                let duty = duty.as_deref().unwrap_or_default();
                pwm::parse_duty(duty, period_ns).map_err(|reason| {
                    let message = format!("`--duty {duty}`: {reason}");
                    ApiError::new(ErrorCode::Unsupported, message, "Such as `--duty 7.5`.")
                })?
            }
        };
        Ok(Wanted {
            period_ns,
            pulse_ns,
        })
    }
}

pub async fn execute(client: &Client, command: &Pwm, json: bool) -> Result<Report, ApiError> {
    match command {
        Pwm::Show { bus } => {
            notice::acquire(client, bus).await?;
            Ok(Report::PwmChannels(client.pwm_describe(bus).await?))
        }
        Pwm::Round {
            bus,
            channel,
            shape,
        } => {
            let wanted = shape.wanted()?;
            notice::acquire(client, bus).await?;
            let seen = client.pwm_round(bus, *channel, wanted.period_ns, wanted.pulse_ns);
            Ok(Report::PwmRounded(seen.await?))
        }
        Pwm::Set {
            bus,
            channel,
            shape,
            voltage,
            hold: time,
            yes,
        } => {
            let wanted = shape.wanted()?;
            notice::acquire(client, bus).await?;
            declare(client, bus, *voltage).await?;
            let seen = client.pwm_round(bus, *channel, wanted.period_ns, wanted.pulse_ns);
            let seen = seen.await?;
            eprintln!(
                "Channel {channel} of {bus} will make {}.\n{SLEEP_WARNING}",
                signal_text(seen.period_ns, seen.pulse_ns)
            );
            if !yes {
                confirm(
                    "Turn it on?",
                    "The signal was not accepted. Nothing was sent to the pin",
                    "Review it, and answer `y` or add `--yes`.",
                )
                .await?;
            }
            let agent = Agent::start();
            let changes = client.watch().await?;
            let made = pwm::turn_on(client, bus, wanted, seen).await?;
            drop(agent);
            output::print_now(&Report::PwmHeld(made), json);
            keep(client, bus, changes, *time).await?;
            Ok(Report::PwmReleased { channel: *channel })
        }
    }
}

pub fn channels_text(channels: &[PwmChannel]) -> String {
    let line = |own: &PwmChannel| {
        let shared: Vec<_> = own.shares_period_with.iter().map(u32::to_string).collect();
        let shared = if shared.is_empty() {
            String::new()
        } else {
            format!(", with the same period as channel {}", shared.join(" and "))
        };
        let state = if own.on {
            signal_text(own.period_ns, own.pulse_ns)
        } else {
            "off".into()
        };
        format!("{}  {}{shared}: {state}\n", own.channel, own.pin)
    };
    channels.iter().map(line).collect()
}

pub fn rounded_text(signal: &PwmSignal) -> String {
    format!(
        "The bridge would make {}. Its driver says it, and nobody measured it.\n",
        signal_text(signal.period_ns, signal.pulse_ns)
    )
}

pub fn held_text(signal: &PwmSignal) -> String {
    format!(
        "Channel {} makes {}, as its driver says. Press Ctrl+C to stop it.\n",
        signal.channel,
        signal_text(signal.period_ns, signal.pulse_ns)
    )
}

/// A step of a script or a line of the interactive mode.
pub fn signal_line(signal: &PwmSignal) -> String {
    format!(
        "Channel {} makes {}, as its driver says. It stops with `release` or with the bus.\n",
        signal.channel,
        signal_text(signal.period_ns, signal.pulse_ns)
    )
}
