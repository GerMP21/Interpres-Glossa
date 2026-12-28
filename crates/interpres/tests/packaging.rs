// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What the packages contain. That they use the names of the program is checked by
//! `names_agree`.

use std::{fs, path::Path};

fn packaging(file: &str) -> String {
    let path = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../packaging")).join(file);
    fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// The package never depends on sigrok or on the modules of the CH347, which have
/// another license, nor the daemon on its clients.
#[test]
fn packages_keep_apart_what_is_not_ours() {
    let recipe = packaging("arch/interpres/PKGBUILD");
    assert!(recipe.contains("pkgname=(interpres interpres-cli glossa)"));
    assert!(recipe.contains("license=('MIT OR Apache-2.0')"));
    for line in recipe
        .lines()
        .filter(|l| l.trim_start().starts_with("depends="))
    {
        for other in ["sigrok", "ch347", "interpres", "glossa"] {
            assert!(!line.contains(other), "{line}");
        }
    }
    let modules = packaging("arch/interpres-ch347-dkms/PKGBUILD");
    assert!(modules.contains("license=(GPL-2.0-only)"));
}

/// What is dangerous or experimental is off until somebody turns it on.
#[test]
fn installed_flags_change_nothing() {
    let flags = packaging("config/flags.toml");
    let values: Vec<_> = flags
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .collect();
    assert!(values.is_empty(), "{values:?}");
    for name in [
        "can_listen",
        "modbus_read",
        "ch347",
        "pico",
        "net_api",
        "ble_capture",
    ] {
        assert!(flags.contains(&format!("#{name} = false\n")), "{name}");
    }
}

/// The daemon checks what it writes when it writes it, but most losses never happen in a
/// test.
#[test]
fn every_reason_of_a_loss_is_in_the_published_format() {
    let format = include_str!("../../../docs/session-format/README.md");
    let mut pending = vec![Path::new(env!("CARGO_MANIFEST_DIR")).join("src")];
    let mut found = 0;
    while let Some(path) = pending.pop() {
        if path.is_dir() {
            let entries = fs::read_dir(&path).expect("it can be read");
            pending.extend(entries.map(|entry| entry.expect("it exists").path()));
            continue;
        }
        let code = fs::read_to_string(&path).expect("it is text");
        for call in code.split(".loss(").skip(1) {
            // The first argument is the source, which can have a text of its own.
            let arguments = call.split(';').next().unwrap_or_default();
            let (_, rest) = arguments.split_once(',').expect("it has a reason");
            let reason = rest.split('"').nth(1).expect("the reason is a text");
            let row = format!("| `{reason}` |");
            assert!(format.contains(&row), "{}: {reason}", path.display());
            found += 1;
        }
    }
    assert!(found >= 10, "only {found} were found");
}
