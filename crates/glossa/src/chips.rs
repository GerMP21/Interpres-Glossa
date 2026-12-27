// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Known I2C chips: what they need to be told, and their values with units.

use std::cell::RefCell;

use adw::prelude::*;
use gtk::accessible::Property;
use interpres_client::{ApiError, ErrorCode};
use interpres_common::{
    ChipValues, chip_notices, chip_words, clock_difference, command, quantity_note, read_chip,
};
use interpres_decoders::profiles::{
    DATE, PROFILES, Profile, Quantity, Setting, SettingKind, Settings, Step, Write,
};

use crate::{
    bus_page::BusPage,
    log::hex,
    text::{fill, gettext, language},
    widgets::{CommandLine, ask},
};

/// Where a setting is chosen.
enum Input {
    Choice(adw::ComboRow, &'static [&'static str]),
    Number(adw::EntryRow),
}

impl Input {
    fn new(setting: &Setting) -> Self {
        let title = chip_words(setting.title, language());
        match setting.kind {
            SettingKind::Choice { unit, options } => {
                let texts = options.iter();
                let texts: Vec<_> = texts
                    .map(|option| match unit {
                        "" => (*option).to_owned(),
                        unit => format!("±{option} {unit}"),
                    })
                    .collect();
                let texts: Vec<_> = texts.iter().map(String::as_str).collect();
                let usual = options.iter().position(|own| Some(*own) == setting.usual);
                let usual = usual.and_then(|index| u32::try_from(index).ok());
                let row = adw::ComboRow::builder()
                    .use_markup(false)
                    .title(title)
                    .subtitle(chip_words(setting.explanation, language()))
                    .model(&gtk::StringList::new(&texts))
                    .selected(usual.unwrap_or_default())
                    .build();
                Self::Choice(row, options)
            }
            SettingKind::Number { unit, .. } => Self::Number(
                adw::EntryRow::builder()
                    .use_markup(false)
                    .title(format!("{title}, {unit}"))
                    .input_purpose(gtk::InputPurpose::Number)
                    .build(),
            ),
        }
    }

    /// What was chosen, or nothing.
    fn text(&self) -> Option<String> {
        match self {
            Self::Choice(row, options) => {
                let index = usize::try_from(row.selected()).ok()?;
                options.get(index).map(|option| (*option).into())
            }
            Self::Number(row) => {
                // Also as it is written in Spanish.
                let text = row.text().trim().replace(',', ".");
                (!text.is_empty()).then_some(text)
            }
        }
    }
}

/// A chip that can be read, with its settings.
pub struct Chip {
    pub profile: &'static Profile,
    pub read: gtk::Button,
    inputs: Vec<(&'static Setting, Input)>,
}

impl Chip {
    fn new(profile: &'static Profile, group: &adw::PreferencesGroup) -> Self {
        let read = gtk::Button::builder()
            .label(gettext("Read values"))
            .valign(gtk::Align::Center)
            .build();
        // All of them say the same.
        read.update_property(&[Property::Description(profile.title)]);
        let inputs: Vec<_> = profile
            .settings
            .iter()
            .map(|setting| (setting, Input::new(setting)))
            .collect();
        if inputs.is_empty() {
            let row = adw::ActionRow::builder().title(profile.title).build();
            row.add_suffix(&read);
            group.add(&row);
        } else {
            let row = adw::ExpanderRow::builder()
                .use_markup(false)
                .title(profile.title)
                .subtitle(gettext("It has settings"))
                .build();
            row.add_suffix(&read);
            for (setting, input) in &inputs {
                match input {
                    Input::Choice(input, _) => row.add_row(input),
                    Input::Number(input) => {
                        row.add_row(input);
                        // The field has no place for it.
                        row.add_row(&explanation(setting.explanation));
                    }
                }
            }
            if let Some(warning) = profile.warning {
                let warning = explanation(warning);
                let icon = gtk::Image::from_icon_name("dialog-warning-symbolic");
                warning.add_prefix(&icon);
                row.add_row(&warning);
            }
            group.add(&row);
        }
        Self {
            profile,
            read,
            inputs,
        }
    }

