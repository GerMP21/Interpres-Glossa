// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What is said about the values of a chip, for every client and for the report.

use interpres_decoders::profiles::{Mark, Profile, Quantity, Reading, Settings, Values};
use jiff::{Unit, civil::DateTime, tz::Offset};

use crate::report::Language;

/// Both languages of every text of the profiles. A test fails if one is missing.
const SPANISH: &[(&str, &str)] = &[
    // Quantities.
    ("Temperature", "Temperatura"),
    ("Pressure", "Presión"),
    ("Humidity", "Humedad"),
    ("Shunt voltage", "Tensión del shunt"),
    ("Supply voltage", "Tensión de alimentación"),
    ("Current", "Corriente"),
    ("Voltage", "Tensión"),
    ("Date and time", "Fecha y hora"),
    ("Century bit", "Bit de siglo"),
    // Settings.
    ("Shunt resistor", "Resistencia shunt"),
    (
        "The one that the current goes through. Many modules have 0.1 Ω, marked R100. Measure it \
         or read it: it is not assumed.",
        "Por la que pasa la corriente. Muchos módulos tienen 0.1 Ω, marcada R100. Medila o leela: \
         no se supone.",
    ),
    ("Input", "Entrada"),
    (
        "One input against GND, or the difference between two",
        "Una entrada contra GND, o la diferencia entre dos",
    ),
    ("Range", "Rango"),
    (
        "The highest voltage of the scale, to both sides of 0. A smaller one sees smaller \
         changes. It does not protect the input.",
        "La mayor tensión de la escala, a ambos lados de 0. Uno menor ve cambios más chicos. No \
         protege la entrada.",
    ),
    (
        "No input can be over the supply of the chip plus 0.3 V, nor under -0.3 V, whatever the \
         range is",
        "Ninguna entrada puede superar la alimentación del chip más 0.3 V, ni bajar de -0.3 V, \
         sea cual sea el rango",
    ),
    // Why a chip cannot be confirmed.
    (
        "Every address of an INA219, from 0x40 to 0x4f, is also used by other chips",
        "Otros chips también usan todas las direcciones de un INA219, de 0x40 a 0x4f",
    ),
    (
        "Nothing in the registers of an ADS1115 is fixed, and other chips use its addresses, \
         from 0x48 to 0x4b",
        "Nada es fijo en los registros de un ADS1115, y otros chips usan sus direcciones, de \
         0x48 a 0x4b",
    ),
    (
        "Other chips use its addresses, 0x44 and 0x45, and other sensors of the same maker \
         answer in the same way",
        "Otros chips usan sus direcciones, 0x44 y 0x45, y otros sensores del mismo fabricante \
         responden igual",
    ),
    (
        "Other clocks and motion sensors use its address, 0x68",
        "Otros relojes y sensores de movimiento usan su dirección, 0x68",
    ),
    // What each write does.
    (
        "takes one measurement, after which the chip sleeps again",
        "hace una medición, y después el chip vuelve a dormir",
    ),
    (
        "measures one input once, after which the chip sleeps again. On another chip it would \
         change something else",
        "mide una entrada una vez, y después el chip vuelve a dormir. En otro chip cambiaría \
         otra cosa",
    ),
    (
        "measures once and changes nothing that lasts. On another chip it would do something else",
        "mide una vez y no cambia nada que dure. En otro chip haría otra cosa",
    ),
    // Notices.
    (
        "Its configuration is not the one that it has when it is powered",
        "Su configuración no es la que tiene al encenderse",
    ),
    (
        "It is off or its converter is off, so it does not measure",
        "Está apagado o su conversor lo está, así que no mide",
    ),
    (
        "It does not say that a measurement ended, so these can be old",
        "No dice que haya terminado una medición, así que estos valores pueden ser viejos",
    ),
    (
        "Its own calculation overflowed. These values do not use it",
        "Su propio cálculo se desbordó. Estos valores no lo usan",
    ),
    (
        "It keeps two digits of the year, and no time zone",
        "Guarda dos dígitos del año, y ninguna zona horaria",
    ),
    (
        "The clock stopped at some moment, so its date is not reliable",
        "El reloj se detuvo en algún momento, así que su fecha no es confiable",
    ),
    // Marks.
    (
        "the current is higher than this chip can measure",
        "la corriente es mayor de lo que este chip puede medir",
    ),
    (
        "the voltage is over the scale that somebody chose",
        "la tensión supera la escala que alguien eligió",
    ),
    (
        "use a wider range, if the input is not over the supply of the chip",
        "usá un rango mayor, si la entrada no supera la alimentación del chip",
    ),
    (
        "the sensor can be broken or wet",
        "el sensor puede estar roto o mojado",
    ),
    ("the clock stopped", "el reloj se detuvo"),
];

