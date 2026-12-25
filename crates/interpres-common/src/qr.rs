// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! QR codes, created here so that no online service sees what they say.

use qrcodegen::{QrCode, QrCodeEcc};

/// Light modules around a code, which readers need.
const MARGIN: i32 = 4;

/// A square of dark and light modules, with its margin.
pub struct Qr {
    code: QrCode,
}

impl Qr {
    /// Nothing if the text does not fit in a code.
    #[must_use]
    pub fn new(text: &str) -> Option<Self> {
        let code = QrCode::encode_text(text, QrCodeEcc::Low).ok()?;
        Some(Self { code })
    }

    /// Modules of each side.
    #[must_use]
    pub fn size(&self) -> usize {
        usize::try_from(self.code.size() + 2 * MARGIN).unwrap_or_default()
    }

    #[must_use]
    pub fn is_dark(&self, column: usize, row: usize) -> bool {
        let module = |at: usize| i32::try_from(at).map_or(-1, |at| at - MARGIN);
        self.code.get_module(module(column), module(row))
    }

    /// Two rows of modules in each line, for a terminal. The colors are always the
    /// same, since a code with them swapped is not read by every program.
    #[must_use]
    pub fn terminal(&self) -> String {
        let mut text = String::new();
        for row in (0..self.size()).step_by(2) {
            text.push_str("\x1b[30;107m");
            for column in 0..self.size() {
                let below = row + 1 < self.size() && self.is_dark(column, row + 1);
                text.push(match (self.is_dark(column, row), below) {
                    (true, true) => '█',
                    (true, false) => '▀',
                    (false, true) => '▄',
                    (false, false) => ' ',
                });
            }
            text.push_str("\x1b[0m\n");
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_has_its_corners_and_its_margin() {
        let code = Qr::new("interpres://").expect("it fits");
        let size = code.size();
        assert_eq!(size, 21 + 8);
        // The squares that readers look for, in three corners.
        for (column, row) in [(4, 4), (size - 5, 4), (4, size - 5)] {
            assert!(code.is_dark(column, row));
        }
        for at in 0..size {
            assert!(!code.is_dark(at, 3) && !code.is_dark(3, at));
        }
        assert_eq!(code.terminal().lines().count(), size.div_ceil(2));
        assert!(Qr::new(&"x".repeat(5000)).is_none());
    }
}