    /// The settings of the form.
    ///
    /// # Errors
    ///
    /// Says which one is not valid.
    pub fn settings(&self) -> Result<Settings, String> {
        let inputs = self.inputs.iter();
        let given: Vec<_> = inputs
            .filter_map(|(setting, input)| Some((*setting, input.text()?)))
            .collect();
        for (setting, text) in &given {
            if let SettingKind::Number {
                unit,
                lowest,
                highest,
            } = setting.kind
                && self.profile.settings(&[(setting.name, text)]).is_err()
            {
                let text = gettext("{name} must be a number from {lowest} to {highest} {unit}.");
                return Err(fill(
                    &text,
                    &[
                        ("name", chip_words(setting.title, language())),
                        ("lowest", &lowest.to_string()),
                        ("highest", &highest.to_string()),
                        ("unit", unit),
                    ],
                ));
            }
        }
        let given = given.iter().map(|(own, text)| (own.name, text.as_str()));
        self.profile.settings(&given.collect::<Vec<_>>())
    }
}

fn explanation(text: &str) -> adw::ActionRow {
    adw::ActionRow::builder()
        .use_markup(false)
        .subtitle(chip_words(text, language()))
        .build()
}

/// Every known chip, and the values of the last one that was read.
pub struct Chips {
    pub root: gtk::Box,
    pub all: Vec<Chip>,
    values: adw::PreferencesGroup,
    rows: RefCell<Vec<gtk::Widget>>,
    command: CommandLine,
}

impl Default for Chips {
    fn default() -> Self {
        let group = adw::PreferencesGroup::builder()
            .title(gettext("Known chips"))
            .description(gettext(
                "Read the values of the chip at the address below, with units.",
            ))
            .build();
        let all = PROFILES.iter().map(|profile| Chip::new(profile, &group));
        let all = all.collect();
        let values = adw::PreferencesGroup::builder()
            .name("chip-values")
            .visible(false)
            .build();
        let command = CommandLine::new();
        let root = gtk::Box::new(gtk::Orientation::Vertical, 12);
        root.append(&group);
        root.append(&values);
        root.append(&command.root);
        Self {
            root,
            all,
            values,
            rows: RefCell::default(),
            command,
        }
    }
}

impl Chips {
    pub fn clear(&self) {
        for row in self.rows.borrow_mut().drain(..) {
            self.values.remove(&row);
        }
        self.values.set_visible(false);
        self.command.show("");
    }

    fn add(&self, row: &impl IsA<gtk::Widget>) {
        self.values.add(row);
        self.rows.borrow_mut().push(row.clone().upcast());
    }

