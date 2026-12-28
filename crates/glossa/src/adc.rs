// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Analog inputs: volts, where they come from and why they may be wrong.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use adw::prelude::*;
use gtk::glib;
use interpres_client::{AdcReading, ApiError};

use crate::{
    bus_page::BusPage,
    current_loop::{Source, panel},
    text::{fill, gettext},
    widgets::{column, scrolled},
};

const PERIOD: Duration = Duration::from_secs(1);

struct View {
    page: glib::WeakRef<BusPage>,
    group: adw::PreferencesGroup,
    rows: RefCell<Vec<(u32, adw::ActionRow)>>,
    reference: adw::EntryRow,
    reference_mv: Cell<Option<u32>>,
}

/// Fills the page of a bus.
#[must_use]
pub fn view(page: &BusPage) -> gtk::Widget {
    let content = column();
    let group = adw::PreferencesGroup::builder()
        .title(gettext("Channels"))
        .description(gettext(
            "Never apply more than the supply voltage of the chip, nor less than 0 V. The \
             accuracy is not measured.",
        ))
        .build();
    let reference = adw::EntryRow::builder()
        .title(gettext("Reference that you measured, in volts"))
        .show_apply_button(true)
        .build();
    let options = adw::PreferencesGroup::builder()
        .title(gettext("Reference"))
        .build();
    options.add(&reference);
    content.append(&group);
    page.add_settings(&options);
    content.append(&panel(page, Source::Channels));
    let view = Rc::new(View {
        page: page.downgrade(),
        group,
        rows: RefCell::default(),
        reference,
        reference_mv: Cell::default(),
    });
    view.summarize();
    let weak = Rc::downgrade(&view);
    view.reference.connect_apply(move |_| {
        if let Some(view) = weak.upgrade() {
            view.apply_reference();
        }
    });
    let weak = Rc::downgrade(&view);
    glib::spawn_future_local(async move {
        // It ends with the page, and does not read what nobody sees.
        while let Some(view) = weak.upgrade() {
            view.read().await;
            drop(view);
            glib::timeout_future(PERIOD).await;
        }
    });
    page.keep(view);
    scrolled(&content).upcast()
}

/// Volts as millivolts, with a point or a comma.
#[must_use]
pub fn millivolts(text: &str) -> Option<u32> {
    let volts: f64 = text.trim().replace(',', ".").parse().ok()?;
    let millivolts = (volts * 1000.0).round();
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the range is checked first"
    )]
    (1.0..=100_000.0)
        .contains(&millivolts)
        .then_some(millivolts as u32)
}

impl View {
    fn apply_reference(&self) {
        let text = self.reference.text();
        let value = millivolts(&text);
        if value.is_some() || text.is_empty() {
            self.reference.remove_css_class("error");
            self.reference_mv.set(value);
            self.summarize();
        } else {
            self.reference.add_css_class("error");
        }
    }

    fn summarize(&self) {
        let Some(page) = self.page.upgrade() else {
            return;
        };
        page.summarize(&match self.reference_mv.get() {
            Some(value) => fill(
                &gettext("Reference: {volts} V, measured by you"),
                &[("volts", &(f64::from(value) / 1000.0).to_string())],
            ),
            None => gettext("Reference: the one of the bridge"),
        });
    }

    async fn read(&self) {
        let Some(page) = self.page.upgrade().filter(WidgetExt::is_mapped) else {
            return;
        };
        if !page.is_ready() {
            for (_, row) in self.rows.borrow().iter() {
                row.set_title(&gettext("Unknown"));
            }
            return;
        }
        let known: Vec<_> = self
            .rows
            .borrow()
            .iter()
            .map(|(channel, _)| *channel)
            .collect();
        let readings = read(&page, known, self.reference_mv.get()).await;
        if let Some(readings) = page.report(readings) {
            for reading in &readings {
                self.show(reading);
            }
        }
    }

