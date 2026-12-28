// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Sequences that are repeated: writing them, knowing what they do before they run
//! and seeing how each step ended.

use std::{
    cell::RefCell,
    fs, io,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use adw::prelude::*;
use gtk::glib;
use interpres_client::{ApiError, ErrorCode};
use interpres_common::onewire::celsius;
use interpres_common::script::{self, Action, PROTOCOLS, Script};
use interpres_common::{
    Answer, command,
    runner::{Outcome, Plan, Stopped, writes},
};
use tokio::sync::mpsc;

use crate::{
    adc, chips,
    daemon::Daemon,
    error_view::ErrorView,
    log::hex,
    sessions::{ask_text, in_page},
    text::{self, fill, gettext, level, ngettext, signal},
    widgets::{
        CommandLine, action_button, announce_changes, ask, column, note, text_box, when_pressed,
    },
};

/// Errors that are listed at once.
const ERRORS: usize = 5;

fn directory() -> PathBuf {
    glib::user_data_dir().join("glossa/scripts")
}

fn path_of(name: &str) -> PathBuf {
    directory().join(format!("{name}.txt"))
}

/// Whether it can be the name of a file here.
#[must_use]
pub fn is_name(name: &str) -> bool {
    let bad = |c: char| c == '/' || c.is_control();
    !name.is_empty() && name.len() <= 100 && !name.starts_with('.') && !name.contains(bad)
}

/// Writes a whole script, or leaves the previous one as it was.
fn store(path: &Path, text: &str) -> Result<(), ApiError> {
    let write = || -> Result<(), String> {
        fs::create_dir_all(directory()).map_err(|error| error.to_string())?;
        glib::file_set_contents(path, text.as_bytes()).map_err(|error| error.to_string())
    };
    write().map_err(|error| {
        ApiError::new(
            ErrorCode::Internal,
            format!("The script was not saved: {error}"),
            "Check the free space.",
        )
    })
}

/// Asks for a name and saves a new script. Returns its name.
///
/// # Errors
///
/// Fails if the name is not valid, exists or cannot be written.
pub async fn save_new(
    parent: &impl IsA<gtk::Widget>,
    text: &str,
) -> Result<Option<String>, ApiError> {
    let title = gettext("New script");
    let about = gettext("A name, such as what it checks.");
    let Some(name) = ask_text(parent, &title, &about, &gettext("Create")).await else {
        return Ok(None);
    };
    let refuse = |message: &str| {
        let action = "Choose another name.";
        Err(ApiError::new(ErrorCode::Unsupported, message, action))
    };
    if !is_name(&name) {
        return refuse("The name cannot be that of a file");
    }
    let path = path_of(&name);
    if path.exists() {
        return refuse("There is another script with this name");
    }
    store(&path, text).map(|()| Some(name))
}

struct List {
    daemon: Daemon,
    navigation: adw::NavigationView,
    error: ErrorView,
    rows: gtk::ListBox,
    nothing: gtk::Label,
    create: gtk::Button,
}

/// The page with every script.
#[must_use]
pub fn page(daemon: &Daemon) -> adw::NavigationPage {
    let list = Rc::new(List {
        daemon: daemon.clone(),
        navigation: adw::NavigationView::new(),
        error: glib::Object::new(),
        rows: gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .css_classes(["boxed-list"])
            .build(),
        nothing: note(&gettext("There are no scripts yet.")),
        create: action_button("list-add-symbolic", &gettext("New script…")),
    });
    let content = column();
    list.error.set_visible(false);
    content.append(&list.error);
    content.append(&note(&gettext(
        "A script repeats the same operations, such as a check on ten boards. The page of each \
         I2C bus can also save what you did as a script.",
    )));
    content.append(&list.create);
    content.append(&list.nothing);
    content.append(&list.rows);
    list.navigation.add(&in_page(&gettext("Scripts"), &content));
    when_pressed(&list.create, &list, async |list| {
        let saved = save_new(&list.rows, "").await;
        if let Some(Some(name)) = list.error.report(saved) {
            list.open(&name);
        }
    });
    let weak = Rc::downgrade(&list);
    list.navigation.connect_popped(move |_, _| {
        if let Some(list) = weak.upgrade() {
            list.show();
        }
    });
    let weak = Rc::downgrade(&list);
    list.rows.connect_map(move |_| {
        if let Some(list) = weak.upgrade() {
            list.show();
        }
    });
    list.show();
    let page = adw::NavigationPage::builder()
        .title(gettext("Scripts"))
        .child(&list.navigation)
        .build();
    page.connect_destroy(move |_| {
        let _ = &list;
    });
    page
}

impl List {
    fn show(self: &Rc<Self>) {
        self.rows.remove_all();
        // It does not exist until the first one is saved.
        let files = fs::read_dir(directory()).into_iter().flatten().flatten();
        let names = files.filter_map(|file| {
            let name = file.file_name().into_string().ok()?;
            Some(name.strip_suffix(".txt")?.to_owned())
        });
        let mut names: Vec<_> = names.collect();
        names.sort_unstable();
        for name in &names {
            let text = read(&path_of(name)).unwrap_or_default();
            let about = match script::parse(&text) {
                Ok(script) => summary(&script),
                Err(_) if text.trim().is_empty() => gettext("Empty"),
                Err(_) => gettext("It has errors"),
            };
            let row = adw::ActionRow::builder()
                .use_markup(false)
                .title(name)
                .subtitle(about)
                .activatable(true)
                .build();
            row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
            let (list, name) = (Rc::downgrade(self), name.clone());
            row.connect_activated(move |_| {
                if let Some(list) = list.upgrade() {
                    list.open(&name);
                }
            });
            self.rows.append(&row);
        }
        self.rows.set_visible(!names.is_empty());
        self.nothing.set_visible(names.is_empty());
    }

    fn open(&self, name: &str) {
        self.navigation
            .push(&editor(&self.daemon, name, &self.navigation));
    }
}

fn read(path: &Path) -> io::Result<String> {
    fs::read_to_string(path)
}

/// How long a script is and what it writes.
fn summary(script: &Script) -> String {
    let count = script.steps.len();
    let steps = ngettext("{n} step", "{n} steps", count);
    let writes = match writes(script).len() {
        0 => gettext("it does not write"),
        n => ngettext("{n} write", "{n} writes", n),
    };
    format!("{steps}, {writes}")
}

struct Editor {
    daemon: Daemon,
    path: PathBuf,
    error: ErrorView,
    text: gtk::TextView,
    problems: gtk::Label,
    /// One for each protocol of the script with several buses.
    choices: adw::PreferencesGroup,
    rows: RefCell<Vec<(&'static str, Vec<String>, adw::ComboRow)>>,
    run: gtk::Button,
    stop_button: gtk::Button,
    command: CommandLine,
    results: gtk::ListBox,
    end: gtk::Label,
    script: RefCell<Option<Script>>,
    /// Ends the script that runs. Without one, nothing runs.
    stop: RefCell<Option<Arc<AtomicBool>>>,
}

fn editor(daemon: &Daemon, name: &str, navigation: &adw::NavigationView) -> adw::NavigationPage {
    let editor = Rc::new(Editor {
        daemon: daemon.clone(),
        path: path_of(name),
        error: glib::Object::new(),
        text: text_box(&gettext("Script")),
        problems: note(""),
        choices: adw::PreferencesGroup::new(),
        rows: RefCell::default(),
        run: action_button("media-playback-start-symbolic", &gettext("Run")),
        stop_button: action_button("media-playback-stop-symbolic", &gettext("Stop")),
        command: CommandLine::new(),
        results: gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .css_classes(["boxed-list"])
            .visible(false)
            .build(),
        end: note(""),
        script: RefCell::default(),
        stop: RefCell::default(),
    });
    let content = column();
    editor.error.set_visible(false);
    editor.text.add_css_class("monospace");
    editor.text.set_height_request(192);
    editor.end.remove_css_class("caption");
    announce_changes(&editor.end);
    let delete = action_button("user-trash-symbolic", &gettext("Delete the script…"));
    let example = note(&gettext(
        "Such as: bus i2c, then [0x76 0xd0 r] and expect 0x60, each on its own line. The guide of \
         scripts explains every word.",
    ));
    for widget in [
        editor.error.upcast_ref::<gtk::Widget>(),
        example.upcast_ref(),
        editor.text.upcast_ref(),
        editor.problems.upcast_ref(),
        editor.choices.upcast_ref(),
        editor.run.upcast_ref(),
        editor.stop_button.upcast_ref(),
        editor.command.root.upcast_ref(),
        editor.end.upcast_ref(),
        editor.results.upcast_ref(),
        delete.upcast_ref(),
    ] {
        content.append(widget);
    }
    match read(&editor.path) {
        Ok(text) => editor.text.buffer().set_text(&text),
        Err(error) => {
            // Writing here would replace something that was not seen.
            editor.text.set_sensitive(false);
            let error = ApiError::new(ErrorCode::Internal, error.to_string(), "Check the file.");
            editor.error.report::<()>(Err(error));
        }
    }
    let command = format!(
        "interpres-cli script run {}",
        command::quote(&editor.path.display().to_string())
    );
    editor.command.show(&command);
    editor.connect();
    editor.check();
    let page = in_page(name, &content);
    let weak = navigation.downgrade();
    when_pressed(&delete, &editor, async move |editor| {
        let title = gettext("Delete this script?");
        let text = gettext("It cannot be recovered. What it already did stays in the sessions.");
        if ask(&editor.run, &title, &text, &gettext("Delete")).await
            && fs::remove_file(&editor.path).is_ok()
            && let Some(navigation) = weak.upgrade()
        {
            navigation.pop();
        }
    });
    let owner = Rc::clone(&editor);
    page.connect_hidden(move |_| owner.stop());
    page
}

impl Editor {
    fn connect(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.text.buffer().connect_changed(move |_| {
            if let Some(editor) = weak.upgrade() {
                let text = editor.content();
                editor.error.report(store(&editor.path, &text));
                editor.check();
            }
        });
        when_pressed(&self.run, self, async |editor| editor.run().await);
        let weak = Rc::downgrade(self);
        self.stop_button.connect_clicked(move |_| {
            if let Some(editor) = weak.upgrade() {
                editor.stop();
            }
        });
        let weak = Rc::downgrade(self);
        self.daemon.follow(&self.run, move |_, _| {
            if let Some(editor) = weak.upgrade() {
                editor.check();
            }
        });
    }

    fn content(&self) -> String {
        let buffer = self.text.buffer();
        let (start, end) = buffer.bounds();
        buffer.text(&start, &end, false).into()
    }

    fn stop(&self) {
        if let Some(stop) = &*self.stop.borrow() {
            stop.store(true, Ordering::Relaxed);
        }
    }

    /// Says what the script would do, or everything that is wrong.
    fn check(&self) {
        let text = self.content();
        let running = self.stop.borrow().is_some();
        let (label, script) = match script::parse(&text) {
            Ok(script) => (summary(&script), Some(script)),
            Err(_) if text.trim().is_empty() => (gettext("The script is empty."), None),
            Err(errors) => {
                let mut lines: Vec<_> = errors
                    .iter()
                    .take(ERRORS)
                    .map(|error| {
                        let place = fill(
                            &gettext("Line {line}, column {column}"),
                            &[
                                ("line", &error.line.to_string()),
                                ("column", &(error.error.position + 1).to_string()),
                            ],
                        );
                        format!("{place}: {}", error.error.message)
                    })
                    .collect();
                if errors.len() > ERRORS {
                    lines.push("…".into());
                }
                (lines.join("\n"), None)
            }
        };
        self.problems.set_label(&label);
        self.problems.set_visible(true);
        self.show_choices(script.as_ref());
        let writes = script.as_ref().is_some_and(|s| !writes(s).is_empty());
        let (class, other) = if writes {
            ("destructive-action", "suggested-action")
        } else {
            ("suggested-action", "destructive-action")
        };
        self.run.add_css_class(class);
        self.run.remove_css_class(other);
        let connected = self.daemon.state().equipment().is_some();
        self.run
            .set_sensitive(script.is_some() && connected && !running);
        self.run.set_visible(!running);
        self.stop_button.set_visible(running);
        self.script.replace(script);
    }

    /// Asks which bus to use, only if there are several.
    fn show_choices(&self, script: Option<&Script>) {
        let state = self.daemon.state();
        let bridges = state.equipment().map(|e| e.bridges.as_slice());
        let buses = || bridges.unwrap_or_default().iter().flat_map(|b| &b.buses);
        let wanted: Vec<(&'static str, Vec<String>)> = PROTOCOLS
            .into_iter()
            .filter(|protocol| {
                let steps = script.iter().flat_map(|script| &script.steps);
                let mut names = steps.filter_map(|step| match &step.action {
                    Action::Bus(name) => Some(name),
                    _ => None,
                });
                names.any(|name| name == protocol)
            })
            .map(|protocol| {
                let found = buses().filter(|bus| bus.protocol == protocol);
                (protocol, found.map(|bus| bus.id.clone()).collect())
            })
            .filter(|(_, found): &(_, Vec<String>)| found.len() > 1)
            .collect();
        let mut rows = self.rows.borrow_mut();
        let same = rows
            .iter()
            .map(|(protocol, buses, _)| (*protocol, buses))
            .eq(wanted.iter().map(|(protocol, buses)| (*protocol, buses)));
        if !same {
            for (_, _, row) in rows.drain(..) {
                self.choices.remove(&row);
            }
            for (protocol, buses) in wanted {
                let names: Vec<_> = buses.iter().map(String::as_str).collect();
                let title = fill(&gettext("Bus for {name}"), &[("name", protocol)]);
                let row = adw::ComboRow::builder()
                    .title(title)
                    .model(&gtk::StringList::new(&names))
                    .build();
                self.choices.add(&row);
                rows.push((protocol, buses, row));
            }
        }
        self.choices.set_visible(!rows.is_empty());
    }

    async fn run(self: &Rc<Self>) {
        let (Some(script), Some(equipment)) = (
            self.script.borrow().clone(),
            self.daemon.state().equipment().cloned(),
        ) else {
            return;
        };
        let chosen: Vec<_> = self
            .rows
            .borrow()
            .iter()
            .filter_map(|(_, buses, row)| buses.get(row.selected() as usize).cloned())
            .collect();
        let plan = Plan::new(script, &equipment.bridges, &chosen);
        let Some(plan) = self.error.report(plan) else {
            return;
        };
        if !self.accept(&plan).await {
            return;
        }
        self.results.remove_all();
        self.end.set_visible(false);
        let stop = Arc::new(AtomicBool::new(false));
        self.stop.replace(Some(Arc::clone(&stop)));
        self.text.set_editable(false);
        self.check();
        let (sender, mut steps) = mpsc::unbounded_channel();
        let work = move |client: interpres_client::Client| async move {
            let each = |step: &script::Step, outcome: &Outcome| {
                // Without a window, nobody waits for it.
                let _ = sender.send((step.clone(), outcome.clone()));
            };
            Ok(plan.run(&client, &stop, each).await)
        };
        let show = async {
            while let Some((step, outcome)) = steps.recv().await {
                let failed = matches!(outcome, Outcome::Failed(_) | Outcome::NotCompared);
                self.add(step.line, &step.text, &describe(&outcome), failed);
            }
        };
        let (done, ()) = tokio::join!(self.daemon.call(work), show);
        self.stop.replace(None);
        self.text.set_editable(true);
        self.check();
        self.daemon.refresh();
        match self.error.report(done) {
            Some(Ok(())) => {
                self.end.set_label(&gettext("The script reached its end."));
                self.end.set_visible(true);
            }
            Some(Err(stopped)) => self.show_stopped(stopped),
            None => {}
        }
    }

    /// Lists the writes and asks for them.
    async fn accept(&self, plan: &Plan) -> bool {
        if plan.writes().is_empty() {
            return true;
        }
        // The signals that the bridge would really make, which must be seen before.
        let own = plan.clone();
        let look = move |client: interpres_client::Client| async move { own.look(&client).await };
        let looked = self.daemon.call(look).await;
        let Some(writes) = self.error.report(looked) else {
            return false;
        };
        let lines: Vec<_> = writes
            .iter()
            .map(|write| {
                let voltage = level(write.voltage_mv);
                let text = format!("{}: {} · {} · {voltage}", write.line, write.text, write.bus);
                let Some(real) = &write.real else {
                    return text;
                };
                let real = signal(real.period_ns, real.pulse_ns);
                let about = gettext(
                    "The bridge makes {signal}. It goes on while the computer sleeps, if the USB \
                     port keeps its power.",
                );
                format!("{text}\n{}", fill(&about, &[("signal", &real)]))
            })
            .collect();
        let count = ngettext(
            "The script writes once:",
            "The script writes {n} times:",
            writes.len(),
        );
        let advice = gettext(
            "Measure the voltage of the circuit first: a wrong one can destroy the device or the \
             bridge.",
        );
        let text = format!("{count}\n\n{}\n\n{advice}", lines.join("\n"));
        let title = gettext("Run a script that writes?");
        ask(&self.run, &title, &text, &gettext("Run and write")).await
    }

    fn add(&self, line: usize, text: &str, result: &str, failed: bool) {
        let row = adw::ActionRow::builder()
            .use_markup(false)
            .title(format!("{line}: {text}"))
            .subtitle(result)
            .subtitle_selectable(true)
            .build();
        if failed {
            row.add_prefix(&gtk::Image::from_icon_name("dialog-warning-symbolic"));
        }
        self.results.append(&row);
        self.results.set_visible(true);
    }

    fn show_stopped(&self, stopped: Stopped) {
        let line = stopped.line.to_string();
        let mut text = if let Some(error) = stopped.error {
            // The title says what happened, and the message has the exact reason.
            let (title, _) = text::error(error.code);
            let result = if error.code == ErrorCode::BusFailure {
                error.message.clone()
            } else {
                format!("{title}. {}", error.message)
            };
            self.add(stopped.line, &stopped.text, &result, true);
            if error.code != ErrorCode::BusFailure {
                self.error.report::<()>(Err(*error));
            }
            fill(&gettext("It stopped at line {line}."), &[("line", &line)])
        } else {
            fill(
                &gettext("You stopped it before line {line} ended."),
                &[("line", &line)],
            )
        };
        if stopped.not_run > 0 {
            text.push(' ');
            text += &ngettext(
                "The step after it did not run.",
                "The {n} steps after it did not run.",
                stopped.not_run,
            );
        }
        self.end.set_label(&text);
        self.end.set_visible(true);
    }
}

/// How a step ended.
fn describe(outcome: &Outcome) -> String {
    match outcome {
        Outcome::Bus(bus) => bus.clone(),
        Outcome::Waited => gettext("Done"),
        Outcome::Matched => gettext("It is the expected value"),
        Outcome::NotCompared => gettext("Not compared: the operation before failed"),
        Outcome::Failed(error) => fill(
            &gettext("Failed, and the script allows it: {error}"),
            &[("error", &error.message)],
        ),
        Outcome::Answer(answer) => describe_answer(answer),
    }
}

fn describe_answer(answer: &Answer) -> String {
    let high = |high| {
        if high {
            gettext("high")
        } else {
            gettext("low")
        }
    };
    match answer {
        Answer::Data(data) => hex(&data.data),
        Answer::Spi(answer) => hex(answer.asked()),
        Answer::Written { .. } => gettext("Written. The device accepted it"),
        Answer::Scan(scan) => {
            let present = hex(&scan.present);
            let present = if present.is_empty() {
                gettext("none")
            } else {
                present
            };
            let mut text = fill(&gettext("Present: {addresses}"), &[("addresses", &present)]);
            let unknown = scan.failed.len() + scan.untested.len();
            if unknown > 0 {
                text += " · ";
                text += &ngettext(
                    "{n} address without a result",
                    "{n} addresses without a result",
                    unknown,
                );
            }
            text
        }
        Answer::Chip(chip) => chips::summary(chip),
        Answer::Lines(lines) => ngettext("{n} line described", "{n} lines described", lines.len()),
        Answer::Level { high: level, .. } => high(*level),
        Answer::Adc(reading) => {
            let (title, details) = adc::describe(reading);
            format!("{title}\n{details}")
        }
        Answer::OneWire(search) => {
            let numbers = search.devices.iter().map(|own| own.number.as_str());
            let numbers: Vec<_> = numbers.collect();
            if numbers.is_empty() {
                gettext("No response observed")
            } else {
                numbers.join(", ")
            }
        }
        Answer::Temperature(own) => {
            let text = celsius(own.celsius, own.resolution_bits);
            if own.may_be_initial {
                fill(
                    &gettext("{value}, which may be a thermometer that did not measure"),
                    &[("value", &text)],
                )
            } else {
                text
            }
        }
        Answer::Rounded(own) => fill(
            &gettext("It would make {signal}"),
            &[("signal", &signal(own.period_ns, own.pulse_ns))],
        ),
        Answer::Signal(own) => fill(
            &gettext("On: {signal}"),
            &[("signal", &signal(own.period_ns, own.pulse_ns))],
        ),
        Answer::Voltage(check) if check.warning.is_empty() => gettext("Declared"),
        Answer::Voltage(check) => check.warning.clone(),
        Answer::Edges(watched) => {
            let totals = &watched.totals;
            let text = gettext(
                "Edges: {n} · lost by Linux: {lost} · times that the bridge lost some: {times}. \
                 If it lost the last ones, it did not say so.",
            );
            let values = [
                ("n", totals.edges().to_string()),
                ("lost", totals.lost().to_string()),
                ("times", totals.bridge_lost.to_string()),
            ];
            fill(
                &text,
                &values
                    .each_ref()
                    .map(|(name, value)| (*name, value.as_str())),
            )
        }
        Answer::Released => gettext("Every output is an input again"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_stay_in_their_directory() {
        for name in ["Check a board", "BME280", "ñandú 1.5"] {
            assert!(is_name(name), "{name}");
        }
        for name in ["", "../x", "/etc/passwd", ".hidden", "a\nb", "a/b"] {
            assert!(!is_name(name), "{name}");
        }
    }
}
