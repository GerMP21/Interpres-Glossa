// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Loops of 4 to 20 mA, over a resistor that the user connected. How to connect it goes
//! before anything else.

use std::{cell::Cell, rc::Rc, time::Duration};

use adw::prelude::*;
use gtk::glib;
use interpres_client::{ApiError, ErrorCode};
use interpres_common::{
    LoopInput, command, declare_loop, loop_certainty, loop_numbers, loop_source, loop_state,
    loop_warnings, read_loop_input, unfit_text,
};
use interpres_decoders::current_loop::{Input, Loop, Span, State};

use crate::{
    bus_page::BusPage,
    text::{fill, gettext, language},
    widgets::{CommandLine, action_button, announce_changes, note, when_pressed},
};

const PERIOD: Duration = Duration::from_secs(1);

/// What measures the voltage on a page.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Source {
    /// The analog channels of the bridge.
    Channels,
    /// An ADS1115 on an I2C bus.
    Ads1115,
}

struct Panel {
    page: glib::WeakRef<BusPage>,
    source: Source,
    open: gtk::Button,
    warnings: gtk::Box,
    accept: gtk::Button,
    form: gtk::Box,
    address: adw::EntryRow,
    input: adw::SpinRow,
    resistor: adw::EntryRow,
    tolerance: adw::EntryRow,
    name: adw::EntryRow,
    low: adw::EntryRow,
    high: adw::EntryRow,
    unit: adw::EntryRow,
    problem: gtk::Label,
    measure: gtk::Button,
    corrects: adw::SwitchRow,
    repeat: adw::SwitchRow,
    results: adw::PreferencesGroup,
    icon: gtk::Image,
    state: adw::ActionRow,
    numbers: adw::ActionRow,
    count: gtk::Label,
    command: CommandLine,
    busy: Cell<bool>,
    read: Cell<u32>,
    failed: Cell<u32>,
}

fn entry(title: &str) -> adw::EntryRow {
    adw::EntryRow::builder()
        .use_markup(false)
        .title(title)
        .build()
}

/// The part of a page that measures a loop with its bus.
#[must_use]
pub fn panel(page: &BusPage, source: Source) -> gtk::Widget {
    let root = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let title = adw::PreferencesGroup::builder()
        .title(gettext("Loop of 4 to 20 mA"))
        .description(gettext(
            "Sensors of pressure, level or flow, over a resistor that you connected.",
        ))
        .build();
    root.append(&title);
    let highest = match source {
        Source::Channels => 2.0,
        Source::Ads1115 => 3.0,
    };
    let state = adw::ActionRow::builder().use_markup(false).build();
    let icon = gtk::Image::new();
    state.add_prefix(&icon);
    let panel = Rc::new(Panel {
        page: page.downgrade(),
        source,
        open: action_button("go-next-symbolic", &gettext("Measure a loop…")),
        warnings: gtk::Box::new(gtk::Orientation::Vertical, 12),
        accept: action_button(
            "object-select-symbolic",
            &gettext("It is connected like this"),
        ),
        form: gtk::Box::new(gtk::Orientation::Vertical, 12),
        address: entry(&gettext("Address of the ADS1115, hexadecimal")),
        input: adw::SpinRow::builder()
            .title(match source {
                Source::Channels => gettext("Channel of the loop"),
                Source::Ads1115 => gettext("Input of the loop"),
            })
            .adjustment(&gtk::Adjustment::new(0.0, 0.0, highest, 1.0, 1.0, 0.0))
            .build(),
        resistor: entry(&gettext("Resistor, in ohms")),
        tolerance: entry(&gettext("Tolerance of the resistor in %, optional")),
        name: entry(&gettext("Name of the sensor, optional")),
        low: entry(&gettext("Its value with 4 mA, optional")),
        high: entry(&gettext("Its value with 20 mA, optional")),
        unit: entry(&gettext("Its unit, optional")),
        problem: note(""),
        measure: action_button(
            "media-playback-start-symbolic",
            &gettext("Measure the loop"),
        ),
        corrects: adw::SwitchRow::builder()
            .title(gettext("Correct the readings before it too"))
            .subtitle(gettext(
                "The report calculates them again with these settings, and says it.",
            ))
            .build(),
        repeat: adw::SwitchRow::builder()
            .title(gettext("Repeat every second"))
            .build(),
        results: adw::PreferencesGroup::builder().visible(false).build(),
        icon,
        state,
        numbers: adw::ActionRow::builder().use_markup(false).build(),
        count: note(""),
        command: CommandLine::new(),
        busy: Cell::default(),
        read: Cell::default(),
        failed: Cell::default(),
    });
    panel.build(&root);
    panel.connect();
    panel.check();
    page.keep(panel);
    root.upcast()
}

