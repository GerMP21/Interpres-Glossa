// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! CU-10: find last week's work and give it to the client, without a terminal.

use std::{collections::BTreeMap, fs, path::PathBuf};

use adw::prelude::*;
use interpres::sessions::Recorder;
use interpres_common::{
    package,
    session::{Outcome, Request, Status},
};

use crate::{
    Case, ENGLISH, SPANISH,
    stage::{Equipment, User},
};

pub const CASES: &[Case] = &[
    ("sessions_are_found", ENGLISH, found),
    ("sessions_say_what_is_wrong", ENGLISH, wrong),
    ("sessions_are_exported_and_verified", ENGLISH, export),
    ("sessions_have_a_report", ENGLISH, report),
    ("sessions_in_spanish", SPANISH, spanish),
];

/// Sessions of other days: closed, interrupted, damaged, of a later version and
/// without the fields that were added later.
fn equipment() -> Equipment {
    let mut equipment = Equipment::new();
    let root = directory(&equipment);
    let mut recorder = Recorder::new(&root).expect("it works");
    let operation = |bridge: &str, result| {
        let request = Request {
            client: "test".into(),
            bus: format!("{bridge}/i2c"),
            bridge: bridge.into(),
            operation: "i2c.write".into(),
            address: Some(0x76),
            written: "f427".into(),
            voltage_mv: Some(3300),
            ..Request::default()
        };
        let outcome = Outcome {
            result,
            read: String::new(),
            details: Default::default(),
            error: None,
            duration_us: Some(1),
        };
        (request, outcome)
    };
    for (name, bridge) in [
        ("Pump of client A", "cp2112-0001"),
        ("Lossy", "mcp2221-0001"),
    ] {
        recorder.open(name, "test").expect("it opens");
        let (request, outcome) = operation(bridge, Status::Ok);
        let intent = recorder.intent(request).expect("it records");
        recorder.result(intent, outcome).expect("it records");
        if name == "Lossy" {
            recorder.loss(None, "disk_too_slow", Some(7)).expect("ok");
        }
        recorder.close().expect("it closes");
    }
    recorder.open("Broken off", "test").expect("it opens");
    let (request, _) = operation("mcp2221-0001", Status::Ok);
    let _never_finished = recorder.intent(request).expect("it records");
    drop(recorder);
    let write = |id: &str, metadata: &str| {
        fs::create_dir(root.join(id)).expect("it is new");
        fs::write(root.join(id).join("sesion.toml"), metadata).expect("it is written");
    };
    write("20200101-000000", "format = 99\n");
    write("20200102-000000", OLD);
    equipment.start_simple();
    equipment
}

/// As the first version of the program wrote them.
const OLD: &str = r#"format = 1
id = "20200102-000000"
name = "First version"
automatic = false
state = "closed"
started = "2020-01-02T09:30:00.123456-03:00"
ended = "2020-01-02T10:02:41.000417-03:00"
time_zone = "America/Montevideo"
program_version = "0.0.1"
operations = 0
losses = 0
"#;

fn directory(equipment: &Equipment) -> PathBuf {
    equipment.bus.directory().join("sessions")
}

/// Everything that a session has.
fn content(path: PathBuf) -> BTreeMap<PathBuf, Vec<u8>> {
    let files = fs::read_dir(path).expect("it exists");
    let paths = files.map(|file| file.expect("it is readable").path());
    paths
        .map(|path| (path.clone(), fs::read(path).expect("it is a file")))
        .collect()
}

fn found() {
    let equipment = equipment();
    let user = User::start(&equipment, 360);
    user.press("Sessions");
    user.expect("5 sessions");
    for text in [
        "Pump of client A",
        "Lossy",
        "Broken off",
        "First version",
        "20200101-000000",
    ] {
        user.expect(text);
    }
    user.expect_usable();
    user.picture("sessions-360");
    user.press("More filters");
    user.entry("Bridge, such as cp2112").set_text("CP2112");
    user.expect("1 session");
    assert!(!user.sees("Lossy"));
    user.entry("Bridge, such as cp2112").set_text("");
    user.entry("First day, such as 2026-12-23")
        .set_text("2020-01");
    user.expect("Write the days as 2026-12-23.");
    user.entry("First day, such as 2026-12-23")
        .set_text("2020-01-02");
    user.entry("Last day").set_text("2020-01-02");
    user.expect("1 session");
    user.expect("First version");
    user.expect_usable();
    user.picture("sessions-filters-360");
    user.entry("Last day").set_text("2020-01-01");
    user.expect("No session matches.");
}