/// A text of a profile in the language of the reader.
#[must_use]
pub fn chip_words(text: &str, language: Language) -> &str {
    if language == Language::English {
        return text;
    }
    let known = SPANISH.iter().find(|(english, _)| *english == text);
    known.map_or(text, |(_, spanish)| spanish)
}

/// Why a value has to be read with care, or nothing.
#[must_use]
pub fn quantity_note(profile: &Profile, quantity: &Quantity, language: Language) -> String {
    let (mark, english, spanish) = match quantity.mark {
        Some(Mark::Saturated(why)) => (
            why,
            "the end of the scale, so it can be further:",
            "fin de la escala, así que puede ser mayor:",
        ),
        Some(Mark::Unreliable(why)) => (why, "not reliable:", "no es confiable:"),
        Some(Mark::Needs(name)) => {
            let setting = profile.settings.iter().find(|own| own.name == name);
            let title = setting.map_or(name, |setting| setting.title);
            let title = chip_words(title, language).to_lowercase();
            return match language {
                Language::English => format!("it needs the {title}, in the setting {name}"),
                Language::Spanish => format!("necesita la {title}, en el ajuste {name}"),
            };
        }
        None => {
            return match (&quantity.reading, language) {
                (Reading::Missing, Language::English) => "not measured by the chip",
                (Reading::Missing, Language::Spanish) => "el chip no lo midió",
                _ if !quantity.out_of_range() => "",
                (_, Language::English) => "outside the range of the chip",
                (_, Language::Spanish) => "fuera del rango del chip",
            }
            .into();
        }
    };
    format!(
        "{} {}",
        language.pick(english, spanish),
        chip_words(mark, language)
    )
}

/// What to know about all the values: first, that the chip could not be confirmed.
#[must_use]
pub fn chip_notices(
    profile: &Profile,
    settings: &Settings,
    values: &Values,
    language: Language,
) -> Vec<String> {
    let mut notices = Vec::new();
    if let Some(reason) = profile.unconfirmed() {
        let text = language.pick(
            "It could not be confirmed that this is the chip, because it has no identifier.",
            "No se pudo confirmar que sea este chip, porque no tiene identificador.",
        );
        notices.push(format!("{text} {}.", chip_words(reason, language)));
    }
    let used: Vec<_> = settings
        .iter()
        .map(|(setting, value)| {
            let title = chip_words(setting.title, language);
            format!("{title} {value} {}", setting.unit())
                .trim_end()
                .to_owned()
        })
        .collect();
    if !used.is_empty() {
        let text = language.pick("Chosen by the user", "Elegido por el usuario");
        notices.push(format!("{text}: {}.", used.join(", ")));
    }
    let own = values.notices.iter();
    notices.extend(own.map(|text| format!("{}.", chip_words(text, language))));
    notices
}

/// How far the date of a clock is from this computer, as local time and as UTC: the
/// clock does not know which one it keeps. Nothing if it is not a date.
#[must_use]
pub fn clock_difference(date: &str, language: Language) -> Option<String> {
    difference(date, &jiff::ZonedDateTime::now(), language)
}

