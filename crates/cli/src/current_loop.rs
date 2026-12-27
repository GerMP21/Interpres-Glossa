// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The `loop` commands: sensors of 4 to 20 mA.

use std::{fmt::Write as _, path::PathBuf, time::Duration};

use clap::{Args, Subcommand};
use interpres_client::{ApiError, Client, ErrorCode};
use interpres_common::{
    LoopInput, commands::reference, declare_loop, loop_certainty, loop_numbers, loop_source,
    loop_state, loop_warnings, read_loop_input, report::Language, unfit_text,
};
use interpres_decoders::current_loop::{Certain, Input, Loop, Span, sensors};
use serde_json::json;
use tokio::time::{MissedTickBehavior, interval};

use crate::{
    agent::Agent,
    i2c::{declare, millivolts},
    modbus::wrong,
    notice,
    output::{self, Report},
    sensors::clock,
    traffic::now_ns,
    uart::{seconds, until},
};

const SHORTEST: Duration = Duration::from_secs(1);

#[derive(Subcommand)]
pub enum CurrentLoop {
    /// Measure the current of a loop, over a resistor that you connected.
    Read {
        #[command(flatten)]
        which: Which,
        /// Repeat every so many seconds, at least 1, until Ctrl+C.
        #[arg(short, long, value_name = "SECONDS", value_parser = seconds)]
        every: Option<Duration>,
        /// Reference in volts that you measured, if the bridge does not report it.
        #[arg(long, value_name = "VOLTS", value_parser = reference)]
        reference: Option<u32>,
        /// Voltage of the circuit of an ADS1115, which needs a write to measure.
        #[arg(long, value_name = "VOLTS", value_parser = millivolts)]
        voltage: Option<u32>,
    },
    /// Correct what was declared, for the readings that the open session already has.
    /// It measures nothing.
    Correct {
        #[command(flatten)]
        which: Which,
    },
}

/// The loop, by its resistor or from a file.
#[derive(Args)]
pub struct Which {
    /// Bus from `bridges`, such as `mcp2221-0001/adc`.
    bus: String,
    /// Channel, such as `0`, or input of an ADS1115, such as `0x48:1`. With
    /// `--sensors`, name of one of them, or nothing for all.
    #[arg(required_unless_present = "sensors")]
    input: Option<String>,
    /// Resistor that the current goes through, in ohms. It is never assumed.
    #[arg(short, long, value_name = "OHMS", required_unless_present = "sensors")]
    resistor: Option<f64>,
    /// Tolerance of the resistor in percent. Without it, the uncertainty is not known.
    #[arg(short, long, value_name = "PERCENT")]
    tolerance: Option<f64>,
    /// Values of the sensor with 4 and 20 mA and its unit, such as `"0..10 bar"`.
    #[arg(long, value_name = "RANGE", value_parser = span, allow_hyphen_values = true)]
    range: Option<Span>,
    /// File with the sensors, their resistors and their inputs.
    #[arg(short, long, value_name = "FILE",
          conflicts_with_all = ["resistor", "tolerance", "range"])]
    sensors: Option<PathBuf>,
}

/// Reads `0..10 bar`.
fn span(text: &str) -> Result<Span, String> {
    let wrong = "it must be such as `0..10 bar`";
    let (low, rest) = text.trim().split_once("..").ok_or(wrong)?;
    let (high, unit) = rest.split_once(' ').unwrap_or((rest, ""));
    let number = |text: &str| text.trim().parse().map_err(|_| wrong.to_owned());
    Span::new(number(low)?, number(high)?, unit)
}

impl Which {
    fn loops(&self) -> Result<Vec<(LoopInput, Loop)>, String> {
        let Some(path) = &self.sensors else {
            let input = LoopInput::parse(self.input.as_deref().unwrap_or_default())?;
            let resistor = self.resistor.ok_or("the resistor is missing")?;
            let settings = Loop::new(resistor, self.tolerance)?;
            let span = self.range.clone();
            return Ok(vec![(input, Loop { span, ..settings })]);
        };
        let own = |error: String| format!("{}: {error}", path.display());
        let text = std::fs::read_to_string(path).map_err(|error| own(error.to_string()))?;
        let known = sensors(&text, |input| LoopInput::parse(input).map(|_| ())).map_err(own)?;
        let names: Vec<_> = known.iter().map(|own| own.settings.name.clone()).collect();
        let chosen = known
            .into_iter()
            .filter(|own| {
                self.input
                    .as_ref()
                    .is_none_or(|name| *name == own.settings.name)
            })
            .map(|sensor| Ok((LoopInput::parse(&sensor.input)?, sensor.settings)))
            .collect::<Result<Vec<_>, String>>()?;
        if chosen.is_empty() {
            return Err(own(format!("its sensors are {}", names.join(", "))));
        }
        Ok(chosen)
    }