impl Panel {
    fn build(&self, root: &gtk::Box) {
        let before = adw::PreferencesGroup::builder()
            .title(gettext("Before you connect it"))
            .build();
        for text in loop_warnings(language()) {
            let row = adw::ActionRow::builder()
                .use_markup(false)
                .title(text)
                .build();
            row.add_prefix(&gtk::Image::from_icon_name("dialog-warning-symbolic"));
            before.add(&row);
        }
        before.set_widget_name("loop-warnings");
        self.warnings.append(&before);
        self.warnings.append(&self.accept);
        self.warnings.set_visible(false);
        let connection = adw::PreferencesGroup::new();
        self.address.set_text("48");
        if self.source == Source::Ads1115 {
            connection.add(&self.address);
        }
        connection.add(&self.input);
        for row in [&self.resistor, &self.tolerance] {
            row.set_input_purpose(gtk::InputPurpose::Number);
            connection.add(row);
        }
        let sensor = adw::PreferencesGroup::builder()
            .title(gettext("Sensor"))
            .description(gettext(
                "From its label. Without them, only the current and the percentage are shown.",
            ))
            .build();
        for row in [&self.name, &self.low, &self.high, &self.unit] {
            sensor.add(row);
        }
        let how = adw::PreferencesGroup::new();
        how.add(&self.repeat);
        how.add(&self.corrects);
        self.state.set_subtitle_selectable(true);
        self.numbers.set_subtitle_selectable(true);
        self.results.set_widget_name("loop-values");
        self.results.add(&self.state);
        self.results.add(&self.numbers);
        for widget in [
            connection.upcast_ref::<gtk::Widget>(),
            sensor.upcast_ref(),
            self.problem.upcast_ref(),
            how.upcast_ref(),
            self.measure.upcast_ref(),
            self.results.upcast_ref(),
            self.count.upcast_ref(),
            self.command.root.upcast_ref(),
        ] {
            self.form.append(widget);
        }
        announce_changes(&self.problem);
        self.count.set_visible(false);
        self.form.set_visible(false);
        root.append(&self.open);
        root.append(&self.warnings);
        root.append(&self.form);
    }

    fn connect(self: &Rc<Self>) {
        when_pressed(&self.open, self, async |panel| {
            panel.open.set_visible(false);
            panel.warnings.set_visible(true);
            panel.accept.grab_focus();
        });
        when_pressed(&self.accept, self, async |panel| {
            // They stay to be read again.
            panel.accept.set_visible(false);
            panel.form.set_visible(true);
            panel.resistor.grab_focus();
        });
        when_pressed(&self.measure, self, async |panel| panel.measure().await);
        for row in [
            &self.address,
            &self.resistor,
            &self.tolerance,
            &self.name,
            &self.low,
            &self.high,
            &self.unit,
        ] {
            let weak = Rc::downgrade(self);
            row.connect_changed(move |_| {
                if let Some(panel) = weak.upgrade() {
                    panel.changed();
                }
            });
        }
        let weak = Rc::downgrade(self);
        self.input.connect_value_notify(move |_| {
            if let Some(panel) = weak.upgrade() {
                panel.changed();
            }
        });
    }

    /// The shown values are of other settings.
    fn changed(&self) {
        self.repeat.set_active(false);
        self.results.set_visible(false);
        self.count.set_visible(false);
        self.command.show("");
        self.check();
    }

    /// The input and what is known about the loop, or what is missing.
    fn settings(&self) -> Result<(LoopInput, Loop), String> {
        let input = self.input.value().to_string();
        let input = match self.source {
            Source::Channels => LoopInput::parse(&input),
            Source::Ads1115 => {
                let address = self.address.text();
                let address = address.trim().trim_start_matches("0x");
                LoopInput::parse(&format!("0x{address}:{input}"))
            }
        };
        let input = input.map_err(|_| gettext("The address of the ADS1115 is not valid."))?;
        let number = |row: &adw::EntryRow| {
            let text = row.text().trim().replace(',', ".");
            if text.is_empty() {
                return Ok(None);
            }
            text.parse::<f64>().map(Some).map_err(|_| {
                fill(
                    &gettext("“{text}” is not a number."),
                    &[("text", row.text().trim())],
                )
            })
        };
        let resistor = number(&self.resistor)?
            .ok_or_else(|| gettext("Write the value of the resistor. It is never assumed."))?;
        let settings = Loop::new(resistor, number(&self.tolerance)?).map_err(|_| {
            gettext("The resistor goes from 1 to 1000 Ω, and its tolerance from 0 to 20 %.")
        })?;
        let span = match (number(&self.low)?, number(&self.high)?) {
            (Some(low), Some(high)) => Some(
                Span::new(low, high, &self.unit.text())
                    .map_err(|_| gettext("The values with 4 and 20 mA must be different."))?,
            ),
            (None, None) => None,
            _ => return Err(gettext("Write both values of the sensor, or none.")),
        };
        let name = self.name.text().trim().to_owned();
        Ok((
            input,
            Loop {
                name,
                span,
                ..settings
            },
        ))
    }

