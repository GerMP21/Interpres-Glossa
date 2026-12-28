// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Runs scripts through the normal API: the daemon does not know about them, so
//! they have the same limits, authorizations and records as any other use.

use std::{
    collections::BTreeMap,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

use crate::{
    commands::Command,
    onewire::celsius,
    pwm::Wanted,
    script::{Action, Expected, PROTOCOLS, Script, Step},
};

use crate::{Answer, run_command};
use interpres_client::{ApiError, Bridge, Client, ErrorCode, PwmSignal};

/// How often a pause looks whether the user stopped it.
const PAUSE: Duration = Duration::from_millis(50);

/// A script with the buses that it will use.
#[derive(Clone, Debug)]
pub struct Plan {
    script: Script,
    buses: BTreeMap<String, String>,
}

/// An operation that changes something, to announce it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Write {
    pub line: usize,
    pub text: String,
    /// The bus as the script calls it, until a plan finds it.
    pub bus: String,
    /// What the script declares about the circuit.
    pub voltage_mv: u32,
    /// A signal that is asked for, with its channel.
    pub signal: Option<(u32, Wanted)>,
    /// What the bridge makes of it, once it was asked.
    pub real: Option<PwmSignal>,
}

/// Every write of a script, in order.
#[must_use]
pub fn writes(script: &Script) -> Vec<Write> {
    let (mut bus, mut voltage_mv) = (String::new(), 0);
    let mut writes = Vec::new();
    for step in &script.steps {
        match &step.action {
            Action::Bus(name) => bus.clone_from(name),
            Action::Command(Command::Voltage(voltage)) => voltage_mv = *voltage,
            Action::Command(command) if command.writes() => writes.push(Write {
                line: step.line,
                text: step.text.clone(),
                bus: bus.clone(),
                voltage_mv,
                signal: match command {
                    Command::Signal(channel, wanted) => Some((*channel, *wanted)),
                    _ => None,
                },
                real: None,
            }),
            _ => {}
        }
    }
    writes
}

/// How a step ended, if the script continues.
#[derive(Clone, Debug)]
pub enum Outcome {
    /// It took this bus.
    Bus(String),
    Waited,
    Answer(Answer),
    /// The last answer was the expected one.
    Matched,
    /// It failed, and the script allows it.
    Failed(ApiError),
    /// The operation before failed, so there was nothing to compare.
    NotCompared,
}

/// Why a script did not reach its end.
#[derive(Clone, Debug)]
pub struct Stopped {
    /// Line where it stopped, and its text.
    pub line: usize,
    pub text: String,
    /// Nothing if the user stopped it before that line.
    pub error: Option<Box<ApiError>>,
    /// Steps that did not run after that line.
    pub not_run: usize,
}

impl Plan {
    /// Finds the buses of a script. `chosen` decides if there are several of one
    /// protocol.
    ///
    /// # Errors
    ///
    /// Fails if a bus is not connected or it is not clear which one it is.
    pub fn new(script: Script, bridges: &[Bridge], chosen: &[String]) -> Result<Self, ApiError> {
        let connected = || bridges.iter().flat_map(|bridge| &bridge.buses);
        if let Some(bus) = chosen
            .iter()
            .find(|bus| !connected().any(|c| c.id == **bus))
        {
            return Err(no_bus(&format!("{bus} is not connected")));
        }
        let mut buses = BTreeMap::new();
        for step in &script.steps {
            let Action::Bus(name) = &step.action else {
                continue;
            };
            let bus = if PROTOCOLS.contains(&name.as_str()) {
                let mut found: Vec<_> = connected()
                    .filter(|bus| bus.protocol == *name)
                    .map(|bus| &bus.id)
                    .collect();
                if found.len() > 1 {
                    let choice = found.iter().copied().find(|id| chosen.contains(id));
                    found = choice.map_or(found, |choice| vec![choice]);
                }
                match found[..] {
                    [bus] => bus.clone(),
                    [] => return Err(no_bus(&format!("No {name} bus is connected"))),
                    _ => {
                        let ids: Vec<_> = found.iter().map(|id| id.as_str()).collect();
                        return Err(ApiError::new(
                            ErrorCode::UnknownBus,
                            format!("There are several {name} buses: {}", ids.join(", ")),
                            "Choose one of them. Nothing was sent.",
                        ));
                    }
                }
            } else if connected().any(|bus| bus.id == *name) {
                name.clone()
            } else {
                return Err(no_bus(&format!("{name} is not connected")));
            };
            buses.insert(name.clone(), bus);
        }
        Ok(Self { script, buses })
    }

