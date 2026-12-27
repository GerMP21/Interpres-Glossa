// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Loops of 4 to 20 mA: from the voltage over a known resistor to the current, what it
//! means and the value of the sensor.

use alloc::{format, string::String, vec::Vec};
use core::ops::RangeInclusive;

/// Resistors that make sense in a loop, in ohms.
pub const RESISTORS: RangeInclusive<f64> = 1.0..=1000.0;
/// The most that a tolerance can be, in percent.
pub const TOLERANCES: RangeInclusive<f64> = 0.0..=20.0;
/// The lowest usual supply of an input, in volts. More than this can damage it.
pub const LOWEST_SUPPLY: f64 = 3.3;

/// Under this there may be no current at all. It is not 0, since an input always reads
/// something. The limit is our own.
const OPEN_MA: f64 = 0.5;
const FAULT_LOW_MA: f64 = 3.6;
const LIMIT_LOW_MA: f64 = 3.8;
const LOW_MA: f64 = 4.0;
const HIGH_MA: f64 = 20.0;
const LIMIT_HIGH_MA: f64 = 20.5;
const FAULT_HIGH_MA: f64 = 21.0;
/// What the arithmetic can add to a number that is exactly at a limit.
const NOISE: f64 = 1e-9;

/// The values of a sensor at both ends of its current. They can be inverted.
#[derive(Clone, Debug, PartialEq)]
pub struct Span {
    /// Its value with 4 mA.
    pub at_4_ma: f64,
    /// Its value with 20 mA.
    pub at_20_ma: f64,
    /// Its unit, or empty.
    pub unit: String,
}

impl Span {
    /// Checks the ends of a sensor.
    ///
    /// # Errors
    ///
    /// Fails if both ends are the same, or one is not a number.
    pub fn new(at_4_ma: f64, at_20_ma: f64, unit: &str) -> Result<Self, String> {
        if !at_4_ma.is_finite() || !at_20_ma.is_finite() || !(at_20_ma - at_4_ma).is_finite() {
            return Err("its values for 4 and 20 mA must be numbers".into());
        }
        if at_4_ma == at_20_ma {
            return Err("it has the same value for 4 and 20 mA".into());
        }
        Ok(Self {
            at_4_ma,
            at_20_ma,
            unit: unit.trim().into(),
        })
    }

    fn width(&self) -> f64 {
        self.at_20_ma - self.at_4_ma
    }

    /// Decimals for a value: a thousandth of the span can be seen.
    #[must_use]
    pub fn decimals(&self) -> usize {
        let (mut smallest, mut decimals) = (self.width().abs() / 1000.0, 0);
        while smallest < 1.0 - NOISE && decimals < 9 {
            smallest *= 10.0;
            decimals += 1;
        }
        decimals
    }
}

/// What the user knows about a loop.
#[derive(Clone, Debug, PartialEq)]
pub struct Loop {
    /// Its name, or empty.
    pub name: String,
    /// The resistor that the current goes through.
    pub resistor_ohm: f64,
    /// Its tolerance in percent, if it is known.
    pub tolerance_percent: Option<f64>,
    /// What the sensor measures, if it is known.
    pub span: Option<Span>,
}

impl Loop {
    /// A loop from its resistor.
    ///
    /// # Errors
    ///
    /// Fails if the resistor or its tolerance is not possible.
    pub fn new(resistor_ohm: f64, tolerance_percent: Option<f64>) -> Result<Self, String> {
        let (least, most) = (RESISTORS.start(), RESISTORS.end());
        if !RESISTORS.contains(&resistor_ohm) {
            return Err(format!("its resistor must be from {least} to {most} Ω"));
        }
        if tolerance_percent.is_some_and(|own| !TOLERANCES.contains(&own)) {
            let most = TOLERANCES.end();
            return Err(format!("its tolerance must be from 0 to {most} %"));
        }
        Ok(Self {
            name: String::new(),
            resistor_ohm,
            tolerance_percent,
            span: None,
        })
    }

    /// The voltage that the highest current of a fault gives.
    #[must_use]
    pub fn highest_volts(&self) -> f64 {
        FAULT_HIGH_MA * self.resistor_ohm / 1000.0
    }

    /// What to say before measuring, with the end of the scale of the input if it is
    /// known.
    #[must_use]
    pub fn fit(&self, scale_volts: Option<f64>) -> Vec<Unfit> {
        let highest = self.highest_volts();
        let mut unfit = Vec::new();
        if highest > LOWEST_SUPPLY + NOISE {
            unfit.push(Unfit::Dangerous { volts: highest });
        }
        if let Some(scale) = scale_volts.filter(|scale| highest > scale + NOISE) {
            unfit.push(Unfit::Narrow {
                volts: highest,
                scale,
                most_ma: scale / self.resistor_ohm * 1000.0,
            });
        }
        unfit
    }

