// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The report for a client: what the technician adds, what is left out, and a look
//! at it before it is saved.

use std::{
    cell::{Cell, RefCell},
    collections::BTreeSet,
    fs::{self, OpenOptions, remove_file},
    io::{self, Write as _},
    os::unix::fs::OpenOptionsExt as _,
    path::{Path, PathBuf},
    rc::Rc,
};

use adw::prelude::*;
use gtk::{gio, glib};
use interpres_client::{ApiError, ErrorCode};
use interpres_common::report::{Language, Options, Section, generate};

use crate::{
    daemon::Daemon,
    error_view::ErrorView,
    sessions::{export_to, heading, in_page},
    text::{fill, gettext},
    widgets::{action_button, column, note, text_box, when_pressed},
};

struct Form {
    daemon: Daemon,
    id: String,
    error: ErrorView,
    language: adw::ComboRow,
    technician: adw::EntryRow,
    client: adw::EntryRow,
    equipment: adw::EntryRow,
    comments: gtk::TextView,
    sections: Vec<(Section, adw::SwitchRow)>,
    preview: gtk::Button,
    save: gtk::Button,
    saved: gtk::Label,
    /// Files that the browser shows, until this page closes.
    previews: RefCell<Vec<PathBuf>>,
    count: Cell<u32>,
}

/// The page where the report of a session is prepared.
#[must_use]
pub fn page(daemon: &Daemon, id: &str) -> adw::NavigationPage {
    let entry = |title: String| adw::EntryRow::builder().title(title).build();
    let section = |section: Section| {
        let title = match section {
            Section::Configuration => gettext("Configuration"),
            Section::Measurements => gettext("Measured values"),
            Section::Received => gettext("Received text"),
            Section::Writes => gettext("Writes"),
            Section::Records => gettext("Records"),
        };
        let row = adw::SwitchRow::builder().title(title).active(true).build();
        (section, row)
    };
    let form = Rc::new(Form {
        daemon: daemon.clone(),
        id: id.into(),
        error: glib::Object::new(),
        language: adw::ComboRow::builder()
            .title(gettext("Language of the report"))
            .model(&gtk::StringList::new(&["English", "Español"]))
            .build(),
        technician: entry(gettext("Technician")),
        client: entry(gettext("Client")),
        equipment: entry(gettext("Equipment")),
        comments: text_box(&gettext("Conclusions")),
        sections: Section::ALL.map(section).into(),
        preview: action_button("web-browser-symbolic", &gettext("Preview in the browser")),
        save: action_button("document-save-symbolic", &gettext("Save the report…")),
        saved: note(""),
        previews: RefCell::default(),
        count: Cell::default(),
    });
    let page = in_page(&gettext("Report for a client"), &form.build());
    when_pressed(&form.preview, &form, async |form| form.show().await);
    when_pressed(&form.save, &form, async |form| form.save().await);
    page.connect_destroy(move |_| {
        for path in form.previews.take() {
            let _ = remove_file(path);
        }
    });
    page
}

impl Form {
    fn build(&self) -> gtk::Box {
        let content = column();
        self.error.set_visible(false);
        content.append(&self.error);

        let people = adw::PreferencesGroup::new();
        let names = glib::language_names();
        let spanish = names.first().is_some_and(|name| name.starts_with("es"));
        self.language.set_selected(spanish.into());
        people.add(&self.language);
        self.technician.set_text(&remembered_technician());
        for row in [&self.technician, &self.client, &self.equipment] {
            people.add(row);
        }
        content.append(&people);

        content.append(&heading(&gettext("Conclusions")));
        content.append(&note(&gettext(
            "They appear under your name, apart from what was recorded, with the notes of the \
             session. Write #12 to lead to record 12.",
        )));
        content.append(&self.comments);

        content.append(&heading(&gettext("What it has")));
        content.append(&note(&gettext(
            "The summary, the failures and the missing data are always there. The report says \
             what you leave out.",
        )));
        let sections = adw::PreferencesGroup::new();
        for (_, row) in &self.sections {
            sections.add(row);
        }
        content.append(&sections);

        content.append(&note(&gettext(
            "Look at it before you send it: it can have passwords and other data of the client. \
             The browser can also print it or save it as PDF.",
        )));
        content.append(&self.preview);
        content.append(&self.save);
        content.append(&self.saved);
        content
    }

