// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The loops of 4 to 20 mA of a session. They are calculated again from the voltages,
//! so a wrong resistor can be corrected without changing what was recorded.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
};

use interpres_client::AdcReading;
use interpres_decoders::{
    current_loop::{Input, Loop, Measurement, State},
    profiles::{Settings, Values},
};
use serde_json::Value;

use super::{Collected, Language, Rows, Writer, escape};
use crate::{
    current_loop::{
        LoopInput, ads1115_input, channel_input, loop_certainty, loop_from, loop_numbers,
        loop_source, loop_state, unfit_text,
    },
    session::{Line, Request},
};

/// Readings of one input with the same connection.
struct Run {
    bus: String,
    input: LoopInput,
    /// Every one that was declared, with its record. The last one counts.
    settings: Vec<(u64, Loop)>,
    /// What was measured, in order.
    readings: Vec<(u64, Input)>,
    /// Readings that failed.
    gaps: Vec<u64>,
}

#[derive(Default)]
pub(super) struct Loops {
    runs: Rows<Run>,
    /// The run that each input is in now.
    now: BTreeMap<(String, LoopInput), usize>,
    /// Which input of each ADS1115 is being read.
    chosen: BTreeMap<(String, u16), LoopInput>,
    /// The lines that can be the last, the lowest or the highest of a run.
    lines: BTreeMap<usize, [Option<(f64, Line)>; 3]>,
}

impl Loops {
    /// Keeps what a record says about a loop, if it does.
    pub(super) fn add(&mut self, seq: u64, request: &Request) {
        let parameters = &request.parameters;
        let address = request.address;
        if request.operation == "i2c.chip" {
            let input = parameters["settings"]["input"].as_str();
            let input = input.and_then(|own| ads1115(address?, own));
            let Some(address) = address else { return };
            let place = (request.bus.clone(), address);
            match input.filter(|_| parameters["chip"] == "ads1115") {
                Some(input) => self.chosen.insert(place, input),
                None => self.chosen.remove(&place),
            };
        }
        if request.operation != "loop.declare" {
            return;
        }
        let input = match address {
            Some(address) => parameters["input"]
                .as_str()
                .and_then(|own| ads1115(address, own)),
            None => channel(parameters),
        };
        let find = |name: &str| parameters["settings"][name].as_str();
        let (Some(input), Some(settings)) = (input, loop_from(find)) else {
            return;
        };
        let place = (request.bus.clone(), input);
        let run = self.now.get(&place).copied();
        if let Some(run) = run.and_then(|own| self.runs.kept.get_mut(own)) {
            let same = run.settings.last().is_some_and(|(_, own)| *own == settings);
            if same {
                return;
            }
            if parameters["corrects"] == true {
                run.settings.push((seq, settings));
                return;
            }
        }
        let run = Run {
            bus: request.bus.clone(),
            input,
            settings: vec![(seq, settings)],
            readings: Vec::new(),
            gaps: Vec::new(),
        };
        if self.runs.push(run) {
            self.now.insert(place, self.runs.kept.len() - 1);
        } else {
            self.now.remove(&place);
        }
    }

    /// Keeps a reading of an analog channel, if it is of a loop.
    pub(super) fn channel(&mut self, line: &Line, request: &Request, reading: &AdcReading) {
        let input = LoopInput::Channel(reading.channel);
        self.reading(line, &request.bus, input, channel_input(reading));
    }

    /// The same for the voltage of an ADS1115.
    pub(super) fn ads1115(
        &mut self,
        line: &Line,
        request: &Request,
        settings: &Settings,
        values: &Values,
    ) {
        let input = request
            .address
            .and_then(|address| ads1115(address, settings.choice("input")));
        if let Some(input) = input {
            let measured = ads1115_input(values, settings.choice("range"));
            self.reading(line, &request.bus, input, measured);
        }
    }

