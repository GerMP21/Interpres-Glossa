// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Loops of 4 to 20 mA: which input measures them, how they are recorded, and what is
//! said about them in every client and in the report.

use std::fmt;

use interpres_client::{AdcReading, ApiError, Client, ErrorCode};
use interpres_decoders::{
    current_loop::{Certain, Input, Loop, Measurement, Span, State, Unfit},
    profiles::{self, Mark, Values, Write},
};

use crate::{chip::read_chip, report::Language, syntax::parse_address};

/// The scale of an ADS1115 for a loop, which has room for every fault over 100 Ω.
const ADS1115_RANGE: &str = "4.096";
/// Steps of an ADS1115 in one side of its scale.
const ADS1115_STEPS: f64 = 32768.0;

/// Where the voltage over the resistor is measured.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum LoopInput {
    /// An analog channel of the bridge.
    Channel(u32),
    /// An input of an ADS1115, against GND.
    Ads1115 { address: u8, input: u8 },
}

impl LoopInput {
    /// Reads `0`, or `0x48:1` for input 1 of the ADS1115 at 0x48.
    ///
    /// # Errors
    ///
    /// Says what is not valid.
    pub fn parse(text: &str) -> Result<Self, String> {
        let wrong = || {
            format!(
                "`{text}` is not an input. Write the number of a channel, such as `0`, or the \
                 address and the input of an ADS1115, such as `0x48:1`"
            )
        };
        let Some((address, input)) = text.split_once(':') else {
            return text.parse().map(Self::Channel).map_err(|_| wrong());
        };
        let address = parse_address(0, address).map_err(|error| error.message)?;
        match input.parse() {
            Ok(input @ 0..=3) => Ok(Self::Ads1115 { address, input }),
            _ => Err(wrong()),
        }
    }

    /// The end of its scale, if it is known before measuring.
    #[must_use]
    pub fn scale_volts(self) -> Option<f64> {
        match self {
            Self::Channel(_) => None,
            Self::Ads1115 { .. } => ADS1115_RANGE.parse().ok(),
        }
    }
}

impl fmt::Display for LoopInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Channel(channel) => write!(f, "{channel}"),
            Self::Ads1115 { address, input } => write!(f, "0x{address:02x}:{input}"),
        }
    }
}

/// The settings as the session has them.
#[must_use]
pub fn loop_settings(settings: &Loop) -> Vec<(&'static str, String)> {
    let mut texts = vec![("resistor_ohm", settings.resistor_ohm.to_string())];
    let tolerance = settings.tolerance_percent.map(|own| own.to_string());
    texts.extend(tolerance.map(|own| ("tolerance_percent", own)));
    if let Some(span) = &settings.span {
        texts.push(("at_4_ma", span.at_4_ma.to_string()));
        texts.push(("at_20_ma", span.at_20_ma.to_string()));
        if !span.unit.is_empty() {
            texts.push(("unit", span.unit.clone()));
        }
    }
    if !settings.name.is_empty() {
        texts.push(("name", settings.name.clone()));
    }
    texts
}

/// The opposite of [`loop_settings`], or nothing if they are not valid.
#[must_use]
pub fn loop_from<'a>(find: impl Fn(&str) -> Option<&'a str>) -> Option<Loop> {
    let number = |name| find(name).map(str::parse::<f64>).transpose().ok();
    let settings = Loop::new(number("resistor_ohm")??, number("tolerance_percent")?).ok()?;
    let span = match (number("at_4_ma")?, number("at_20_ma")?) {
        (Some(low), Some(high)) => {
            Some(Span::new(low, high, find("unit").unwrap_or_default()).ok()?)
        }
        _ => None,
    };
    Some(Loop {
        name: find("name").unwrap_or_default().into(),
        span,
        ..settings
    })
}

/// Records what is known about a loop, before the readings of its input. If it
/// corrects, it is also for the readings since the last one that did not.
///
/// # Errors
///
/// Fails if it cannot be recorded.
pub async fn declare_loop(
    client: &Client,
    bus: &str,
    input: LoopInput,
    settings: &Loop,
    corrects: bool,
) -> Result<(), ApiError> {
    let texts = loop_settings(settings);
    let texts: Vec<_> = texts.iter().map(|(name, own)| (*name, &**own)).collect();
    match input {
        LoopInput::Channel(channel) => {
            client
                .adc_declare_loop(bus, channel, &texts, corrects)
                .await
        }
        LoopInput::Ads1115 { address, input } => {
            let input = input.to_string();
            client
                .i2c_declare_loop(bus, address, &input, &texts, corrects)
                .await
        }
    }
}

