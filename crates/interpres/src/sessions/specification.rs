// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Compares what is written with the published specification. It is only in builds
//! with simulated devices, so every test of the daemon also checks its records.

use std::collections::BTreeSet;

use serde_json::{Map, Value};

const TEXT: &str = include_str!("../../../../docs/session-format/README.md");

/// The names between backquotes in a part of the document.
fn names(text: &str) -> BTreeSet<&str> {
    text.split('`').skip(1).step_by(2).collect()
}

/// The rows of the tables under a title.
fn rows(title: &str) -> impl Iterator<Item = Vec<&'static str>> + use<> {
    let start = TEXT.find(&format!("\n{title}\n")).map(|at| at + 1);
    let section = start.map_or("", |at| &TEXT[at + title.len()..]);
    let end = section.find("\n#").unwrap_or(section.len());
    let rows = section[..end].lines().filter(|line| line.starts_with('|'));
    // The first piece is what comes before the first bar, which is nothing.
    rows.map(|line| line.split('|').skip(1).collect())
}

/// Whether a text cannot be a name of this program.
fn invented(text: &str) -> bool {
    text.contains(|c: char| !c.is_ascii_alphanumeric() && c != '.' && c != '_')
}

/// The first column of the tables under a title.
fn fields(title: &str) -> BTreeSet<&'static str> {
    rows(title).flat_map(|row| names(row[0])).collect()
}

fn only(object: &Map<String, Value>, known: &BTreeSet<&str>, place: &str) -> Result<(), String> {
    match object.keys().find(|name| !known.contains(name.as_str())) {
        None => Ok(()),
        Some(name) => Err(format!("{place} has `{name}`, which is not defined")),
    }
}

/// Checks a line of `transacciones.jsonl`.
///
/// # Errors
///
/// Names the first thing that the document does not define.
pub fn check_line(line: &Value) -> Result<(), String> {
    let text = |name| line.get(name).and_then(Value::as_str).unwrap_or_default();
    let object = line.as_object().ok_or("it is not an object")?;
    let kind = text("type");
    let mut known = fields("## `transacciones.jsonl`");
    let own = fields(&format!("### Type `{kind}`"));
    if own.is_empty() {
        return Err(format!("the type `{kind}` is not defined"));
    }
    known.extend(own);
    if kind == "operation" {
        known.extend(fields("### Type `intent`"));
    }
    only(object, &known, &format!("a record `{kind}`"))?;
    if kind == "loss" && !invented(text("reason")) && !known.contains(text("reason")) {
        return Err(format!("the reason `{}` is not defined", text("reason")));
    }
    let operation = text("operation");
    // Some tests use operations that no protocol has, and even hostile ones.
    if !operation.contains('.') || invented(operation) {
        return Ok(());
    }
    let row = rows("### Operations").find(|row| names(row[0]).contains(operation));
    let row = row.ok_or_else(|| format!("the operation `{operation}` is not defined"))?;
    for (part, column) in [("parameters", 1), ("details", 2)] {
        if let Some(Value::Object(object)) = line.get(part) {
            let place = format!("`{part}` of `{operation}`");
            only(object, &names(row[column]), &place)?;
        }
    }
    Ok(())
}

/// Checks the content of `sesion.toml`.
///
/// # Errors
///
/// Names the first thing that the document does not define.
pub fn check_metadata(metadata: &Value) -> Result<(), String> {
    let object = metadata.as_object().ok_or("it is not a table")?;
    only(object, &fields("## `sesion.toml`"), "`sesion.toml`")?;
    let buses = fields("### `buses`");
    for name in ["computer", "bridges", "buses", "notes"] {
        let known = fields(&format!("### `{name}`"));
        let tables = match object.get(name) {
            Some(Value::Array(tables)) => tables.iter().collect(),
            Some(table) => vec![table],
            None => Vec::new(),
        };
        for table in tables.iter().filter_map(|table| table.as_object()) {
            only(table, &known, &format!("`{name}`"))?;
            if let Some(Value::Object(settings)) = table.get("settings") {
                only(settings, &buses, "`settings`")?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn something_that_is_not_defined_is_named() {
        let line = |more: Value| {
            let mut line = json!({
                "seq": 1, "time": "", "elapsed_us": 1, "type": "operation", "client": "",
                "bus": "", "bridge": "", "operation": "gpio.get", "result": "ok",
            });
            let more = more.as_object().expect("an object").clone();
            line.as_object_mut().expect("an object").extend(more);
            line
        };
        let good =
            line(json!({ "parameters": { "line": 1 }, "details": { "line": 1, "high": true } }));
        assert_eq!(check_line(&good), Ok(()));
        for (more, name) in [
            (json!({ "colour": 1 }), "colour"),
            (json!({ "type": "other" }), "other"),
            (json!({ "operation": "gpio.paint" }), "gpio.paint"),
            (json!({ "details": { "size": 1 } }), "size"),
            (json!({ "parameters": { "high": 1 } }), "high"),
        ] {
            let error = check_line(&line(more)).expect_err("it is not defined");
            assert!(error.contains(&format!("`{name}`")), "{error}");
        }
        let error = check_metadata(&json!({ "buses": [{ "settings": { "colour": 1 } }] }));
        assert!(error.expect_err("it is not defined").contains("`colour`"));
        let error = check_metadata(&json!({ "computer": { "host": "" } }));
        assert!(error.expect_err("it is not defined").contains("`host`"));
    }
}