    fn reading(&mut self, line: &Line, bus: &str, input: LoopInput, measured: Input) {
        let Some(&index) = self.now.get(&(bus.to_owned(), input)) else {
            return;
        };
        self.runs.kept[index].readings.push((line.seq, measured));
        let lines = self.lines.entry(index).or_default();
        let volts = measured.volts.unwrap_or_default();
        lines[0] = Some((volts, line.clone()));
        if measured.saturated || measured.volts.is_none() {
            return;
        }
        // The current grows with the voltage, whatever the resistor.
        if lines[1].as_ref().is_none_or(|(lowest, _)| volts < *lowest) {
            lines[1] = Some((volts, line.clone()));
        }
        if lines[2]
            .as_ref()
            .is_none_or(|(highest, _)| volts > *highest)
        {
            lines[2] = Some((volts, line.clone()));
        }
    }

    /// Keeps a failure, if it was of the input of a loop.
    pub(super) fn failed(&mut self, seq: u64, request: &Request) {
        let input = match (request.address, request.operation.as_str()) {
            (None, "adc.read") => channel(&request.parameters),
            (Some(address), operation) if operation.starts_with("i2c.") => {
                let place = (request.bus.clone(), address);
                self.chosen.get(&place).copied()
            }
            _ => None,
        };
        let run = input.and_then(|input| self.now.get(&(request.bus.clone(), input)));
        if let Some(&index) = run {
            self.runs.kept[index].gaps.push(seq);
        }
    }

    /// The lines that the report shows.
    pub(super) fn lines(&mut self) -> impl Iterator<Item = Line> {
        let lines = std::mem::take(&mut self.lines).into_values().flatten();
        lines.flatten().map(|(_, line)| line)
    }
}

fn channel(parameters: &Value) -> Option<LoopInput> {
    let channel = parameters["channel"].as_u64()?;
    u32::try_from(channel).ok().map(LoopInput::Channel)
}

fn ads1115(address: u16, input: &str) -> Option<LoopInput> {
    Some(LoopInput::Ads1115 {
        address: address.try_into().ok()?,
        input: input.parse().ok()?,
    })
}

impl Collected {
    /// The lines of the loops are known at the end.
    pub(super) fn finish_loops(&mut self) {
        for line in self.loops.lines() {
            self.shown.insert(line.seq, line);
        }
    }
}