    #[must_use]
    pub fn steps(&self) -> &[Step] {
        &self.script.steps
    }

    /// Every write, with the real name of its bus.
    #[must_use]
    pub fn writes(&self) -> Vec<Write> {
        let mut writes = writes(&self.script);
        for write in &mut writes {
            if let Some(bus) = self.buses.get(&write.bus) {
                write.bus.clone_from(bus);
            }
        }
        writes
    }

    /// Every write, with the signals that the bridges would really make. It takes their
    /// buses for a moment, and nothing changes in the circuit.
    ///
    /// # Errors
    ///
    /// Fails if a bus is in use or its bridge cannot make a signal.
    pub async fn look(&self, client: &Client) -> Result<Vec<Write>, ApiError> {
        let mut writes = self.writes();
        for write in &mut writes {
            let Some((channel, wanted)) = write.signal else {
                continue;
            };
            let (period, pulse) = (wanted.period_ns, wanted.pulse_ns);
            client.acquire(&write.bus).await?;
            let real = client.pwm_round(&write.bus, channel, period, pulse).await;
            client.release(&write.bus).await?;
            write.real = Some(real?);
        }
        Ok(writes)
    }

    /// Runs every step until one fails. `each` receives how each one ended, and
    /// `stop` ends it before the next one. The buses are always released.
    ///
    /// # Errors
    ///
    /// Says where it stopped and why.
    pub async fn run(
        &self,
        client: &Client,
        stop: &AtomicBool,
        mut each: impl FnMut(&Step, &Outcome) + Send,
    ) -> Result<(), Stopped> {
        let mut state = Running {
            client,
            bus: None,
            voltage: None,
            last: None,
        };
        let steps = &self.script.steps;
        let mut result = Ok(());
        for (index, step) in steps.iter().enumerate() {
            let error = match self.step(step, &mut state, stop).await {
                Ok(Some(outcome)) => {
                    each(step, &outcome);
                    continue;
                }
                Ok(None) => None,
                Err(error) => Some(Box::new(error)),
            };
            result = Err(Stopped {
                line: step.line,
                text: step.text.clone(),
                error,
                not_run: steps.len() - index - 1,
            });
            break;
        }
        // Outputs return to inputs. A failure here is only news if the rest worked.
        if let (Err(error), Ok(()), Some(last)) = (state.release().await, &result, steps.last()) {
            return Err(Stopped {
                line: last.line,
                text: last.text.clone(),
                error: Some(Box::new(error)),
                not_run: 0,
            });
        }
        result
    }

    /// Runs a step, or nothing if the user stopped it.
    async fn step(
        &self,
        step: &Step,
        state: &mut Running<'_>,
        stop: &AtomicBool,
    ) -> Result<Option<Outcome>, ApiError> {
        if stopped(stop) {
            return Ok(None);
        }
        let outcome = match &step.action {
            Action::Bus(name) => {
                let bus = &self.buses[name];
                state.release().await?;
                state.client.acquire(bus).await?;
                state.bus = Some(bus.clone());
                Outcome::Bus(bus.clone())
            }
            Action::Wait(time) => {
                let end = Instant::now() + *time;
                while let Some(rest) = end.checked_duration_since(Instant::now()) {
                    if stopped(stop) {
                        return Ok(None);
                    }
                    tokio::time::sleep(rest.min(PAUSE)).await;
                }
                Outcome::Waited
            }
            Action::Expect(expected) => match &state.last {
                None => Outcome::NotCompared,
                Some(answer) => match compare(expected, answer) {
                    Ok(()) => Outcome::Matched,
                    Err(error) if step.allow_fail => Outcome::Failed(error),
                    Err(error) => return Err(error),
                },
            },
            Action::Command(command) => {
                let bus = state.bus.clone().unwrap_or_default();
                let answer = run_command(state.client, &bus, command, state.voltage).await;
                if let Command::Voltage(voltage) = command {
                    state.voltage = Some(*voltage);
                }
                match answer {
                    Ok(answer) => {
                        if !matches!(answer, Answer::Voltage(_)) {
                            state.last = Some(answer.clone());
                        }
                        Outcome::Answer(answer)
                    }
                    Err(error) if step.allow_fail && may_be_allowed(command, &error) => {
                        state.last = None;
                        Outcome::Failed(error)
                    }
                    Err(error) => return Err(error),
                }
            }
        };
        Ok(Some(outcome))
    }
}