    /// The current that a voltage means.
    #[must_use]
    pub fn measure(&self, input: &Input) -> Measurement {
        let nothing = |state| Measurement {
            state,
            current: None,
            percent: None,
            value: None,
        };
        // A number at the end of the scale is not a measurement.
        if input.saturated {
            return nothing(State::Saturated);
        }
        let Some(volts) = input.volts.filter(|volts| volts.is_finite()) else {
            return nothing(State::NoReference);
        };
        let current = volts / self.resistor_ohm * 1000.0;
        let state = State::of(current);
        // The worst case: a resistor that is lower than it says, and one step more.
        let uncertainty = self.tolerance_percent.map(|tolerance| {
            let lowest = self.resistor_ohm * (1.0 - tolerance / 100.0);
            (volts.abs() + input.step_volts.abs()) / lowest * 1000.0 - current.abs()
        });
        let valid = matches!(state, State::Normal | State::Limit);
        let part = (current - LOW_MA) / (HIGH_MA - LOW_MA);
        let span = self.span.as_ref().filter(|_| valid);
        Measurement {
            state,
            current: Some(Certain {
                value: current,
                uncertainty,
            }),
            percent: valid.then_some(part * 100.0),
            value: span.map(|span| Certain {
                value: span.at_4_ma + part * span.width(),
                uncertainty: uncertainty.map(|own| own / (HIGH_MA - LOW_MA) * span.width().abs()),
            }),
        }
    }
}

/// Why a resistor does not fit an input.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Unfit {
    /// A fault can give more than the lowest usual supply, and damage the input.
    Dangerous {
        /// What 21 mA give.
        volts: f64,
    },
    /// A fault gives more than the input can measure.
    Narrow {
        /// What 21 mA give.
        volts: f64,
        /// The most that the input measures.
        scale: f64,
        /// The current that it is.
        most_ma: f64,
    },
}

/// What an input measured over the resistor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Input {
    /// The voltage, or nothing if the reference of the input is not known.
    pub volts: Option<f64>,
    /// Its smallest change.
    pub step_volts: f64,
    /// Whether it is at the end of its scale.
    pub saturated: bool,
}

/// A number and how wrong it can be, if that is known.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Certain {
    /// The number.
    pub value: f64,
    /// The worst case, to both sides.
    pub uncertainty: Option<f64>,
}

/// What the current of a loop means.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum State {
    /// The input is at the end of its scale, so the current is not known.
    Saturated,
    /// The reference of the input is not known, and neither is the current.
    NoReference,
    /// There is no current, or almost none.
    Open,
    /// A current that sensors use to say that they failed.
    Fault,
    /// Neither a value nor a fault.
    Unclear,
    /// Out of the range of the sensor, by less than what is still a value.
    Limit,
    /// From 4 to 20 mA.
    Normal,
}

impl State {
    fn of(current: f64) -> Self {
        let within = |low: f64, high: f64| (low - NOISE..=high + NOISE).contains(&current);
        if current < OPEN_MA {
            Self::Open
        } else if within(LOW_MA, HIGH_MA) {
            Self::Normal
        } else if within(LIMIT_LOW_MA, LIMIT_HIGH_MA) {
            Self::Limit
        } else if current <= FAULT_LOW_MA + NOISE || current >= FAULT_HIGH_MA - NOISE {
            Self::Fault
        } else {
            Self::Unclear
        }
    }

    /// Its name in files and in JSON.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Saturated => "saturated",
            Self::NoReference => "no_reference",
            Self::Open => "open",
            Self::Fault => "fault",
            Self::Unclear => "unclear",
            Self::Limit => "limit",
            Self::Normal => "normal",
        }
    }
}

/// What a voltage means in a loop.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Measurement {
    /// In which zone the current is.
    pub state: State,
    /// Milliamperes, if the input could measure them.
    pub current: Option<Certain>,
    /// Part of the range of the sensor, if the current is a value.
    pub percent: Option<f64>,
    /// The value of the sensor, if the current is one and its range is known.
    pub value: Option<Certain>,
}

/// A loop of a file, and the input that measures it.
#[derive(Clone, Debug, PartialEq)]
pub struct Sensor {
    /// What is known about it.
    pub settings: Loop,
    /// The input, as the commands write it.
    pub input: String,
}

