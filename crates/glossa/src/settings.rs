// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Settings: how Interpres is configured, which only its administrator changes, and
//! what the user prefers in Glossa.

use std::{cell::RefCell, rc::Rc};

use adw::prelude::*;
use gtk::glib;
use interpres_client::{FlagState, RS232_MV, RS485_MV};

use crate::{
    daemon::{Daemon, State},
    preferences::{Preferences, RENDERERS},
    sessions::{in_page, property},
    text::{self, fill, gettext},
    widgets::{column, note},
};

const FILE: &str = "/etc/interpres/flags.toml";
const RESTART: &str = "sudo systemctl restart interpres";
/// Every level that a protocol offers.
const LEVELS: [u32; 4] = [3300, 5000, RS232_MV, RS485_MV];

/// What a flag is for, in the words of a user.
struct Flag {
    name: String,
    purpose: String,
    risk: String,
}

fn flag(name: &str) -> Flag {
    let (title, purpose, risk) = match name {
        "usb_bridges" => (
            gettext("USB bridges"),
            gettext("Finds the bridges, and gives I2C, GPIO, analog inputs and serial ports."),
            gettext("Low. A write still needs the voltage of the circuit and a confirmation."),
        ),
        "logic_analyzer" => (
            gettext("Logic analyzer"),
            gettext("Captures digital signals with an FX2 analyzer."),
            gettext("Low. It only listens."),
        ),
        "ble" => (
            gettext("Bluetooth LE"),
            gettext("Looks for devices, and reads what they offer."),
            gettext("Low. The devices can notice the connection."),
        ),
        "ble_capture" => (
            gettext("Bluetooth traffic"),
            gettext("Records what one device and this computer say to each other."),
            gettext(
                "Medium. The file can have personal data. Other devices and keys are left out.",
            ),
        ),
        "ch347" => (
            gettext("CH347 bridges"),
            gettext("Gives I2C, SPI and GPIO with a CH347."),
            gettext("Medium. Its driver is experimental, and is not part of Linux."),
        ),
        "pico" => (
            gettext("Raspberry Pi Pico"),
            gettext("Gives I2C, SPI, GPIO, analog inputs and serial ports with one."),
            gettext(
                "Medium. It is experimental, its outputs stay on while the computer sleeps, and \
                 5 V destroys it.",
            ),
        ),
        "net_api" => (
            gettext("Network access"),
            gettext("Lets another computer look at the data, without changing anything."),
            gettext("Medium. Whoever has the key can see the data of the client."),
        ),
        "can_listen" => (
            gettext("CAN, J1939 and ISOBUS"),
            gettext("Listens to the network of a machine. It can never transmit."),
            gettext(
                "Medium. An adapter that is connected wrong can disturb the machine, even if it \
                 only listens.",
            ),
        ),
        "ir" => (
            gettext("Infrared"),
            gettext("Records the buttons of remote controls and sends them."),
            gettext("Medium. What it sends can move doors, blinds or machines."),
        ),
        "radio_spectrum" => (
            gettext("Radio spectrum"),
            gettext("Measures how strong the radio is at each frequency. It can never transmit."),
            gettext("Low. It only receives, and keeps levels and not what others say."),
        ),
        "radio_sensors" => (
            gettext("Radio sensors"),
            gettext("Reads wireless thermometers and other sensors. It can never transmit."),
            gettext(
                "Low. It also hears the sensors of others, and saves only the ones that you \
                 choose.",
            ),
        ),
        "lora_sensors" => (
            gettext("LoRa sensors"),
            gettext(
                "Reads the sensors of a Meshtastic mesh through a board. Interpres never asks it \
                 to transmit.",
            ),
            gettext(
                "Low for the circuit. The board can transmit by itself, so it needs its antenna \
                 and the region of your country.",
            ),
        ),
        "modbus_read" => (
            "Modbus".into(),
            gettext(
                "Listens to a serial line, and reads registers if you ask for it, also over the \
                 network.",
            ),
            gettext(
                "Medium. Reading sends requests, which can disturb equipment that already has a \
                 master.",
            ),
        ),
        other => (
            other.into(),
            gettext("This version of Glossa does not know it."),
            gettext("Unknown"),
        ),
    };
    Flag {
        name: title,
        purpose,
        risk,
    }
}

fn state(state: FlagState) -> String {
    match state {
        FlagState::On => gettext("On"),
        FlagState::Off => gettext("Off"),
        FlagState::NotCompiled => gettext("Not included"),
    }
}

