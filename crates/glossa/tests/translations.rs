// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Every text of the interface has a translation.

use std::process::Command;

#[test]
fn nothing_is_untranslated() {
    let po = concat!(env!("CARGO_MANIFEST_DIR"), "/po");
    let directory = tempfile::tempdir().expect("a temporary directory");
    let template = directory.path().join("glossa.pot");
    let collected = Command::new(format!("{po}/update")).arg(&template).status();
    assert!(collected.expect("it starts").success());
    // It fails if a text is missing, empty or not reviewed.
    let compared = Command::new("msgcmp")
        .arg(format!("{po}/es.po"))
        .arg(&template)
        .output()
        .expect("gettext is installed");
    let problems = String::from_utf8_lossy(&compared.stderr);
    assert!(
        compared.status.success(),
        "run crates/glossa/po/update and translate:\n{problems}"
    );
}
