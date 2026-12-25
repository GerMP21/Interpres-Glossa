// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The speed and format of a serial line.

use std::{cell::RefCell, rc::Rc};

use adw::prelude::*;
use gtk::glib;
use interpres_client::{UartParity, UartSettings};
use interpres_decoders::speed::SPEEDS;

use crate::{bus_page::BusPage, text::gettext};

/// Usual formats. The first is the most common.
pub const FORMATS: &[&str] = &["8N1", "7E1", "7O1", "8E1", "8O1", "8N2"];

pub struct PortForm {
    pub group: adw::PreferencesGroup,
    speeds: Vec<u32>,
    speed: adw::ComboRow,
    other: adw::EntryRow,
    formats: &'static [&'static str],
    format: adw::ComboRow,
    page: RefCell<glib::WeakRef<BusPage>>,
}

impl PortForm {
    /// `baud` and the first of `formats` are chosen at the beginning.
    #[must_use]
    pub fn new(baud: u32, formats: &'static [&'static str]) -> Rc<Self> {
        let mut speeds = [&SPEEDS[..], &[1200, 2400, 4800]].concat();
        speeds.sort_unstable();
        let mut names: Vec<_> = speeds.iter().map(u32::to_string).collect();
        names.push(gettext("Another…"));
        let names: Vec<_> = names.iter().map(String::as_str).collect();
        let speed = adw::ComboRow::builder()
            .title(gettext("Speed, in baud"))
            .model(&gtk::StringList::new(&names))
            .build();
        let other = adw::EntryRow::builder()
            .title(gettext("Another speed, in baud"))
            .input_purpose(gtk::InputPurpose::Digits)
            .visible(false)
            .build();
        let format = adw::ComboRow::builder()
            .title(gettext("Format"))
            .subtitle(gettext("Data bits, parity and stop bits"))
            .model(&gtk::StringList::new(formats))
            .build();
        let group = adw::PreferencesGroup::builder()
            .title(gettext("Port"))
            .build();
        group.add(&speed);
        group.add(&other);
        group.add(&format);
        let form = Rc::new(Self {
            group,
            speeds,
            speed,
            other,
            formats,
            format,
            page: RefCell::default(),
        });
        let weak = Rc::downgrade(&form);
        form.speed.connect_selected_notify(move |speed| {
            if let Some(form) = weak.upgrade() {
                let other = speed.selected() as usize == form.speeds.len();
                form.other.set_visible(other);
                form.summarize();
            }
        });
        let weak = Rc::downgrade(&form);
        form.format.connect_selected_notify(move |_| {
            if let Some(form) = weak.upgrade() {
                form.summarize();
            }
        });
        let weak = Rc::downgrade(&form);
        form.other.connect_changed(move |other| {
            if other.text().is_empty() || parse_speed(&other.text()).is_some() {
                other.remove_css_class("error");
            } else {
                other.add_css_class("error");
            }
            if let Some(form) = weak.upgrade() {
                form.summarize();
            }
        });
        form.set(baud, formats[0]);
        form
    }

    /// Puts the form with the settings of a page.
    pub fn add_to(&self, page: &BusPage) {
        page.add_settings(&self.group);
        self.page.replace(page.downgrade());
        self.summarize();
    }

    fn summarize(&self) {
        let page = self.page.borrow().upgrade();
        let Some(page) = page else { return };
        let speed = match self.speed() {
            Some(baud) => baud.to_string(),
            None => gettext("speed not chosen"),
        };
        page.summarize(&format!("{speed} {}", self.format()));
    }

    fn speed(&self) -> Option<u32> {
        let known = self.speeds.get(self.speed.selected() as usize).copied();
        known.or_else(|| parse_speed(&self.other.text()))
    }

    fn format(&self) -> &'static str {
        let chosen = self.formats.get(self.format.selected() as usize);
        chosen.unwrap_or(&self.formats[0])
    }

    pub fn set(&self, baud: u32, format: &str) {
        let known = self.speeds.iter().position(|speed| *speed == baud);
        if known.is_none() {
            self.other.set_text(&baud.to_string());
        }
        let position = known.unwrap_or(self.speeds.len());
        self.speed
            .set_selected(u32::try_from(position).unwrap_or(0));
        if let Some(position) = self.formats.iter().position(|known| *known == format) {
            self.format
                .set_selected(u32::try_from(position).unwrap_or(0));
        }
    }

    /// What the user chose, or nothing if the speed is not a number.
    #[must_use]
    pub fn settings(&self) -> Option<UartSettings> {
        let baud = self.speed();
        if baud.is_none() {
            if let Some(page) = self.page.borrow().upgrade() {
                page.open_settings();
            }
            self.other.add_css_class("error");
            self.other.grab_focus();
        }
        settings(baud?, self.format())
    }
}

fn parse_speed(text: &str) -> Option<u32> {
    text.trim().parse().ok().filter(|baud| *baud > 0)
}

/// Understands a format such as `8N1`.
fn settings(baud: u32, format: &str) -> Option<UartSettings> {
    let [data, parity, stop] = format.as_bytes() else {
        return None;
    };
    Some(UartSettings {
        baud,
        data_bits: data - b'0',
        parity: match parity {
            b'E' => UartParity::Even,
            b'O' => UartParity::Odd,
            _ => UartParity::None,
        },
        stop_bits: stop - b'0',
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_mean_what_they_say() {
        for format in FORMATS {
            let settings = settings(9600, format).expect("it is valid");
            assert_eq!(settings.format(), *format);
        }
        assert_eq!(parse_speed(" 31250 "), Some(31250));
        assert!(parse_speed("0").is_none() && parse_speed("fast").is_none());
    }
}