fn wrong() {
    let equipment = equipment();
    let root = directory(&equipment);
    let old = root.join("20200102-000000");
    let future = root.join("20200101-000000");
    let before = (content(old.clone()), content(future.clone()));
    let user = User::start(&equipment, 360);
    user.press("Sessions");
    user.press("Lossy");
    user.expect("Data is missing: the disk was too slow.");
    user.expect("mcp2221-0001/i2c");
    user.expect("1, 0 with a failure or unknown");
    user.expect("3.3 V");
    user.press("Equipment and settings");
    user.expect("serial number not recorded");
    user.press("Equipment and settings");
    user.press("Problems");
    user.expect("the disk was too slow (7)");
    user.expect_gone("i2c.write");
    user.expect_usable();
    user.picture("sessions-lossy-360");
    user.back();

    user.press("Broken off");
    user.expect("It was interrupted.");
    user.expect("Data is missing: Interpres stopped suddenly.");
    user.press("Writes");
    user.expect("unknown: it may have happened or not");
    user.back();

    user.press("First version");
    user.expect("32 min 40 s");
    user.expect("Complete");
    // What it does not have is not invented.
    user.press("Equipment and settings");
    user.expect("Not recorded");
    user.back();
    user.press("20200101-000000");
    user.expect("was left as it is");
    user.expect("Cannot be read");
    assert!(!user.sees("Export…"));
    user.expect_usable();
    user.picture("sessions-unreadable-360");
    assert_eq!(
        (content(old), content(future)),
        before,
        "looking changes nothing"
    );
}

fn home() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").expect("it is of this test"))
}

/// Without the portal of a desktop, GTK shows its own dialog.
#[allow(deprecated, reason = "GTK itself uses this dialog without a portal")]
fn choose_file(user: &User, name: &str) {
    let dialog = || {
        gtk::Window::list_toplevels()
            .into_iter()
            .find_map(|w| w.downcast::<gtk::FileChooserDialog>().ok())
    };
    user.until("it asks where", |_| dialog().is_some());
    let dialog = dialog().expect("it is there");
    let folder = gtk::gio::File::for_path(home());
    let chosen = || dialog.file().and_then(|file| file.path()) == Some(home().join(name));
    // It reads folders in the background, and until then it has no answer. On a
    // busy computer, the folder where it started can arrive after ours.
    for _ in 0..10 {
        dialog
            .set_current_folder(Some(&folder))
            .expect("the folder exists");
        dialog.set_current_name(name);
        user.until("the dialog has a file", |_| dialog.file().is_some());
        user.rest();
        if chosen() {
            break;
        }
    }
    assert!(chosen(), "the dialog kept another folder");
    dialog.response(gtk::ResponseType::Accept);
}

/// Something that opens web pages, and only copies them.
fn install_browser() -> PathBuf {
    let copy = home().join("opened.html");
    let applications = home().join("data/applications");
    fs::create_dir_all(&applications).expect("it is created");
    fs::create_dir_all(home().join("config")).expect("it is created");
    let entry = format!(
        "[Desktop Entry]\nType=Application\nName=Copy\nMimeType=text/html;\nExec=cp %f {}\n",
        copy.display()
    );
    fs::write(applications.join("copy.desktop"), entry).expect("it is written");
    let default = "[Default Applications]\ntext/html=copy.desktop\n";
    fs::write(home().join("config/mimeapps.list"), default).expect("it is written");
    copy
}