/// What an analog channel says about the voltage of a loop.
#[must_use]
pub fn channel_input(reading: &AdcReading) -> Input {
    Input {
        volts: reading.scale_known.then_some(reading.millivolts / 1000.0),
        step_volts: reading.scale_mv / 1000.0,
        saturated: reading.saturated,
    }
}

/// The same for the voltage of an ADS1115, whose end of the scale is `range`.
#[must_use]
pub fn ads1115_input(values: &Values, range: &str) -> Input {
    let voltage = values.quantities.first();
    Input {
        volts: voltage.and_then(|own| own.reading.number()),
        step_volts: range.parse::<f64>().unwrap_or_default() / ADS1115_STEPS,
        saturated: voltage.is_some_and(|own| matches!(own.mark, Some(Mark::Saturated(_)))),
    }
}

/// Measures the input of a loop once. Before the write that an ADS1115 needs,
/// `before_write` runs, as in [`read_chip`].
///
/// # Errors
///
/// Fails if the input does not answer or the write is not allowed.
pub async fn read_loop_input<T, F>(
    client: &Client,
    bus: &str,
    input: LoopInput,
    reference_mv: Option<u32>,
    before_write: impl Fn(Write) -> F,
) -> Result<Input, ApiError>
where
    F: Future<Output = Result<T, ApiError>>,
{
    match input {
        LoopInput::Channel(channel) => {
            let reading = client.adc_read(bus, channel, reference_mv).await?;
            Ok(channel_input(&reading))
        }
        LoopInput::Ads1115 { address, input } => {
            let input = input.to_string();
            let chosen = [("input", input.as_str()), ("range", ADS1115_RANGE)];
            let unknown = |message: String| {
                let action = "This is an error of the program.";
                ApiError::new(ErrorCode::Unsupported, message, action).on_bus(bus)
            };
            let profile = profiles::find("ads1115")
                .ok_or_else(|| unknown("The ADS1115 is not known".into()))?;
            let settings = profile.settings(&chosen).map_err(unknown)?;
            let chip = read_chip(client, bus, address, profile, settings, before_write).await?;
            Ok(ads1115_input(&chip.values, ADS1115_RANGE))
        }
    }
}

/// What a state is called, and what to do about it if it is not normal.
#[must_use]
pub fn loop_state(
    state: State,
    current: Option<f64>,
    language: Language,
) -> (&'static str, &'static str) {
    if state == State::Open && current.is_some_and(|own| own < -0.5) {
        return (
            language.pick("Reversed", "Invertido"),
            language.pick(
                "The voltage is negative: the resistor may be connected the other way round.",
                "La tensión es negativa: la resistencia puede estar conectada al revés.",
            ),
        );
    }
    match state {
        State::Normal => (language.pick("Normal", "Normal"), ""),
        State::Limit => (
            language.pick("At the limit", "En el límite"),
            language.pick(
                "The current is out of 4 to 20 mA, but it is still a value: what is measured \
                 is at the end of the range of the sensor, or over it.",
                "La corriente está fuera de 4 a 20 mA, pero todavía es un valor: lo que se mide \
                 está en el extremo del rango del sensor, o lo supera.",
            ),
        ),
        State::Unclear => (
            language.pick("Unclear", "Dudoso"),
            language.pick(
                "This current is neither a value nor a usual signal of a fault. Read it again, \
                 and check the resistor.",
                "Esta corriente no es un valor ni una señal habitual de falla. Leela otra vez, y \
                 verificá la resistencia.",
            ),
        ),
        State::Fault => (
            language.pick("Possible fault signal", "Posible señal de falla"),
            language.pick(
                "The sensor may be signalling a fault. Look in its manual for what it does when \
                 it fails.",
                "El sensor puede estar señalando una falla. Buscá en su manual qué hace cuando \
                 falla.",
            ),
        ),
        State::Open => (
            language.pick("Possibly open", "Posiblemente abierto"),
            language.pick(
                "There is almost no current: the loop may be open or without power. Check the \
                 supply, the cable and that the current goes through the resistor. This does \
                 not say that the sensor is faulty.",
                "Casi no hay corriente: el lazo puede estar abierto o sin alimentación. \
                 Verificá la fuente, el cable y que la corriente pase por la resistencia. Esto \
                 no dice que el sensor esté fallado.",
            ),
        ),
        State::Saturated => (
            language.pick("Over the scale", "Fuera de escala"),
            language.pick(
                "The voltage is over what the input can measure, so the current is not known. \
                 Disconnect it and check that the input was not damaged. It needs a smaller \
                 resistor, or an input with another range.",
                "La tensión supera lo que la entrada puede medir, así que no se conoce la \
                 corriente. Desconectala y verificá que la entrada no se haya dañado. Hace falta \
                 una resistencia menor, o una entrada con otro rango.",
            ),
        ),
        State::NoReference => (
            language.pick("Unknown", "Desconocido"),
            language.pick(
                "The reference of the input is not known, so there are no volts. Measure the \
                 supply of the bridge and declare it.",
                "No se conoce la referencia de la entrada, así que no hay volts. Medí la \
                 alimentación del puente y declarala.",
            ),
        ),
    }
}

