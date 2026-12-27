// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What the user says about something that is connected. The daemon only records it, for
//! the reports: it sends nothing and does not know what the names mean.

use std::collections::BTreeMap;

use interpres_client::ApiError;
use serde_json::json;

use super::Context;
use crate::{failures, sessions::format::Request};

/// Characters of a name.
const MOST_NAME: usize = 32;
/// Characters of a text for people.
const MOST_TEXT: usize = 64;
const MOST_SETTINGS: usize = 8;

/// Whether a name is one that a program would use.
pub fn is_name(text: &str) -> bool {
    let valid = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || "-_".contains(c);
    (1..=MOST_NAME).contains(&text.len()) && text.chars().all(valid)
}

/// Whether the settings are few and have nothing strange.
fn are_settings(settings: &BTreeMap<String, String>) -> bool {
    let text = |own: &str| {
        !own.is_empty() && own.chars().count() <= MOST_TEXT && !own.chars().any(char::is_control)
    };
    settings.len() <= MOST_SETTINGS
        && settings
            .iter()
            .all(|(name, own)| is_name(name) && text(own))
}

/// Whether the settings of a chip are valid. Nobody reads them, so they are stricter
/// than the ones with texts for people.
pub fn are_chip_settings(settings: &BTreeMap<String, String>) -> bool {
    let plain = |own: &String| own.len() <= MOST_NAME && own.chars().all(|c| c.is_ascii_graphic());
    are_settings(settings) && settings.values().all(plain)
}

/// Records what is known about a loop of 4 to 20 mA. `request` already says which input
/// measures it.
pub async fn declare_loop(
    context: &Context,
    bus: &str,
    mut request: Request,
    settings: BTreeMap<String, String>,
    corrects: bool,
) -> Result<(), ApiError> {
    if settings.is_empty() || !are_settings(&settings) {
        let message = "The settings of the loop are not valid";
        return Err(failures::unsupported(bus, message));
    }
    request.operation = "loop.declare".into();
    request.parameters["settings"] = json!(settings);
    request.parameters["corrects"] = json!(corrects);
    context
        .operator
        .ask(request, std::future::ready(Ok(())))
        .await
}