fn report() {
    let equipment = equipment();
    let opened = install_browser();
    let user = User::start(&equipment, 360);
    user.press("Sessions");
    user.press("Lossy");
    user.press("Report for a client…");
    user.expect("Language of the report");
    user.entry("Technician").set_text("Ana Pérez");
    user.entry("Client").set_text("Client <b>");
    let widgets = user.widgets();
    let text = widgets
        .iter()
        .filter_map(|w| w.downcast_ref::<gtk::TextView>())
        .find(|view| view.is_mapped() && view.parent().is_some_and(|p| p.is::<gtk::Box>()));
    let text = text.expect("there is a place for the conclusions");
    text.buffer().set_text("The write worked, see #2.");
    let row = widgets
        .iter()
        .filter_map(|w| w.downcast_ref::<adw::SwitchRow>())
        .find(|row| row.title() == "Configuration");
    row.expect("there is a switch").set_active(false);
    // They would keep the page after leaving it.
    drop(widgets);
    user.expect_usable();
    user.picture("report-360");
    user.press("Preview in the browser");
    user.until("the browser opens it", |_| {
        fs::read_to_string(&opened).is_ok_and(|text| text.ends_with("</html>\n"))
    });
    let shown = fs::read_to_string(&opened).expect("it is there");
    for text in [
        "Written by Ana Pérez",
        "Client &lt;b&gt;",
        "see <a href=\"#r2\">#2</a>",
        "Data is missing: the disk was too slow",
        "The technician left these parts out: Configuration.",
    ] {
        assert!(shown.contains(text), "{text}\n{shown}");
    }
    user.press("Save the report…");
    choose_file(&user, "report.html");
    user.expect("The report is in ");
    let saved = fs::read_to_string(home().join("report.html")).expect("it is saved");
    assert_eq!(saved, shown);
    user.expect_usable();
    // Nothing is left behind.
    user.back();
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").expect("it is set");
    user.until("the preview is deleted", |_| {
        let files = fs::read_dir(&runtime).expect("it exists");
        let mut names = files.map(|f| f.expect("it is readable").file_name());
        !names.any(|name| name.to_string_lossy().starts_with("glossa-report"))
    });
    // The technician does not write the name again.
    user.press("Report for a client…");
    user.until("it remembers the name", |user| {
        user.entry("Technician").text() == "Ana Pérez"
    });
}

fn export() {
    let mut equipment = equipment();
    let user = User::start(&equipment, 360);
    user.press("Sessions");
    user.press("Start a session…");
    let widgets = user.widgets();
    let mut name = widgets
        .iter()
        .filter_map(|w| w.downcast_ref::<gtk::Entry>());
    name.next_back()
        .expect("it asks for a name")
        .set_text("Tractor");
    user.press("Start");
    user.expect("Recording: Tractor");
    user.expect("6 sessions");
    user.press_nth("Tractor", 0);
    user.expect("Recording");
    assert!(!user.sees("Export…"), "it is not finished");
    user.press("Close the session");
    user.expect("Export…");
    user.entry("Name").set_text("Tractor of client B");
    user.press("Save notes");
    user.expect("Changed on");

    user.press("Export…");
    choose_file(&user, "tractor.tar.zst");
    user.expect("Exported and verified");
    let home = home();
    let checked = package::verify(&home.join("tractor.tar.zst")).expect("it is a package");
    assert_eq!(checked.problems, [""; 0]);
    user.expect(&checked.hash);
    let clipboard = user.window.clipboard();
    assert!(clipboard.content().is_none(), "nobody asked");
    user.press("Copy the file");
    user.expect("Copied. Paste it in a folder, an e-mail or a chat.");
    let content = clipboard.content().expect("it is there");
    let files = content.value(gtk::gdk::FileList::static_type());
    let files = files.expect("it is a file").get::<gtk::gdk::FileList>();
    let files = files.expect("it is a file").files();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].path(), Some(home.join("tractor.tar.zst")));
    assert!(user.button("Open its folder").is_sensitive());
    user.expect_usable();
    user.picture("sessions-exported-360");

    user.back();
    user.expect("Tractor of client B");
    user.expect("Start a session…");

    // Without a complete file there is nothing to share, even if there was before.
    user.press_nth("Tractor of client B", 0);
    user.press("Export…");
    choose_file(&user, "again.tar.zst");
    user.expect("Copy the file");
    equipment.stop();
    user.press("Export…");
    choose_file(&user, "never.tar.zst");
    user.expect("Technical details");
    assert!(!user.sees("Copy the file") && !user.sees("Open its folder"));
}

fn spanish() {
    let equipment = equipment();
    let user = User::start(&equipment, 360);
    user.press("Sesiones");
    user.expect("5 sesiones");
    user.expect_usable();
    user.picture("sessions-es-360");
    user.press("Lossy");
    user.expect("Faltan datos: el disco fue demasiado lento.");
    user.expect_usable();
    user.picture("sessions-es-detail-360");
}