#[cfg(feature = "tables")]
mod file {
    use alloc::{format, string::String, string::ToString, vec::Vec};
    use serde::Deserialize;
    use toml::Spanned;

    use super::{Loop, Sensor, Span};

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct File {
        sensor: Vec<Definition>,
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Definition {
        name: Spanned<String>,
        at_4_ma: f64,
        at_20_ma: f64,
        #[serde(default)]
        unit: String,
        resistor_ohm: f64,
        tolerance_percent: Option<f64>,
        input: String,
    }

    /// Reads a file of sensors. `input` says whether the text of an input is valid.
    ///
    /// # Errors
    ///
    /// Says what is wrong, with the sensor and its line.
    pub fn sensors(
        text: &str,
        input: impl Fn(&str) -> Result<(), String>,
    ) -> Result<Vec<Sensor>, String> {
        let file: File = toml::from_str(text).map_err(|error| error.to_string())?;
        if file.sensor.is_empty() {
            return Err("it has no sensors".into());
        }
        let mut sensors = Vec::<Sensor>::new();
        for own in file.sensor {
            let start = own.name.span().start.min(text.len());
            let line = 1 + text.as_bytes()[..start]
                .iter()
                .filter(|b| **b == b'\n')
                .count();
            let name = own.name.into_inner().trim().to_string();
            let wrong = |why: String| format!("line {line}, sensor `{name}`: {why}");
            if name.is_empty() {
                return Err(wrong("it has no name".into()));
            }
            if sensors.iter().any(|other| other.settings.name == name) {
                return Err(wrong("there is another one with its name".into()));
            }
            input(&own.input).map_err(&wrong)?;
            let span = Span::new(own.at_4_ma, own.at_20_ma, &own.unit).map_err(&wrong)?;
            let settings = Loop::new(own.resistor_ohm, own.tolerance_percent).map_err(&wrong)?;
            sensors.push(Sensor {
                settings: Loop {
                    name,
                    span: Some(span),
                    ..settings
                },
                input: own.input,
            });
        }
        Ok(sensors)
    }
}

#[cfg(feature = "tables")]
pub use file::sensors;

#[cfg(test)]
mod tests {
    use super::*;

    fn hundred() -> Loop {
        Loop::new(100.0, Some(1.0)).expect("it is valid")
    }

    /// What a current gives over 100 Ω.
    fn at(settings: &Loop, milliamperes: f64) -> Measurement {
        settings.measure(&Input {
            volts: Some(milliamperes / 10.0),
            step_volts: 0.000_125,
            saturated: false,
        })
    }

    fn near(one: f64, other: f64) -> bool {
        (one - other).abs() < 1e-6
    }

    #[test]
    fn every_limit_has_its_two_sides() {
        for (current, state) in [
            (-5.0, State::Open),
            (0.0, State::Open),
            (0.49, State::Open),
            (0.5, State::Fault),
            (3.5, State::Fault),
            (3.6, State::Fault),
            (3.61, State::Unclear),
            (3.79, State::Unclear),
            (3.8, State::Limit),
            (3.99, State::Limit),
            (4.0, State::Normal),
            (12.0, State::Normal),
            (20.0, State::Normal),
            (20.01, State::Limit),
            (20.5, State::Limit),
            (20.51, State::Unclear),
            (20.99, State::Unclear),
            (21.0, State::Fault),
            (25.0, State::Fault),
        ] {
            let settings = Loop {
                span: Span::new(0.0, 10.0, "bar").ok(),
                ..hundred()
            };
            let measured = at(&settings, current);
            assert_eq!(measured.state, state, "{current}");
            let is_value = matches!(state, State::Normal | State::Limit);
            assert_eq!(measured.value.is_some(), is_value, "{current}");
            assert_eq!(measured.percent.is_some(), is_value, "{current}");
        }
    }

    #[test]
    fn a_current_becomes_the_value_of_the_sensor() {
        let mut settings = hundred();
        let measured = at(&settings, 12.0);
        assert!(near(measured.current.expect("known").value, 12.0));
        assert!(near(measured.percent.expect("known"), 50.0));
        assert_eq!(measured.value, None, "its range is not known");
        for (low, high, current, value) in [
            (0.0, 10.0, 12.0, 5.0),
            (0.0, 10.0, 3.9, -0.0625),
            // Some give 20 mA when they are empty.
            (100.0, 0.0, 8.0, 75.0),
            (-40.0, 60.0, 4.0, -40.0),
        ] {
            settings.span = Span::new(low, high, "").ok();
            let measured = at(&settings, current).value.expect("known").value;
            assert!(near(measured, value), "{measured} {value}");
        }
    }