struct Running<'a> {
    client: &'a Client,
    bus: Option<String>,
    voltage: Option<u32>,
    /// What `expect` compares.
    last: Option<Answer>,
}

impl Running<'_> {
    async fn release(&mut self) -> Result<(), ApiError> {
        (self.voltage, self.last) = (None, None);
        match self.bus.take() {
            Some(bus) => match self.client.release(&bus).await {
                // It was disconnected, which another error already says.
                Err(error)
                    if matches!(error.code, ErrorCode::NotAcquired | ErrorCode::UnknownBus) =>
                {
                    Ok(())
                }
                other => other,
            },
            None => Ok(()),
        }
    }
}

fn stopped(stop: &AtomicBool) -> bool {
    stop.load(Ordering::Relaxed)
}

/// Only failures of the device are allowed. After a write whose outcome is unknown
/// nobody knows in which state the device is, so a person must look.
fn may_be_allowed(command: &Command, error: &ApiError) -> bool {
    match error.code {
        ErrorCode::NoResponse | ErrorCode::BusFailure => true,
        ErrorCode::Timeout => !command.writes(),
        _ => false,
    }
}

fn no_bus(message: &str) -> ApiError {
    ApiError::new(
        ErrorCode::UnknownBus,
        message,
        "Connect the bridge, or change the `bus` line. Nothing was sent.",
    )
}

fn compare(expected: &Expected, answer: &Answer) -> Result<(), ApiError> {
    let level = |high| if high { "high" } else { "low" };
    let (matches, expected, received) = match (expected, answer) {
        (Expected::Bytes(bytes), Answer::Data(data)) => {
            (*bytes == data.data, hex(bytes), hex(&data.data))
        }
        (Expected::Bytes(bytes), Answer::Spi(answer)) => {
            (bytes == answer.asked(), hex(bytes), hex(answer.asked()))
        }
        (Expected::Level(expected), Answer::Level { high, .. }) => (
            expected == high,
            level(*expected).into(),
            level(*high).into(),
        ),
        (Expected::Volts(low, high), Answer::Adc(reading)) => {
            let expected = format!("{low} V to {high} V");
            let volts = reading.millivolts / 1000.0;
            // Saturated, the real voltage may be higher.
            let known = reading.scale_known && !reading.saturated;
            let received = match (reading.scale_known, reading.saturated) {
                (true, false) => format!("{volts:.3} V"),
                (true, true) => format!("{volts:.3} V or more"),
                (false, _) => "a reading without a known reference".into(),
            };
            (known && (*low..=*high).contains(&volts), expected, received)
        }
        (Expected::Degrees(low, high), Answer::Temperature(own)) => {
            let received = celsius(own.celsius, own.resolution_bits);
            let (known, received) = if own.may_be_initial {
                let text = format!("{received}, which may be a thermometer that did not measure");
                (false, text)
            } else {
                (true, received)
            };
            (
                known && (*low..=*high).contains(&own.celsius),
                format!("{low} °C to {high} °C"),
                received,
            )
        }
        _ => (false, "another kind of answer".into(), "this one".into()),
    };
    if matches {
        return Ok(());
    }
    Err(ApiError::new(
        ErrorCode::BusFailure,
        format!("Expected {expected}, but received {received}"),
        "Check that it is the right device and the state that the script needs.",
    ))
}

fn hex(bytes: &[u8]) -> String {
    let bytes: Vec<_> = bytes.iter().map(|byte| format!("0x{byte:02x}")).collect();
    bytes.join(" ")
}