    fn check(&self) {
        let text = match self.settings() {
            Err(problem) => problem,
            Ok((input, settings)) => {
                let unfit = settings.fit(input.scale_volts());
                let unfit = unfit.iter().map(|own| unfit_text(own, language()));
                unfit
                    .map(|own| format!("⚠ {own}"))
                    .collect::<Vec<_>>()
                    .join("\n")
            }
        };
        self.measure
            .set_sensitive(self.settings().is_ok() && !self.busy.get());
        self.problem.set_visible(!text.is_empty());
        self.problem.set_label(&text);
    }

    async fn measure(&self) {
        let Some(page) = self.page.upgrade() else {
            return;
        };
        let Ok((input, settings)) = self.settings() else {
            return;
        };
        self.busy.set(true);
        self.check();
        self.read.set(0);
        self.failed.set(0);
        let started = self.start(&page, input, &settings).await;
        if page.report(started) == Some(true) {
            self.corrects.set_active(false);
            while self.once(&page, input, &settings).await && self.repeat.is_active() {
                glib::timeout_future(PERIOD).await;
                // It does not measure what nobody sees, nor with settings that changed.
                if !self.repeat.is_active() || !page.is_mapped() || !page.is_ready() {
                    break;
                }
            }
        }
        self.repeat.set_active(false);
        self.busy.set(false);
        self.check();
    }

    /// Records the settings, or nothing if the user did not allow the write.
    async fn start(
        &self,
        page: &BusPage,
        input: LoopInput,
        settings: &Loop,
    ) -> Result<bool, ApiError> {
        let lease = page.lease();
        lease.take().await?;
        if self.source == Source::Ads1115 && !page.ensure_voltage().await? {
            return Ok(false);
        }
        let (bus, settings) = (lease.bus().to_owned(), settings.clone());
        let corrects = self.corrects.is_active();
        lease
            .daemon()
            .call(move |client| async move {
                declare_loop(&client, &bus, input, &settings, corrects).await
            })
            .await?;
        Ok(true)
    }

    /// Measures once. Whether it can go on.
    async fn once(&self, page: &BusPage, input: LoopInput, settings: &Loop) -> bool {
        let lease = page.lease();
        let bus = lease.bus().to_owned();
        let result = lease
            .daemon()
            .call(move |client| async move {
                let allowed = |_| std::future::ready(Ok(()));
                read_loop_input(&client, &bus, input, None, allowed).await
            })
            .await;
        // Somebody changed the form meanwhile.
        if self.settings().ok().as_ref() != Some(&(input, settings.clone())) {
            return false;
        }
        let gap = result.as_ref().is_err_and(|error| {
            matches!(
                error.code,
                ErrorCode::Timeout | ErrorCode::NoResponse | ErrorCode::BusFailure
            )
        });
        let goes_on = match result {
            Ok(measured) => {
                self.read.set(self.read.get() + 1);
                self.show(settings, &measured);
                true
            }
            Err(error) if gap && self.repeat.is_active() => {
                self.failed.set(self.failed.get() + 1);
                self.show_state(
                    "dialog-error-symbolic",
                    &gettext("No reading"),
                    &error.message,
                );
                self.numbers.set_visible(false);
                true
            }
            Err(error) => {
                self.results.set_visible(false);
                page.report::<()>(Err(error));
                false
            }
        };
        let text = gettext("Readings: {n} · failed, without a value: {failed}");
        self.count.set_label(&fill(
            &text,
            &[
                ("n", &self.read.get().to_string()),
                ("failed", &self.failed.get().to_string()),
            ],
        ));
        self.count
            .set_visible(self.read.get() + self.failed.get() > 1);
        let voltage = page.lease().voltage().map(|check| check.declared_mv);
        self.command.show(&command::loop_read(
            page.lease().bus(),
            input,
            settings,
            voltage,
        ));
        goes_on
    }

    fn show_state(&self, icon: &str, title: &str, text: &str) {
        self.icon.set_icon_name(Some(icon));
        self.state.set_title(title);
        self.state.set_subtitle(text);
        self.results.set_visible(true);
    }

    fn show(&self, settings: &Loop, input: &Input) {
        let result = settings.measure(input);
        let current = result.current.map(|own| own.value);
        let (title, text) = loop_state(result.state, current, language());
        // Each one has its own shape, besides its text.
        let icon = match result.state {
            State::Normal => "object-select-symbolic",
            State::Limit => "dialog-information-symbolic",
            State::Unclear | State::NoReference => "dialog-question-symbolic",
            State::Fault => "dialog-warning-symbolic",
            State::Open => "network-offline-symbolic",
            State::Saturated => "dialog-error-symbolic",
        };
        self.show_state(icon, title, text);
        let numbers = loop_numbers(settings, &result);
        self.numbers.set_title(&if numbers.is_empty() {
            gettext("The current is not known")
        } else {
            numbers.join(" · ")
        });
        self.numbers.set_subtitle(&format!(
            "{}\n{}",
            loop_source(settings, input, language()),
            loop_certainty(settings, language())
        ));
        self.numbers.set_visible(true);
    }
}