    #[test]
    fn the_uncertainty_is_the_worst_case() {
        let mut settings = hundred();
        settings.span = Span::new(0.0, 16.0, "m").ok();
        let measured = at(&settings, 12.0);
        // 1.200125 V over 99 Ω is 12.12247 mA.
        let current = measured.current.expect("known").uncertainty;
        assert!(near(current.expect("known"), 0.122_475), "{current:?}");
        let value = measured.value.expect("known").uncertainty;
        assert!(near(value.expect("known"), 0.122_475), "{value:?}");
        settings.tolerance_percent = None;
        let measured = at(&settings, 12.0);
        assert_eq!(measured.current.expect("known").uncertainty, None);
        assert_eq!(measured.value.expect("known").uncertainty, None);
    }

    #[test]
    fn an_input_that_cannot_measure_gives_no_current() {
        let input = |volts, saturated| Input {
            volts,
            step_volts: 0.002,
            saturated,
        };
        for (input, state) in [
            (input(Some(2.046), true), State::Saturated),
            (input(None, true), State::Saturated),
            (input(None, false), State::NoReference),
            (input(Some(f64::NAN), false), State::NoReference),
        ] {
            let measured = hundred().measure(&input);
            assert_eq!(measured.state, state);
            assert_eq!((measured.current, measured.value), (None, None));
        }
    }

    #[test]
    fn a_resistor_that_does_not_fit_is_said() {
        let unfit = |ohm, scale| Loop::new(ohm, None).expect("valid").fit(scale);
        assert!(unfit(100.0, Some(4.096)).is_empty());
        assert!(unfit(82.0, Some(2.048)).is_empty());
        let Unfit::Narrow { most_ma, .. } = unfit(100.0, Some(2.048))[0] else {
            panic!("it is not dangerous");
        };
        assert!(near(most_ma, 20.48));
        let both = unfit(250.0, Some(4.096));
        assert!(matches!(both[0], Unfit::Dangerous { volts } if near(volts, 5.25)));
        assert!(matches!(both[1], Unfit::Narrow { .. }));
        assert_eq!(unfit(250.0, None).len(), 1);
    }

    #[test]
    fn what_is_not_possible_is_rejected() {
        for ohm in [0.0, -100.0, f64::NAN, f64::INFINITY, 1001.0] {
            assert!(Loop::new(ohm, None).is_err(), "{ohm}");
        }
        for tolerance in [-1.0, 21.0, f64::NAN] {
            assert!(Loop::new(100.0, Some(tolerance)).is_err(), "{tolerance}");
        }
        assert!(Span::new(5.0, 5.0, "bar").is_err());
        assert!(Span::new(0.0, f64::NAN, "bar").is_err());
        let decimals = |high| Span::new(0.0, high, "").expect("valid").decimals();
        assert_eq!(
            [10.0, 100.0, 16.0, 5000.0, 0.5].map(decimals),
            [2, 1, 2, 0, 4]
        );
    }

    #[test]
    fn a_file_names_what_is_wrong() {
        let example = include_str!("../../../docs/protocols/current-loop-example.toml");
        let any = |_: &str| Ok(());
        let sensors = sensors(example, any).expect("it is valid");
        assert_eq!(sensors[0].settings.name, "Tank pressure");
        let one = "[[sensor]]\nname = \"A\"\nat_4_ma = 0\nat_20_ma = 10\nresistor_ohm = 100\n\
                   input = \"0\"\n";
        assert!(super::sensors(one, any).is_ok());
        for (text, expected) in [
            (one.replace("at_20_ma = 10", "at_20_ma = 0"), "same value"),
            (one.replace("resistor_ohm = 100\n", ""), "resistor_ohm"),
            (one.replace("= 100", "= 0"), "resistor"),
            (one.replace("\"A\"", "\" \""), "no name"),
            (format!("{one}range = 3\n"), "range"),
            (
                format!("{one}\n{one}"),
                "line 9, sensor `A`: there is another",
            ),
            (String::new(), "sensor"),
        ] {
            let error = super::sensors(&text, any).expect_err("it is wrong");
            assert!(error.contains(expected), "{error}");
            assert!(error.contains("line ") || text.is_empty(), "{error}");
        }
        let error = super::sensors(one, |_| Err("no such input".into()));
        assert_eq!(
            error.expect_err("it is wrong"),
            "line 2, sensor `A`: no such input"
        );
    }
}
