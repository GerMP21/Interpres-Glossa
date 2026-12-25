// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Compiles the interface and the translations.

use std::{env, fs, path::PathBuf, process::Command};

fn run(command: &mut Command) {
    let status = command.status();
    let done = status.as_ref().is_ok_and(std::process::ExitStatus::success);
    assert!(done, "{command:?} failed: {status:?}");
}

fn main() {
    println!("cargo::rerun-if-changed=src/ui");
    println!("cargo::rerun-if-changed=po");
    println!("cargo::rerun-if-changed=data");
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo sets it"));

    let ui = out.join("ui");
    // An interface that was removed must not stay.
    let _ = fs::remove_dir_all(&ui);
    let mut blueprints: Vec<_> = fs::read_dir("src/ui")
        .expect("it exists")
        .map(|entry| entry.expect("it can be read").path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "blp"))
        .collect();
    blueprints.sort();
    run(Command::new("blueprint-compiler")
        .arg("batch-compile")
        .args([&ui, &PathBuf::from("src/ui")])
        .args(&blueprints));

    let mut list = String::from("<gresources><gresource prefix=\"/eco/interpres/Glossa\">\n");
    for path in &blueprints {
        let name = path.file_stem().expect("it has a name").to_string_lossy();
        list += &format!("<file preprocess=\"xml-stripblanks\">{name}.ui</file>\n");
    }
    list += "<file>style.css</file>\n</gresource></gresources>\n";
    let resources = out.join("glossa.gresource.xml");
    fs::write(&resources, list).expect("it can be written");
    glib_build_tools::compile_resources(
        &[ui.as_path(), "data".as_ref()],
        resources.to_str().expect("it is text"),
        "glossa.gresource",
    );

    let messages = out.join("locale/es/LC_MESSAGES");
    fs::create_dir_all(&messages).expect("it can be created");
    run(Command::new("msgfmt")
        .args(["--check", "--output-file"])
        .arg(messages.join("glossa.mo"))
        .arg("po/es.po"));
}