/// What is said before measuring with a resistor that does not fit.
#[must_use]
pub fn unfit_text(unfit: &Unfit, language: Language) -> String {
    match (*unfit, language) {
        (Unfit::Dangerous { volts }, Language::English) => format!(
            "With this resistor, 21 mA give {volts:.2} V. That can damage an input whose supply \
             is lower, such as 3.3 V."
        ),
        (Unfit::Dangerous { volts }, Language::Spanish) => format!(
            "Con esta resistencia, 21 mA dan {volts:.2} V. Eso puede dañar una entrada con menos \
             alimentación, como 3.3 V."
        ),
        (
            Unfit::Narrow {
                volts,
                scale,
                most_ma,
            },
            Language::English,
        ) => format!(
            "With this resistor, 21 mA give {volts:.2} V, and the input measures up to \
             {scale:.3} V: nothing over {most_ma:.2} mA can be known."
        ),
        (
            Unfit::Narrow {
                volts,
                scale,
                most_ma,
            },
            Language::Spanish,
        ) => format!(
            "Con esta resistencia, 21 mA dan {volts:.2} V, y la entrada mide hasta {scale:.3} V: \
             nada que supere {most_ma:.2} mA se puede conocer."
        ),
    }
}

/// How to connect it, which goes before any measurement.
#[must_use]
pub fn loop_warnings(language: Language) -> [&'static str; 4] {
    [
        language.pick(
            "Opening a loop in service makes its PLC see 0 mA, and it can move a valve or stop a \
             process. Do it only with the written permission of the owner, and with the process \
             stopped or the loop in manual.",
            "Abrir un lazo en servicio hace que su PLC vea 0 mA, y puede mover una válvula o \
             parar un proceso. Hacelo solo con el permiso escrito del dueño, y con el proceso \
             parado o el lazo en manual.",
        ),
        language.pick(
            "The input shares GND with this computer. The resistor can only be the last thing \
             before the negative of the supply of the loop. Anywhere else, up to 24 V reach the \
             input and destroy it.",
            "La entrada comparte GND con esta computadora. La resistencia solo puede ser lo \
             último antes del negativo de la fuente del lazo. En cualquier otro lugar llegan \
             hasta 24 V a la entrada y la destruyen.",
        ),
        language.pick(
            "Never connect the input to the terminals of a PLC. For equipment in service, use an \
             isolated module.",
            "Nunca conectes la entrada a los bornes de un PLC. Para equipos en servicio, usá un \
             módulo aislado.",
        ),
        language.pick(
            "Connect the resistor first, and measure the voltage over it with a multimeter \
             before you connect the input.",
            "Conectá primero la resistencia, y medí la tensión sobre ella con un multímetro \
             antes de conectar la entrada.",
        ),
    ]
}

/// A number and its uncertainty: `12.00 ± 0.14`.
#[must_use]
pub fn certain_text(number: &Certain, decimals: usize) -> String {
    // It is never shown as less than what it is.
    let scale = 10_f64.powi(i32::try_from(decimals).unwrap_or_default());
    let uncertainty = number.uncertainty.map(|own| {
        let own = (own * scale - 1e-6).ceil() / scale;
        format!(" ± {own:.decimals$}")
    });
    let value = number.value;
    // Without the sign of a zero.
    let value = if value.abs() * scale < 0.5 {
        0.0
    } else {
        value
    };
    format!("{value:.decimals$}{}", uncertainty.unwrap_or_default())
}