impl Writer<'_> {
    pub(super) fn loops(&self, html: &mut String) {
        let runs = &self.data.loops.runs;
        for run in &runs.kept {
            self.run(html, run);
        }
        if !runs.kept.is_empty() {
            self.rest(html, runs);
        }
    }

    fn run(&self, html: &mut String, run: &Run) {
        let language = self.options.language;
        let Some((_, settings)) = run.settings.last() else {
            return;
        };
        let title = match settings.name.as_str() {
            "" => self.t("Loop of 4 to 20 mA", "Lazo de 4 a 20 mA"),
            name => name,
        };
        let _ = writeln!(html, "<h3>{}</h3>", escape(title));
        let mut facts = vec![(
            self.t("Input", "Entrada"),
            format!("{} {}", run.bus, run.input),
        )];
        facts.push((
            self.t("Resistor", "Resistencia"),
            loop_resistor(settings, language),
        ));
        if let Some(span) = &settings.span {
            let range = format!(
                "4 mA = {} {unit}, 20 mA = {} {unit}",
                span.at_4_ma,
                span.at_20_ma,
                unit = span.unit
            );
            facts.push((self.t("Sensor", "Sensor"), range));
        }
        facts.push((
            self.t("Readings", "Lecturas"),
            self.counts(run, settings, language),
        ));
        self.facts(html, &facts);
        self.extremes(html, run, settings);
        let mut notes = BTreeSet::new();
        for (_, input) in &run.readings {
            let measured = settings.measure(input);
            let current = measured.current.map(|own| own.value);
            let (name, text) = loop_state(measured.state, current, language);
            if !text.is_empty() {
                notes.insert((measured.state, name, text));
            }
        }
        for (_, name, text) in notes {
            let _ = writeln!(html, "<p><strong>{name}.</strong> {text}</p>");
        }
        if run.settings.len() > 1 {
            let _ = writeln!(html, "<p>{}</p>", self.corrections(run));
        }
        for unfit in settings.fit(run.input.scale_volts()) {
            let _ = writeln!(html, "<p>{}</p>", escape(&unfit_text(&unfit, language)));
        }
        let _ = writeln!(
            html,
            "<p class=\"small\">{}</p>",
            loop_certainty(settings, language)
        );
    }

    fn counts(&self, run: &Run, settings: &Loop, language: Language) -> String {
        let mut states = BTreeMap::<State, usize>::new();
        for (_, input) in &run.readings {
            *states.entry(settings.measure(input).state).or_default() += 1;
        }
        let mut texts = vec![run.readings.len().to_string()];
        texts.extend(states.into_iter().rev().map(|(state, count)| {
            let (name, _) = loop_state(state, None, language);
            format!("{}: {count}", name.to_lowercase())
        }));
        if !run.gaps.is_empty() {
            let failed = self.t("failed, without a value", "fallidas, sin valor");
            texts.push(format!("{failed}: {}", run.gaps.len()));
        }
        texts.join(" · ")
    }

    fn extremes(&self, html: &mut String, run: &Run, settings: &Loop) {
        let Some(last) = run.readings.last() else {
            return;
        };
        let measured = |input: &Input| input.volts.filter(|_| !input.saturated);
        let known = || run.readings.iter().filter(|own| measured(&own.1).is_some());
        let volts = |own: &&(u64, Input)| measured(&own.1).unwrap_or_default();
        let mut rows = vec![(self.t("Last", "Última"), last)];
        if run.readings.len() > 1 {
            let lowest = known().reduce(|a, b| if volts(&b) < volts(&a) { b } else { a });
            let highest = known().reduce(|a, b| if volts(&b) > volts(&a) { b } else { a });
            rows.extend(lowest.map(|own| (self.t("Lowest", "Menor"), own)));
            rows.extend(highest.map(|own| (self.t("Highest", "Mayor"), own)));
        }
        self.head(
            html,
            &[
                self.t("Reading", "Lectura"),
                self.t("State", "Estado"),
                self.t("Value", "Valor"),
                self.t("From", "Sale de"),
                self.t("Record", "Registro"),
            ],
        );
        let language = self.options.language;
        for (name, (seq, input)) in rows {
            let result: Measurement = settings.measure(input);
            let (state, _) = loop_state(result.state, result.current.map(|o| o.value), language);
            let mut numbers = loop_numbers(settings, &result);
            if numbers.is_empty() {
                numbers.push("—".into());
            }
            let _ = writeln!(
                html,
                "<tr><td>{name}</td><td>{state}</td><td class=\"number\">{}</td><td>{}</td>\
                 <td>{}</td></tr>",
                escape(&numbers.join(" · ")),
                escape(&loop_source(settings, input, language)),
                self.references(&[*seq])
            );
        }
        html.push_str("</table>\n");
    }

    fn corrections(&self, run: &Run) -> String {
        let language = self.options.language;
        let each: Vec<_> = run
            .settings
            .iter()
            .map(|(seq, own)| format!("{} (#{seq})", loop_resistor(own, language)))
            .collect();
        let text = self.t(
            "The technician corrected what was declared, and these values use the last one:",
            "El técnico corrigió lo que se había declarado, y estos valores usan lo último:",
        );
        format!("{text} {}.", escape(&each.join(" → ")))
    }
}

/// The resistor, and whether its tolerance is known.
fn loop_resistor(settings: &Loop, language: Language) -> String {
    let tolerance = match settings.tolerance_percent {
        Some(own) => format!("± {own} %"),
        None => language
            .pick("of unknown tolerance", "de tolerancia desconocida")
            .into(),
    };
    format!("{} Ω {tolerance}", settings.resistor_ohm)
}