    /// Shows the values, with everything that has to be known about them.
    pub fn show(&self, bus: &str, chip: &ChipValues, voltage_mv: Option<u32>) {
        self.clear();
        let mut notices = chip_notices(chip.profile, &chip.settings, &chip.values, language());
        let dates = chip.values.quantities.iter();
        let dates = dates.filter(|quantity| quantity.name == DATE);
        notices.extend(dates.filter_map(|date| {
            let difference = clock_difference(&date.value()?, language())?;
            Some(format!("{difference}."))
        }));
        self.values
            .set_title(&format!("{} · {:02X}", chip.profile.title, chip.address));
        if !notices.is_empty() {
            let row = adw::ActionRow::builder()
                .use_markup(false)
                .subtitle(notices.join("\n"))
                .build();
            if chip.profile.unconfirmed().is_some() {
                row.set_title(&gettext("The chip is not confirmed"));
                row.add_prefix(&gtk::Image::from_icon_name("dialog-warning-symbolic"));
            }
            self.add(&row);
        }
        for quantity in &chip.values.quantities {
            let row = adw::ExpanderRow::builder()
                .use_markup(false)
                .title(value_text(quantity))
                .subtitle(quantity_note(chip.profile, quantity, language()))
                .build();
            for block in &chip.blocks {
                let bytes = hex(&block.bytes);
                let source = match block.register {
                    Some(register) => format!("{register:02X}: {bytes}"),
                    None => bytes,
                };
                let source = adw::ActionRow::builder()
                    .use_markup(false)
                    .title(source)
                    .subtitle(block.name)
                    .build();
                row.add_row(&source);
            }
            self.add(&row);
        }
        self.command.show(&command::i2c_profile(
            bus,
            chip.address,
            chip.profile,
            &chip.settings,
            voltage_mv,
        ));
        self.values.set_visible(true);
    }
}

fn value_text(quantity: &Quantity) -> String {
    let name = chip_words(quantity.name, language());
    match quantity.value() {
        Some(value) => format!("{name}: {value} {}", quantity.unit)
            .trim_end()
            .into(),
        None => format!("{name}: {}", gettext("Not measured")),
    }
}

/// Its values and notices, one in each line.
pub fn summary(chip: &ChipValues) -> String {
    let quantities = chip.values.quantities.iter().map(|quantity| {
        let note = quantity_note(chip.profile, quantity, language());
        match note.as_str() {
            "" => value_text(quantity),
            note => format!("{} ({note})", value_text(quantity)),
        }
    });
    let notices = chip_notices(chip.profile, &chip.settings, &chip.values, language());
    let lines: Vec<_> = quantities.chain(notices).collect();
    lines.join("\n")
}

/// Reads a chip, or nothing if the user did not want to write to it.
pub async fn read(
    page: &BusPage,
    address: u8,
    profile: &'static Profile,
    settings: Settings,
) -> Result<Option<ChipValues>, ApiError> {
    let lease = page.lease();
    lease.take().await?;
    let try_reading = || {
        let (bus, settings) = (lease.bus().to_owned(), settings.clone());
        lease.daemon().call(|client| async move {
            let allowed = |_| std::future::ready(Ok(()));
            read_chip(&client, &bus, address, profile, settings, allowed).await
        })
    };
    // Some chips always need a write, and they cannot be confirmed before it.
    let steps = (profile.steps)(&settings);
    let write = steps.iter().find_map(|step| match step {
        Step::Write(write) if write.only_if.is_none() => Some(write),
        _ => None,
    });
    if let Some(write) = write {
        let answer = ask(
            page,
            &gettext("Write to the chip?"),
            &written(address, write),
            &gettext("Write and measure"),
        )
        .await;
        if !answer || !page.ensure_voltage().await? {
            return Ok(None);
        }
        return try_reading().await.map(Some);
    }
    match try_reading().await {
        Err(error) if error.code == ErrorCode::VoltageRequired => {
            // The chip is asleep and nothing was written yet.
            let answer = ask(
                page,
                &gettext("The chip is asleep"),
                &gettext(
                    "It needs one write to measure once. Its other settings become the usual ones \
                     of the chip.",
                ),
                &gettext("Write and measure"),
            )
            .await;
            if !answer || !page.ensure_voltage().await? {
                return Ok(None);
            }
            try_reading().await.map(Some)
        }
        other => other.map(Some),
    }
}

/// What a write does, with its bytes.
fn written(address: u8, write: &Write) -> String {
    let text = gettext("Writing {bytes} to {address} {what}.");
    fill(
        &text,
        &[
            ("bytes", &hex(&write.bytes)),
            ("address", &format!("{address:02X}")),
            ("what", chip_words(write.explanation, language())),
        ],
    )
}

/// The lines of a script that repeat a reading.
pub fn script_lines(values: &ChipValues, voltage_mv: Option<u32>) -> Vec<String> {
    let steps = (values.profile.steps)(&values.settings);
    let writes = steps.iter().any(|step| matches!(step, Step::Write(_)));
    let voltage = voltage_mv.filter(|_| writes);
    let voltage = voltage.map(|own| format!("voltage {}", f64::from(own) / 1000.0));
    let line = command::i2c_chip_line(values.address, values.profile, &values.settings);
    voltage.into_iter().chain([line]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reading_is_repeated_with_its_settings() {
        let profile = interpres_decoders::profiles::find("ads1115").expect("it is known");
        let settings = profile.settings(&[("input", "2-3")]).expect("it is valid");
        let blocks = [vec![0xb3, 0x83], vec![0, 0]];
        let values = ChipValues {
            profile,
            address: 0x48,
            values: profile.values(&blocks, &settings).expect("it is valid"),
            settings,
            blocks: Vec::new(),
        };
        assert_eq!(
            script_lines(&values, Some(3300)),
            ["voltage 3.3", "chip 0x48 ads1115 input=2-3 range=4.096"]
        );
    }
}