    fn options(&self) -> Options {
        let buffer = self.comments.buffer();
        let (start, end) = buffer.bounds();
        let excluded = self.sections.iter().filter(|(_, row)| !row.is_active());
        Options {
            language: match self.language.selected() {
                1 => Language::Spanish,
                _ => Language::English,
            },
            technician: self.technician.text().into(),
            client: self.client.text().into(),
            equipment: self.equipment.text().into(),
            comments: buffer.text(&start, &end, false).into(),
            excluded: excluded
                .map(|(section, _)| *section)
                .collect::<BTreeSet<_>>(),
        }
    }

    /// A new name in a directory that only this user can read.
    fn temporary(&self, extension: &str) -> PathBuf {
        let number = self.count.replace(self.count.get() + 1);
        let process = std::process::id();
        let name = format!("glossa-report-{process}-{}-{number}.{extension}", self.id);
        glib::user_runtime_dir().join(name)
    }

    /// The report, from the same file that `Export…` gives.
    async fn generate(&self) -> Result<String, ApiError> {
        let options = self.options();
        remember_technician(&options.technician);
        let package = self.temporary("tar.zst");
        export_to(&self.daemon, &self.id, package.clone()).await?;
        let result = gio::spawn_blocking(move || {
            let result = generate(&package, &options);
            let _ = remove_file(&package);
            result
        });
        result
            .await
            .unwrap_or_else(|_| Err(io::Error::other("it ended by an internal error")))
            .map_err(|error| report_error(&error.to_string()))
    }

    async fn show(&self) {
        let path = self.temporary("html");
        let result = async {
            let html = self.generate().await?;
            write(&path, &html).map_err(|error| report_error(&error.to_string()))?;
            self.previews.borrow_mut().push(path.clone());
            let launcher = gtk::FileLauncher::new(Some(&gio::File::for_path(&path)));
            launcher
                .launch_future(self.window().as_ref())
                .await
                .map_err(|error| {
                    ApiError::new(
                        ErrorCode::Unsupported,
                        format!("No program opened the preview: {error}"),
                        "Save the report and open it with a browser.",
                    )
                })
        };
        self.error.report(result.await);
    }

    async fn save(&self) {
        self.saved.set_visible(false);
        let dialog = gtk::FileDialog::builder()
            .title(gettext("Save the report"))
            .initial_name(format!("report-{}.html", self.id))
            .build();
        let file = match dialog.save_future(self.window().as_ref()).await {
            Ok(file) => file,
            // Closing the dialog is not an error.
            Err(error) if error.matches(gtk::DialogError::Dismissed) => return,
            Err(error) => {
                self.error
                    .report(Err::<(), _>(report_error(&error.to_string())));
                return;
            }
        };
        let result = match (self.generate().await, file.path()) {
            (Ok(html), Some(path)) => write(&path, &html)
                .map(|()| path)
                .map_err(|error| report_error(&error.to_string())),
            (Ok(_), None) => Err(report_error("this place has no path")),
            (Err(error), _) => Err(error),
        };
        if let Some(path) = self.error.report(result) {
            let place = path.display().to_string();
            let text = gettext("The report is in {file}");
            self.saved.set_label(&fill(&text, &[("file", &place)]));
            self.saved.set_visible(true);
        }
    }

    fn window(&self) -> Option<gtk::Window> {
        self.save.root().and_downcast()
    }
}

/// Only this user can read it. The dialog already asked before replacing a file.
fn write(path: &Path, html: &str) -> io::Result<()> {
    OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)?
        .write_all(html.as_bytes())
}

fn report_error(text: &str) -> ApiError {
    ApiError::new(
        ErrorCode::Internal,
        format!("The report was not written: {text}"),
        "Choose another place and check its free space.",
    )
}

fn technician_file() -> PathBuf {
    glib::user_config_dir().join("glossa/technician")
}

fn remembered_technician() -> String {
    let name = fs::read_to_string(technician_file()).unwrap_or_default();
    name.trim().to_owned()
}

/// It is only a convenience, so a failure does not matter.
fn remember_technician(name: &str) {
    let path = technician_file();
    if name != remembered_technician()
        && let Some(directory) = path.parent()
        && fs::create_dir_all(directory).is_ok()
    {
        let _ = fs::write(path, name);
    }
}
