// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Why a radio cannot be used, which is not the same as hearing nothing.

use adw::prelude::*;
use interpres_client::{FlagState, RadioState};

use crate::{
    daemon::Equipment,
    protocols::turned_off,
    text::gettext,
    widgets::{announce_changes, note},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Radio {
    Bluetooth,
    Wifi,
}

/// What is wrong and what to do.
pub struct Problem {
    pub root: gtk::Box,
    title: gtk::Label,
    action: gtk::Label,
}

impl Default for Problem {
    fn default() -> Self {
        let root = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(6)
            .visible(false)
            .css_classes(["error-view", "card"])
            .build();
        let title = note("");
        title.set_visible(true);
        title.set_css_classes(&["heading"]);
        announce_changes(&title);
        let action = note("");
        root.append(&title);
        root.append(&action);
        Self {
            root,
            title,
            action,
        }
    }
}

impl Problem {
    pub fn show(&self, problem: Option<(String, String)>) {
        self.root.set_visible(problem.is_some());
        let (title, action) = problem.unwrap_or_default();
        self.title.set_label(&title);
        self.action.set_label(&action);
        self.action.set_visible(!action.is_empty());
    }
}

/// Nothing if the radio is on.
#[must_use]
pub fn problem(radio: Radio, state: RadioState) -> Option<(String, String)> {
    let bluetooth = radio == Radio::Bluetooth;
    Some(match state {
        RadioState::On => return None,
        RadioState::Off => (
            if bluetooth {
                gettext("Bluetooth is off")
            } else {
                gettext("WiFi is off")
            },
            gettext("Turn it on in the settings of the system. Interpres never does it."),
        ),
        RadioState::Blocked => (
            if bluetooth {
                gettext("Bluetooth is blocked")
            } else {
                gettext("WiFi is blocked")
            },
            gettext("Turn off airplane mode, or use the switch or the key of the computer."),
        ),
        RadioState::Missing => (
            if bluetooth {
                gettext("This computer has no Bluetooth")
            } else {
                gettext("This computer has no WiFi")
            },
            gettext("Connect a USB adapter. If it has one, its driver did not start."),
        ),
        RadioState::NoService => (
            if bluetooth {
                gettext("The Bluetooth service is not running")
            } else {
                gettext("The network service is not running")
            },
            if bluetooth {
                gettext("Start BlueZ, the service called bluetooth.")
            } else {
                gettext("Start NetworkManager, which gives the WiFi networks.")
            },
        ),
    })
}

#[must_use]
pub fn no_connection() -> (String, String) {
    (
        gettext("There is no connection with Interpres. Trying again…"),
        String::new(),
    )
}

/// Why a function cannot be used at all, if it is so.
#[must_use]
pub fn turned_off_problem(equipment: Option<&Equipment>, flag: &str) -> Option<(String, String)> {
    let Some(equipment) = equipment else {
        return Some(no_connection());
    };
    match equipment.flag(flag) {
        Some(FlagState::On) => None,
        Some(FlagState::Off) => Some((gettext("Off"), turned_off(flag))),
        Some(FlagState::NotCompiled) | None => Some((
            gettext("Not included"),
            gettext("This build of Interpres does not include it."),
        )),
    }
}