/// A line that somebody has to write elsewhere.
fn to_copy(title: &str, line: &str) -> adw::ActionRow {
    let row = property(title, line);
    let copy = gtk::Button::builder()
        .icon_name("edit-copy-symbolic")
        .tooltip_text(fill(&gettext("Copy: {text}"), &[("text", line)]))
        .valign(gtk::Align::Center)
        .css_classes(["flat"])
        .build();
    let line = line.to_owned();
    copy.connect_clicked(move |button| {
        button.clipboard().set_text(&line);
        let priority = gtk::AccessibleAnnouncementPriority::Medium;
        crate::widgets::announce(button, &gettext("Copied"), priority);
    });
    row.add_suffix(&copy);
    row
}

struct Settings {
    flags: adw::PreferencesGroup,
    rows: RefCell<Vec<gtk::Widget>>,
    /// The flags that the rows show.
    shown: RefCell<Option<Vec<interpres_client::FlagStatus>>>,
    offline: gtk::Label,
    network: adw::ActionRow,
    interpres: adw::ActionRow,
    api: adw::ActionRow,
    failure: gtk::Label,
}

/// The page with the settings.
#[must_use]
pub fn page(daemon: &Daemon) -> adw::NavigationPage {
    let content = column();
    let failure = note("");
    failure.add_css_class("error");
    content.append(&failure);
    let own = adw::PreferencesGroup::builder()
        .title(gettext("Preferences"))
        .build();
    content.append(&own);
    let settings = Rc::new(Settings {
        flags: adw::PreferencesGroup::builder()
            .title(gettext("Functions of Interpres"))
            .description(glib::markup_escape_text(&fill(
                &gettext(
                    "Glossa does not change them. Whoever manages this computer edits {file} and \
                     restarts the service.",
                ),
                &[("file", FILE)],
            )))
            .build(),
        rows: RefCell::default(),
        shown: RefCell::default(),
        offline: note(&gettext("They are unknown without a connection.")),
        network: property(&gettext("Network"), ""),
        interpres: property("Interpres", ""),
        api: property(&gettext("API version"), ""),
        failure,
    });
    own.add(&settings.voltage());
    settings.add_renderer(&own);
    // Beside a choice there is no room for this in a phone.
    content.append(&note(&gettext(
        "The dialog offers the usual voltage first. You still have to measure and confirm it for \
         each circuit. A change in how to draw applies the next time that Glossa starts.",
    )));
    settings.flags.add(&settings.offline);
    content.append(&settings.flags);

    let network = adw::PreferencesGroup::new();
    network.add(&settings.network);
    content.append(&network);

    let versions = adw::PreferencesGroup::builder()
        .title(gettext("Versions and licenses"))
        .build();
    versions.add(&property("Glossa", env!("CARGO_PKG_VERSION")));
    versions.add(&settings.interpres);
    versions.add(&settings.api);
    versions.add(&property(&gettext("License"), crate::LICENSE));
    content.append(&versions);

    let page = in_page(&gettext("Settings"), &content);
    let kept = Rc::clone(&settings);
    daemon.follow(&page, move |_, state| kept.update(state));
    page
}

impl Settings {
    /// Says if a preference was not stored.
    fn report(&self, result: Result<(), glib::Error>) {
        let text = result.err().map(|error| {
            fill(
                &gettext("The preference was not saved: {error}"),
                &[("error", &error.to_string())],
            )
        });
        self.failure.set_visible(text.is_some());
        self.failure.set_label(&text.unwrap_or_default());
    }

    fn voltage(self: &Rc<Self>) -> adw::ComboRow {
        let mut names = vec![gettext("None")];
        names.extend(LEVELS.map(text::level));
        let names: Vec<_> = names.iter().map(String::as_str).collect();
        let row = adw::ComboRow::builder()
            .title(gettext("Usual voltage"))
            .model(&gtk::StringList::new(&names))
            .build();
        let known = Preferences::default().usual_voltage();
        let at = known.and_then(|known| LEVELS.iter().position(|level| *level == known));
        row.set_selected(at.map_or(0, |at| u32::try_from(at + 1).unwrap_or_default()));
        let settings = Rc::downgrade(self);
        row.connect_selected_notify(move |row| {
            let level = (row.selected() as usize).checked_sub(1);
            let level = level.and_then(|at| LEVELS.get(at)).copied();
            if let Some(settings) = settings.upgrade() {
                settings.report(Preferences::default().set_usual_voltage(level));
            }
        });
        row
    }