    /// The loops, if this bus has all of their inputs.
    fn on_bus(&self) -> Result<Vec<(LoopInput, Loop)>, ApiError> {
        let loops = self.loops().map_err(wrong)?;
        for (input, _) in &loops {
            let protocol = match input {
                LoopInput::Channel(_) => "adc",
                LoopInput::Ads1115 { .. } => "i2c",
            };
            if self.bus.rsplit('/').next() != Some(protocol) {
                return Err(wrong(format!(
                    "The input {input} is of a bus that ends in /{protocol}, and this is {}",
                    self.bus
                )));
            }
        }
        Ok(loops)
    }
}

pub async fn execute(
    client: &Client,
    command: &CurrentLoop,
    json: bool,
) -> Result<Report, ApiError> {
    match command {
        CurrentLoop::Correct { which } => {
            let loops = which.on_bus()?;
            client.acquire(&which.bus).await?;
            for (input, settings) in &loops {
                declare_loop(client, &which.bus, *input, settings, true).await?;
            }
            eprintln!(
                "The report of this session calculates its readings again. They did not change."
            );
            Ok(Report::Nothing)
        }
        CurrentLoop::Read {
            which,
            every,
            reference,
            voltage,
        } => {
            if every.is_some_and(|every| every < SHORTEST) {
                return Err(wrong("The shortest interval is 1 second".into()));
            }
            let loops = which.on_bus()?;
            for text in loop_warnings(Language::English) {
                eprintln!("{text}");
            }
            for (input, settings) in &loops {
                for unfit in settings.fit(input.scale_volts()) {
                    eprintln!("warning: {}", unfit_text(&unfit, Language::English));
                }
            }
            notice::acquire(client, &which.bus).await?;
            let ads1115 = |(input, _): &(LoopInput, Loop)| input.scale_volts().is_some();
            let _agent = if loops.iter().any(ads1115) {
                declare(client, &which.bus, *voltage).await?;
                Some(Agent::start())
            } else {
                None
            };
            for (input, settings) in &loops {
                declare_loop(client, &which.bus, *input, settings, false).await?;
            }
            let reader = Reader {
                client,
                bus: &which.bus,
                reference: *reference,
                json,
            };
            match every {
                None => reader.once(&loops).await,
                Some(every) => reader.repeat(&loops, *every).await,
            }
        }
    }
}

struct Reader<'a> {
    client: &'a Client,
    bus: &'a str,
    reference: Option<u32>,
    json: bool,
}

/// What a series gave. What failed is not in it.
#[derive(Default)]
struct Series {
    read: u32,
    failed: u32,
    lowest: Option<f64>,
    highest: Option<f64>,
}

