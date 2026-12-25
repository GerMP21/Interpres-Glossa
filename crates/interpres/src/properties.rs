// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Reads the properties that other services of the system publish. One that is missing
//! or has another type counts as unknown, since their versions differ.

use std::collections::HashMap;

use zbus::{Array, OwnedVariant, Variant};

pub type Properties = HashMap<String, OwnedVariant>;

/// A value of a simple type.
pub fn get<'a, T>(properties: &'a Properties, name: &str) -> Option<T>
where
    T: TryFrom<&'a Variant<'a>>,
{
    let value: &Variant<'_> = properties.get(name)?;
    T::try_from(value).ok()
}

/// A text without control characters: it can come from any device nearby, and it ends
/// in terminals.
pub fn text(properties: &Properties, name: &str) -> Option<String> {
    let value = properties.get(name)?.downcast_ref::<&str>().ok()?;
    Some(clean(value))
}

pub fn clean(text: &str) -> String {
    let clean = |c: char| if c.is_control() { ' ' } else { c };
    text.chars().map(clean).collect()
}

pub fn is(properties: &Properties, name: &str) -> bool {
    let value = properties.get(name);
    value.is_some_and(|value| value.downcast_ref::<bool>() == Ok(true))
}

fn array<'a>(properties: &'a Properties, name: &str) -> Option<&'a Array<'a>> {
    properties.get(name)?.downcast_ref::<&Array<'_>>().ok()
}

pub fn texts(properties: &Properties, name: &str) -> Vec<String> {
    let values = array(properties, name).into_iter();
    let values = values.flat_map(|array| array.iter());
    let texts = values.filter_map(|value| value.downcast_ref::<&str>().ok());
    texts.map(Into::into).collect()
}

pub fn bytes(properties: &Properties, name: &str) -> Vec<u8> {
    let values = array(properties, name).into_iter();
    let values = values.flat_map(|array| array.iter());
    values
        .filter_map(|value| value.downcast_ref::<u8>().ok())
        .collect()
}