    fn show(&self, reading: &AdcReading) {
        let mut rows = self.rows.borrow_mut();
        let known = rows
            .iter()
            .position(|(channel, _)| *channel == reading.channel);
        let index = known.unwrap_or_else(|| {
            let row = adw::ActionRow::builder().use_markup(false).build();
            row.set_subtitle_selectable(true);
            self.group.add(&row);
            rows.push((reading.channel, row));
            rows.len() - 1
        });
        let row = &rows[index].1;
        let (title, details) = describe(reading);
        row.set_title(&title);
        row.set_subtitle(&details);
        if reading.saturated {
            row.add_css_class("warning");
        } else {
            row.remove_css_class("warning");
        }
    }
}

/// The value of a reading and everything needed to judge it.
#[must_use]
pub fn describe(reading: &AdcReading) -> (String, String) {
    let value = if reading.scale_known {
        format!("{:.3} V", reading.millivolts / 1000.0)
    } else {
        gettext("volts unknown")
    };
    let title = fill(
        &gettext("Channel {n}: {value}"),
        &[("n", &reading.channel.to_string()), ("value", &value)],
    );
    let mut details = Vec::new();
    if reading.saturated {
        details.push(if reading.raw == reading.max_raw {
            gettext("⚠ At the maximum, so the real voltage may be higher.")
        } else {
            gettext("⚠ At the minimum, so the real voltage may be lower.")
        });
    }
    if !reading.scale_known {
        details.push(gettext(
            "Measure the supply of the bridge and write it in the settings.",
        ));
    }
    let raw = if reading.min_raw < 0 {
        gettext("Raw {raw}, from {min} to {max}, reference: {reference}")
    } else {
        gettext("Raw {raw} of {max}, reference: {reference}")
    };
    details.push(fill(
        &raw,
        &[
            ("raw", &reading.raw.to_string()),
            ("min", &reading.min_raw.to_string()),
            ("max", &reading.max_raw.to_string()),
            ("reference", &reference(&reading.reference)),
        ],
    ));
    details.extend(reading.notes.iter().map(|note| translated(note)));
    (title, details.join("\n"))
}

/// The reference as the daemon wrote it, except for the one of the Pico.
fn reference(text: &str) -> String {
    match text.strip_suffix(", the nominal supply of the board") {
        Some(volts) => fill(
            &gettext("{volts}, the nominal supply of the board"),
            &[("volts", volts)],
        ),
        None => text.to_owned(),
    }
}

/// The notes about the pin of a channel. The others stay as the daemon wrote them.
fn translated(note: &str) -> String {
    let pin = || {
        let own = note.strip_prefix("Channel ")?.strip_suffix('.')?;
        let (channel, pin) = own.split_once(" is ")?;
        (!pin.contains(' ')).then_some([("channel", channel), ("pin", pin)])
    };
    if let Some(parts) = pin() {
        return fill(&gettext("Channel {channel} is {pin}."), &parts);
    }
    let parts = || {
        let (channel, rest) = note.strip_prefix("Channel ")?.split_once(" is number ")?;
        let middle = " of the pins configured as analog, in order from ";
        let (number, first) = rest.strip_suffix('.')?.split_once(middle)?;
        Some([("channel", channel), ("number", number), ("first", first)])
    };
    let Some(parts) = parts() else {
        return note.to_owned();
    };
    let text = gettext(
        "Channel {channel} is number {number} of the pins configured as analog, in order from \
         {first}.",
    );
    fill(&text, &parts)
}

/// Reads some channels, or all the ones of the bridge if none is known yet.
async fn read(
    page: &BusPage,
    known: Vec<u32>,
    reference: Option<u32>,
) -> Result<Vec<AdcReading>, ApiError> {
    let lease = page.lease();
    lease.take().await?;
    let bus = lease.bus().to_owned();
    let read = |client: interpres_client::Client| async move {
        let channels = if known.is_empty() {
            client.adc_channels(&bus).await?
        } else {
            known
        };
        let mut readings = Vec::new();
        for channel in channels {
            readings.push(client.adc_read(&bus, channel, reference).await?);
        }
        Ok(readings)
    };
    lease.daemon().call(read).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn references_are_volts() {
        assert_eq!(millivolts("5.04"), Some(5040));
        assert_eq!(millivolts(" 3,3 "), Some(3300));
        for text in ["", "0", "-5", "NaN", "inf", "1e9", "5 V"] {
            assert_eq!(millivolts(text), None, "{text}");
        }
    }
}