impl Reader<'_> {
    async fn measure(&self, input: LoopInput) -> Result<Input, ApiError> {
        let allowed = |_| std::future::ready(Ok(()));
        read_loop_input(self.client, self.bus, input, self.reference, allowed).await
    }

    async fn once(&self, loops: &[(LoopInput, Loop)]) -> Result<Report, ApiError> {
        for (input, settings) in loops {
            let measured = self.measure(*input).await?;
            let mut report = shown(*input, settings, &measured);
            if let Report::Live { text, .. } = &mut report {
                let _ = writeln!(text, "{}", loop_certainty(settings, Language::English));
            }
            if !output::print_now(&report, self.json) {
                break;
            }
        }
        Ok(Report::Nothing)
    }

    async fn repeat(
        &self,
        loops: &[(LoopInput, Loop)],
        every: Duration,
    ) -> Result<Report, ApiError> {
        let mut turns = interval(every);
        // After a slow answer, the next one also waits.
        turns.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let mut series: Vec<_> = loops.iter().map(|_| Series::default()).collect();
        let result = until(None, async || {
            turns.tick().await;
            for ((input, settings), series) in loops.iter().zip(&mut series) {
                let time_ns = now_ns();
                let mut report = match self.measure(*input).await {
                    Ok(measured) => {
                        series.read += 1;
                        if let Some(current) = settings.measure(&measured).current {
                            let current = current.value;
                            series.lowest = Some(series.lowest.unwrap_or(current).min(current));
                            series.highest = Some(series.highest.unwrap_or(current).max(current));
                        }
                        shown(*input, settings, &measured)
                    }
                    // The others will not be better.
                    Err(error) if !is_gap(&error) => return Err(error),
                    Err(error) => {
                        series.failed += 1;
                        gap(*input, settings, &error)
                    }
                };
                if let Report::Live { json, text } = &mut report {
                    json["time_us"] = (time_ns / 1000).into();
                    text.insert_str(0, &format!("{}  ", clock(time_ns)));
                }
                if !output::print_now(&report, self.json) {
                    return Ok(false);
                }
            }
            Ok(true)
        })
        .await;
        for ((input, settings), series) in loops.iter().zip(&series) {
            let limits = match (series.lowest, series.highest) {
                (Some(low), Some(high)) => {
                    format!(", lowest {low:.2} mA, highest {high:.2} mA")
                }
                _ => String::new(),
            };
            eprintln!(
                "{}: {} readings, {} failed{limits}",
                title(*input, settings),
                series.read,
                series.failed
            );
        }
        eprintln!("{}", loop_certainty(&loops[0].1, Language::English));
        result.map(|()| Report::Nothing)
    }
}

/// Whether the next reading can be better.
fn is_gap(error: &ApiError) -> bool {
    matches!(
        error.code,
        ErrorCode::Timeout | ErrorCode::NoResponse | ErrorCode::BusFailure
    )
}

fn title(input: LoopInput, settings: &Loop) -> String {
    match settings.name.as_str() {
        "" => format!("Input {input}"),
        name => name.into(),
    }
}

fn shown(input: LoopInput, settings: &Loop, measured: &Input) -> Report {
    let result = settings.measure(measured);
    let number = |own: Option<Certain>| own.map(|own| own.value);
    let uncertainty = |own: Option<Certain>| own.and_then(|own| own.uncertainty);
    let current = number(result.current);
    let (state, explanation) = loop_state(result.state, current, Language::English);
    let mut text = format!("{}: {state}", title(input, settings));
    for number in loop_numbers(settings, &result) {
        let _ = write!(text, " · {number}");
    }
    let source = loop_source(settings, measured, Language::English);
    let _ = writeln!(text, "  ({source})");
    if !explanation.is_empty() {
        let _ = writeln!(text, "  {explanation}");
    }
    Report::Live {
        json: json!({
            "input": input.to_string(),
            "name": settings.name,
            "state": result.state.name(),
            "volts": measured.volts,
            "current_ma": current,
            "current_uncertainty_ma": uncertainty(result.current),
            "percent": result.percent,
            "value": number(result.value),
            "value_uncertainty": uncertainty(result.value),
            "unit": settings.span.as_ref().map(|span| &span.unit),
            "resistor_ohm": settings.resistor_ohm,
            "tolerance_percent": settings.tolerance_percent,
            "reference_compared": false,
        }),
        text,
    }
}

/// A reading that failed. No other value takes its place.
fn gap(input: LoopInput, settings: &Loop, error: &ApiError) -> Report {
    Report::Live {
        json: json!({
            "input": input.to_string(),
            "name": settings.name,
            "state": "failed",
            "error": { "code": error.code.as_str(), "message": error.message },
        }),
        text: format!(
            "{}: no reading: {}\n",
            title(input, settings),
            error.message
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_have_two_ends_and_maybe_a_unit() {
        let read = |text| span(text).expect("it is valid");
        assert_eq!(
            read("0..10 bar"),
            Span::new(0.0, 10.0, "bar").expect("valid")
        );
        assert_eq!(read("-40..60"), Span::new(-40.0, 60.0, "").expect("valid"));
        assert_eq!(read("100..0 m³/h").unit, "m³/h");
        for text in ["", "0", "0..", "5..5 bar", "a..b", "0-10"] {
            assert!(span(text).is_err(), "{text}");
        }
    }
}