    /// Adds the choice and what is in use now.
    fn add_renderer(self: &Rc<Self>, group: &adw::PreferencesGroup) {
        let mut names = vec![gettext("Automatic")];
        names.extend(["OpenGL", "Vulkan"].map(Into::into));
        names.push(gettext("Without graphics acceleration"));
        let names: Vec<_> = names.iter().map(String::as_str).collect();
        let row = adw::ComboRow::builder()
            .title(gettext("How to draw"))
            .model(&gtk::StringList::new(&names))
            .build();
        let known = Preferences::default().renderer();
        let at = RENDERERS
            .iter()
            .position(|name| Some(*name) == known.as_deref());
        row.set_selected(at.map_or(0, |at| u32::try_from(at + 1).unwrap_or_default()));
        let now = property(&gettext("Draws now with"), "");
        group.add(&row);
        group.add(&now);
        // Only a window that is shown knows what draws it.
        now.connect_map(|row| {
            let used = row.native().and_then(|native| native.renderer());
            let used = used.map(|renderer| renderer.type_().name().to_owned());
            let used = match used.as_deref() {
                Some("GskGLRenderer" | "GskNglRenderer") => "OpenGL".to_owned(),
                Some("GskVulkanRenderer") => "Vulkan".to_owned(),
                Some("GskCairoRenderer") => gettext("Without graphics acceleration"),
                Some(other) => other.to_owned(),
                None => gettext("Unknown"),
            };
            row.set_subtitle(&used);
        });
        let settings = Rc::downgrade(self);
        row.connect_selected_notify(move |row| {
            let name = (row.selected() as usize).checked_sub(1);
            let name = name.and_then(|at| RENDERERS.get(at)).copied();
            if let Some(settings) = settings.upgrade() {
                settings.report(Preferences::default().set_renderer(name));
            }
        });
    }

    fn update(&self, state: &State) {
        let equipment = state.equipment();
        let capabilities = equipment.map(|equipment| &equipment.capabilities);
        let unknown = || gettext("Unknown");
        let version = capabilities.map_or_else(unknown, |c| c.program_version.clone());
        self.interpres.set_subtitle(&version);
        let api = capabilities.map_or_else(unknown, |c| c.api_version.to_string());
        self.api.set_subtitle(&api);
        let network = equipment.and_then(|equipment| equipment.flag("net_api"));
        self.network.set_subtitle(&match network {
            Some(FlagState::On) if equipment.is_some_and(|e| e.sharing.active) => {
                gettext("Another computer can look at this one now. See Remote access.")
            }
            Some(FlagState::On) => gettext("Available. Nobody has access until you share."),
            Some(FlagState::Off | FlagState::NotCompiled) => {
                gettext("Off. Nothing listens on the network.")
            }
            None => unknown(),
        });
        self.offline.set_visible(capabilities.is_none());
        // An open row must not close because of another change.
        let flags = capabilities.map(|capabilities| capabilities.flags.clone());
        if *self.shown.borrow() == flags {
            return;
        }
        for row in self.rows.take() {
            self.flags.remove(&row);
        }
        for status in flags.iter().flatten() {
            let row = flag_row(&status.name, status.state);
            self.flags.add(&row);
            self.rows.borrow_mut().push(row.upcast());
        }
        self.shown.replace(flags);
    }
}

fn flag_row(name: &str, now: FlagState) -> adw::ExpanderRow {
    let flag = flag(name);
    let row = adw::ExpanderRow::builder()
        .use_markup(false)
        .title(&flag.name)
        .subtitle(state(now))
        .build();
    row.add_row(&property(&gettext("What it does"), &flag.purpose));
    row.add_row(&property(&gettext("Risk"), &flag.risk));
    if now == FlagState::NotCompiled {
        row.add_row(&property(
            &gettext("How to change it"),
            &gettext("This build of Interpres does not include it."),
        ));
        return row;
    }
    let (title, value) = match now {
        FlagState::On => (gettext("To turn it off, write in {file}"), "false"),
        _ => (gettext("To turn it on, write in {file}"), "true"),
    };
    row.add_row(&to_copy(
        &fill(&title, &[("file", FILE)]),
        &format!("{name} = {value}"),
    ));
    row.add_row(&to_copy(&gettext("Then restart the service"), RESTART));
    row
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_build_lacks_is_not_off() {
        assert_eq!(state(FlagState::NotCompiled), "Not included");
        assert_eq!(state(FlagState::Off), "Off");
    }
}