fn difference(date: &str, now: &jiff::ZonedDateTime, language: Language) -> Option<String> {
    let clock: DateTime = DateTime::strptime("%Y-%m-%d %H:%M:%S", date).ok()?;
    let from = |other: DateTime| {
        let other = other.round(Unit::Second).ok()?;
        let seconds = clock.duration_since(other).as_secs();
        let size = seconds.unsigned_abs();
        let (days, hours, minutes) = (size / 86400, size / 3600 % 24, size / 60 % 60);
        let days = if days > 0 {
            format!("{days} d ")
        } else {
            String::new()
        };
        let size = format!("{days}{hours:02}:{minutes:02}:{:02}", size % 60);
        Some(match (seconds.signum(), language) {
            (0, Language::English) => "the same as".to_owned(),
            (0, Language::Spanish) => "igual que".into(),
            (1, Language::English) => format!("{size} ahead of"),
            (1, Language::Spanish) => format!("{size} adelantado a"),
            (_, Language::English) => format!("{size} behind"),
            (_, Language::Spanish) => format!("{size} atrasado de"),
        })
    };
    let (local, utc) = (
        from(now.datetime())?,
        from(Offset::UTC.to_datetime(now.timestamp()))?,
    );
    Some(match language {
        Language::English => format!(
            "The clock is {local} the local time of this computer, and {utc} UTC. It does not say \
             which one it keeps"
        ),
        Language::Spanish => format!(
            "El reloj está {local} la hora local de esta computadora, y {utc} UTC. No dice cuál \
             de las dos lleva"
        ),
    })
}

#[cfg(test)]
mod tests {
    use interpres_decoders::profiles::{self, PROFILES, Recognition, Step};

    use super::*;

    fn translated(text: &str) {
        let known = SPANISH.iter().any(|(english, _)| *english == text);
        assert!(known, "{text:?} has no translation");
    }

    #[test]
    fn every_text_of_the_profiles_is_translated() {
        for profile in PROFILES {
            for setting in profile.settings {
                translated(setting.title);
                translated(setting.explanation);
            }
            profile.warning.into_iter().for_each(translated);
            if let Recognition::Content { reason, .. } = profile.recognition {
                translated(reason);
            }
            for step in (profile.steps)(&profile.settings(&[]).expect("valid")) {
                if let Step::Write(write) = step {
                    translated(write.explanation);
                }
            }
        }
        // Each possible notice and mark.
        let ina219: Vec<[u16; 3]> = vec![
            [0x399f, 1000, 0],
            [0x3998, 0x8300, 3],
            [0x199f, 0, 4000 << 3],
            [0x399e, 0, 2],
        ];
        for words in ina219 {
            let blocks = words.map(|word| word.to_be_bytes().to_vec());
            seen(&profiles::INA219, &blocks);
        }
        seen(&profiles::ADS1115, &[vec![0xc3, 0x83], vec![0x7f, 0xff]]);
        seen(
            &profiles::SHT31,
            &[vec![0xff, 0xff, 0xac, 0xff, 0xff, 0xac]],
        );
        let mut clock = vec![0, 0, 0, 1, 1, 1, 0];
        clock.resize(19, 0);
        clock[0x0f] = 0x80;
        seen(&profiles::DS3231, &[clock]);
    }

    fn seen(profile: &Profile, blocks: &[Vec<u8>]) {
        let settings = profile.settings(&[]).expect("valid");
        let values = profile.values(blocks, &settings).expect("possible");
        values.notices.iter().copied().for_each(translated);
        for quantity in &values.quantities {
            translated(quantity.name);
            if let Some(Mark::Saturated(why) | Mark::Unreliable(why)) = quantity.mark {
                translated(why);
            }
        }
    }

    #[test]
    fn a_clock_is_compared_with_both_times() {
        let now: jiff::ZonedDateTime = "2026-12-26T22:10:05-03:00[-03:00]".parse().expect("valid");
        let said = |date| difference(date, &now, Language::English);
        let same = said("2026-12-26 22:10:05").expect("a date");
        assert!(same.contains("the same as the local time"), "{same}");
        assert!(same.contains("03:00:00 behind UTC"), "{same}");
        let utc = said("2026-12-27 01:10:08").expect("a date");
        assert!(utc.contains("03:00:03 ahead of the local"), "{utc}");
        assert!(utc.contains("00:00:03 ahead of UTC"), "{utc}");
        let old = said("2000-01-01 00:00:00").expect("a date");
        assert!(old.contains("9856 d 22:10:05 behind the local"), "{old}");
        assert_eq!(said("1"), None);
    }
}
