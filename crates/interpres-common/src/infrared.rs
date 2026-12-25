// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Files with one infrared code, in the text that `ir-ctl(1)` reads and writes:
//! `pulse 9000`, `space 4500`, `carrier 38000` and comments with `#`.

use std::fmt::Write as _;

use interpres_client::IrCode;

/// Marks a code that must not be sent. Other programs see a comment.
const INCOMPLETE: &str = "# interpres: incomplete:";

/// Longest file that is read.
pub const MAX_FILE: u64 = 64 * 1024;

/// Writes a code as a file.
#[must_use]
pub fn write(code: &IrCode) -> String {
    let mut text = String::new();
    if !code.complete {
        let _ = writeln!(text, "{INCOMPLETE} {}", code.reason);
    }
    if code.carrier_hz != 0 {
        let _ = writeln!(text, "carrier {}", code.carrier_hz);
    }
    for (index, time) in code.times_us.iter().enumerate() {
        let kind = if index % 2 == 0 { "pulse" } else { "space" };
        let _ = writeln!(text, "{kind} {time}");
    }
    text
}

/// Reads a file with one code.
///
/// # Errors
///
/// Says which line is wrong. Nothing is guessed.
pub fn read(text: &str) -> Result<IrCode, String> {
    let mut code = IrCode {
        times_us: Vec::new(),
        carrier_hz: 0,
        complete: true,
        reason: String::new(),
    };
    for (index, line) in text.lines().enumerate() {
        let wrong = |what: &str| Err(format!("line {}: {what}", index + 1));
        if let Some(reason) = line.strip_prefix(INCOMPLETE) {
            code.complete = false;
            reason.trim().clone_into(&mut code.reason);
            continue;
        }
        let line = line.split('#').next().unwrap_or_default();
        let words: Vec<_> = line.split_whitespace().collect();
        let (kind, value) = match words[..] {
            [] => continue,
            [kind, value] => (kind, value),
            _ => return wrong("it is not `pulse`, `space` or `carrier` with a number"),
        };
        if !["carrier", "timeout", "pulse", "space"].contains(&kind) {
            return wrong("only `pulse`, `space`, `carrier` and `timeout` are understood");
        }
        let Ok(value) = value.parse::<u32>() else {
            return wrong("the time is not a number");
        };
        let pulse = code.times_us.len().is_multiple_of(2);
        match kind {
            "carrier" => code.carrier_hz = value,
            // What was not seen after the end is not part of the code.
            "timeout" => {}
            "pulse" if pulse => code.times_us.push(value),
            "space" if !pulse => code.times_us.push(value),
            _ => return wrong("pulses and spaces must alternate, from a pulse"),
        }
    }
    // Other programs can end with the silence.
    if code.times_us.len().is_multiple_of(2) {
        code.times_us.pop();
    }
    if code.times_us.is_empty() {
        return Err("there is no code in it".into());
    }
    Ok(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code() -> IrCode {
        IrCode {
            times_us: vec![9000, 4500, 560],
            carrier_hz: 38_000,
            complete: true,
            reason: String::new(),
        }
    }

    #[test]
    fn a_file_has_the_same_code() {
        let text = write(&code());
        assert_eq!(text, "carrier 38000\npulse 9000\nspace 4500\npulse 560\n");
        assert_eq!(read(&text), Ok(code()));
        let other = "# TV\npulse 9000\nspace 4500 # start\n\npulse 560\nspace 40000\n";
        let same = IrCode {
            carrier_hz: 0,
            ..code()
        };
        assert_eq!(read(other), Ok(same));
    }

    #[test]
    fn an_incomplete_code_stays_incomplete() {
        let cut = IrCode {
            complete: false,
            reason: "some of it was lost".into(),
            ..code()
        };
        assert_eq!(read(&write(&cut)), Ok(cut));
    }

    #[test]
    fn a_wrong_file_is_refused_with_its_line() {
        for (text, what) in [
            ("space 1", "line 1: pulses and spaces must alternate"),
            (
                "pulse 1\npulse 2",
                "line 2: pulses and spaces must alternate",
            ),
            ("pulse 1\nspace x", "line 2: the time is not a number"),
            ("pulse -4", "line 1: the time is not a number"),
            ("pulse", "line 1: it is not"),
            ("scancode nec:0x1", "line 1: only"),
            ("scancode 4", "line 1: only"),
            ("# nothing", "no code"),
        ] {
            let error = read(text).expect_err("it is wrong");
            assert!(error.contains(what), "{text}: {error}");
        }
    }
}