/// The current and the value of the sensor, or the percentage: `12.00 ± 0.14 mA`, and
/// `5.00 ± 0.09 bar`.
#[must_use]
pub fn loop_numbers(settings: &Loop, measured: &Measurement) -> Vec<String> {
    let mut texts = Vec::new();
    if let Some(current) = &measured.current {
        texts.push(format!("{} mA", certain_text(current, 2)));
    }
    if let (Some(span), Some(value)) = (&settings.span, &measured.value) {
        let text = format!("{} {}", certain_text(value, span.decimals()), span.unit);
        texts.push(text.trim_end().into());
    } else if let Some(percent) = measured.percent {
        texts.push(format!("{percent:.1} %"));
    }
    texts
}

/// What the numbers come from: `1.2000 V over 100 Ω ± 1 %`.
#[must_use]
pub fn loop_source(settings: &Loop, input: &Input, language: Language) -> String {
    let volts = match input.volts {
        Some(volts) if !input.saturated => format!("{volts:.4} V"),
        _ => language.pick("unknown volts", "tensión desconocida").into(),
    };
    let over = language.pick("over", "sobre");
    let tolerance = settings.tolerance_percent;
    let tolerance = tolerance.map(|own| format!(" ± {own} %"));
    format!(
        "{volts} {over} {} Ω{}",
        settings.resistor_ohm,
        tolerance.unwrap_or_default()
    )
}

/// What has to be known about the numbers.
#[must_use]
pub fn loop_certainty(settings: &Loop, language: Language) -> &'static str {
    if settings.tolerance_percent.is_some() {
        language.pick(
            "The uncertainty has the tolerance of the resistor and one step of the input. The \
             reference of the input was not compared with an instrument, so the real one is \
             higher.",
            "La incertidumbre tiene la tolerancia de la resistencia y un paso de la entrada. La \
             referencia de la entrada no se comparó con un instrumento, así que la real es \
             mayor.",
        )
    } else {
        language.pick(
            "The uncertainty is not known, because the tolerance of the resistor was not \
             declared. The reference of the input was not compared with an instrument either.",
            "No se conoce la incertidumbre, porque no se declaró la tolerancia de la \
             resistencia. Tampoco se comparó la referencia de la entrada con un instrumento.",
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inputs_are_written_as_they_are_read() {
        for text in ["0", "2", "0x48:0", "0x4b:3"] {
            let input = LoopInput::parse(text).expect("it is valid");
            assert_eq!(input.to_string(), text);
        }
        for text in ["", "-1", "0x48", "0x48:4", "0x48:", ":1", "0x90:1", "a"] {
            assert!(LoopInput::parse(text).is_err(), "{text}");
        }
    }

    #[test]
    fn settings_return_from_the_session() {
        let mut settings = Loop::new(99.8, None).expect("valid");
        for _ in 0..2 {
            let texts = loop_settings(&settings);
            let find = |name: &str| {
                let found = texts.iter().find(|(own, _)| *own == name);
                found.map(|(_, text)| text.as_str())
            };
            assert_eq!(loop_from(find), Some(settings.clone()));
            settings.name = "Tank".into();
            settings.tolerance_percent = Some(0.5);
            settings.span = Span::new(-40.0, 60.0, "°C").ok();
        }
        assert_eq!(loop_from(|_| None), None);
        assert_eq!(loop_from(|_| Some("x")), None);
    }

    #[test]
    fn numbers_say_what_they_do_not_know() {
        let mut settings = Loop::new(100.0, Some(1.0)).expect("valid");
        let input = Input {
            volts: Some(1.2),
            step_volts: 0.000_125,
            saturated: false,
        };
        let numbers = |settings: &Loop| loop_numbers(settings, &settings.measure(&input));
        assert_eq!(numbers(&settings), ["12.00 ± 0.13 mA", "50.0 %"]);
        settings.span = Span::new(0.0, 10.0, "bar").ok();
        assert_eq!(numbers(&settings), ["12.00 ± 0.13 mA", "5.00 ± 0.08 bar"]);
        assert_eq!(
            loop_source(&settings, &input, Language::English),
            "1.2000 V over 100 Ω ± 1 %"
        );
        settings.tolerance_percent = None;
        assert_eq!(numbers(&settings), ["12.00 mA", "5.00 bar"]);
        let unknown = loop_certainty(&settings, Language::English);
        assert!(unknown.contains("is not known"));
    }

    #[test]
    fn an_open_loop_never_blames_the_sensor() {
        let (title, text) = loop_state(State::Open, Some(0.0), Language::English);
        assert_eq!(title, "Possibly open");
        assert!(text.contains("does not say that the sensor is faulty"));
        let (title, _) = loop_state(State::Open, Some(-12.0), Language::English);
        assert_eq!(title, "Reversed");
    }
}
