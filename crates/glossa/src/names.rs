// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Words of the decoders, which the interface translates. They are listed here so
//! that the translators find them.

use crate::text::gettext;

/// Translates a word of a decoder. One that is not listed, for example from a file
/// of the user, stays as it is.
#[must_use]
pub fn translated(word: &str) -> String {
    if word.is_empty() {
        return String::new();
    }
    gettext(word)
}

/// Everything that can be translated.
#[must_use]
pub fn listed() -> Vec<String> {
    vec![
        // Parameters of J1939.
        gettext("Driver's demand engine torque"),
        gettext("Actual engine torque"),
        gettext("Engine speed"),
        gettext("Accelerator pedal position"),
        gettext("Engine load at current speed"),
        gettext("Nominal friction torque"),
        gettext("Engine total hours"),
        gettext("Engine total fuel used"),
        gettext("Engine coolant temperature"),
        gettext("Engine fuel temperature"),
        gettext("Engine oil temperature"),
        gettext("Engine fuel delivery pressure"),
        gettext("Engine oil level"),
        gettext("Engine oil pressure"),
        gettext("Engine coolant level"),
        gettext("Wheel-based vehicle speed"),
        gettext("Engine fuel rate"),
        gettext("Barometric pressure"),
        gettext("Engine intake manifold pressure"),
        gettext("Engine intake manifold temperature"),
        gettext("Engine intake air pressure"),
        gettext("Engine exhaust gas temperature"),
        gettext("Battery potential"),
        gettext("Key switch battery potential"),
        // Failure modes.
        gettext("above normal (most severe)"),
        gettext("below normal (most severe)"),
        gettext("erratic data"),
        gettext("voltage above normal"),
        gettext("voltage below normal"),
        gettext("current below normal"),
        gettext("current above normal"),
        gettext("the mechanical system does not respond"),
        gettext("abnormal frequency"),
        gettext("abnormal update rate"),
        gettext("abnormal rate of change"),
        gettext("unknown cause"),
        gettext("bad intelligent device"),
        gettext("out of calibration"),
        gettext("special instructions"),
        gettext("above normal (least severe)"),
        gettext("above normal (moderately severe)"),
        gettext("below normal (least severe)"),
        gettext("below normal (moderately severe)"),
        gettext("wrong data received from the network"),
        gettext("data drifted high"),
        gettext("data drifted low"),
        gettext("the condition exists"),
        gettext("reserved code"),
        // Lamps.
        gettext("malfunction"),
        gettext("red stop"),
        gettext("amber warning"),
        gettext("protection"),
        // Why a message is incomplete.
        gettext("the capture ended"),
        gettext("it stopped"),
        gettext("another one started"),
        gettext("a device cancelled it"),
        gettext("some packets were not heard"),
        gettext("frames were lost while it arrived"),
        gettext("its size is wrong"),
        // Functions and industries of ISOBUS.
        gettext("engine"),
        gettext("transmission"),
        gettext("rear power take-off"),
        gettext("brakes"),
        gettext("steering"),
        gettext("instrument cluster"),
        gettext("cab climate"),
        gettext("navigation"),
        gettext("network interconnection"),
        gettext("body"),
        gettext("off-vehicle gateway"),
        gettext("virtual terminal"),
        gettext("system monitor"),
        gettext("file server or printer"),
        gettext("input and output"),
        gettext("display"),
        gettext("operator controls"),
        gettext("task controller"),
        gettext("tractor"),
        gettext("TIM server"),
        gettext("any industry"),
        gettext("road vehicles"),
        gettext("agriculture and forestry"),
        gettext("construction"),
        gettext("marine"),
        gettext("industrial"),
        gettext("reserved"),
        // Functions and exceptions of Modbus.
        gettext("read coils"),
        gettext("read discrete inputs"),
        gettext("read holding registers"),
        gettext("read input registers"),
        gettext("write a coil"),
        gettext("write a register"),
        gettext("read the exception status"),
        gettext("diagnostics"),
        gettext("read the event counter"),
        gettext("write coils"),
        gettext("write registers"),
        gettext("identify"),
        gettext("change bits of a register"),
        gettext("read and write registers"),
        gettext("read the identification"),
        gettext("unknown function"),
        gettext("it does not have this function"),
        gettext("it does not have this address"),
        gettext("wrong value"),
        gettext("the device failed"),
        gettext("accepted, and it needs more time"),
        gettext("it is busy"),
        gettext("memory error"),
        gettext("the gateway has no path"),
        gettext("the device behind the gateway did not respond"),
        gettext("unknown code"),
    ]
}

#[cfg(test)]
mod tests {
    use interpres_decoders::{
        isobus::Name,
        j1939::{Fault, Table},
        modbus,
    };

    use super::*;

    #[test]
    fn every_word_of_the_decoders_is_listed() {
        let listed = listed();
        let check = |word: &str| assert!(listed.iter().any(|own| own == word), "{word}");
        for definition in Table::base().definitions() {
            check(&definition.name);
        }
        for fmi in 0..32 {
            let fault = Fault {
                spn: 1,
                fmi,
                occurrences: None,
                ambiguous_spn: false,
            };
            check(fault.failure());
        }
        for industry in 0..8_u64 {
            for function in 0..=255_u64 {
                let name = Name(industry << 60 | function << 40);
                check(name.industry());
                if let Some(function) = name.function_name() {
                    check(function);
                }
            }
        }
        for code in 0..=255 {
            check(modbus::function_name(code));
            check(modbus::exception_name(code));
        }
        for (lamp, _) in interpres_decoders::j1939::faults(&[0; 8])
            .expect("it is valid")
            .lamps
        {
            check(lamp);
        }
    }
}
