// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Infrared: records the buttons of a remote control and sends them again.

use std::{
    cell::{Cell, RefCell},
    fs,
    path::PathBuf,
    rc::Rc,
};

use adw::prelude::*;
use gtk::glib;
use interpres_client::{ErrorCode, IrCode, IrDevice};
use interpres_common::infrared;

use crate::{
    bus_page::BusPage,
    daemon::State,
    radio::turned_off_problem,
    scripts::is_name,
    sessions::ask_text,
    text::{fill, gettext, ngettext},
    widgets::{action_button, announce_changes, ask, column, note, scrolled, when_pressed},
};

/// Time to find the remote control and press a button.
const SECONDS: u32 = 15;

fn directory() -> PathBuf {
    glib::user_data_dir().join("glossa/infrared")
}

fn path_of(name: &str) -> PathBuf {
    directory().join(format!("{name}.ir"))
}

struct View {
    page: glib::WeakRef<BusPage>,
    about: gtk::Label,
    record: gtk::Button,
    state: gtk::Label,
    rows: gtk::ListBox,
    nothing: gtk::Label,
    device: Cell<Option<IrDevice>>,
    /// Why it cannot be used at all, or empty.
    problem: RefCell<String>,
    /// A code that is being recorded or sent.
    busy: Cell<bool>,
    senders: RefCell<Vec<gtk::Button>>,
    /// Connection of the last answer.
    generation: Cell<Option<u64>>,
}

/// Fills the page of a bus.
#[must_use]
pub fn view(page: &BusPage) -> gtk::Widget {
    let content = column();
    let view = Rc::new(View {
        page: page.downgrade(),
        about: note(""),
        record: action_button("media-record-symbolic", &gettext("Record a button…")),
        state: note(""),
        rows: gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .css_classes(["boxed-list"])
            .build(),
        nothing: note(&gettext("There are no codes yet.")),
        device: Cell::default(),
        problem: RefCell::default(),
        busy: Cell::default(),
        senders: RefCell::default(),
        generation: Cell::default(),
    });
    view.about.remove_css_class("caption");
    view.about.set_visible(true);
    view.state.set_visible(false);
    announce_changes(&view.state);
    for widget in [
        view.about.upcast_ref::<gtk::Widget>(),
        view.record.upcast_ref(),
        view.state.upcast_ref(),
        view.nothing.upcast_ref(),
        view.rows.upcast_ref(),
    ] {
        content.append(widget);
    }
    content.append(&note(&gettext(
        "Sending moves real things, such as doors, blinds and heaters. Send only codes of your \
         own equipment, with nobody next to it.",
    )));
    when_pressed(&view.record, &view, async |view| view.record().await);
    let weak = Rc::downgrade(&view);
    page.lease().daemon().follow(page, move |page, state| {
        if let Some(view) = weak.upgrade() {
            view.follow(page, state);
        }
    });
    view.show();
    page.keep(view);
    scrolled(&content).upcast()
}

/// What a code is, for its row.
fn describe(code: &IrCode) -> String {
    if !code.complete {
        return fill(
            &gettext("⚠ Incomplete, so it cannot be sent: {reason}"),
            &[("reason", &code.reason)],
        );
    }
    let total: u64 = code.times_us.iter().map(|time| u64::from(*time)).sum();
    let pulses = ngettext("{n} pulse", "{n} pulses", code.times_us.len().div_ceil(2));
    let tenths = (total + 50) / 100;
    format!("{pulses}, {}.{} ms", tenths / 10, tenths % 10)
}

fn read(name: &str) -> Result<IrCode, String> {
    let path = path_of(name);
    let size = fs::metadata(&path).map_err(|error| error.to_string())?;
    if size.len() > infrared::MAX_FILE {
        return Err(gettext("It is too large for a code"));
    }
    let text = fs::read_to_string(path).map_err(|error| error.to_string())?;
    infrared::read(&text)
}

fn save(name: &str, code: &IrCode) -> Result<(), String> {
    fs::create_dir_all(directory()).map_err(|error| error.to_string())?;
    glib::file_set_contents(path_of(name), infrared::write(code).as_bytes())
        .map_err(|error| error.to_string())
}

impl View {
    fn follow(self: &Rc<Self>, page: &BusPage, state: &State) {
        let generation = state.equipment().map(|e| e.generation);
        let problem = turned_off_problem(state.equipment().map(|own| &**own), "ir");
        let problem = problem.map(|(_, action)| action);
        let usable = problem.is_none() && page.is_ready();
        self.problem.replace(problem.unwrap_or_default());
        let generation = generation.filter(|_| usable);
        if self.generation.replace(generation) != generation {
            self.device.set(None);
            if generation.is_some() {
                let view = Rc::clone(self);
                glib::spawn_future_local(async move { view.ask_device().await });
            }
        }
        self.allow();
    }

    async fn ask_device(&self) {
        let Some(page) = self.page.upgrade() else {
            return;
        };
        let device = async {
            page.lease().take().await?;
            let bus = page.lease().bus().to_owned();
            let daemon = page.lease().daemon();
            daemon
                .call(|client| async move { client.ir_describe(&bus).await })
                .await
        };
        if let Some(device) = page.report(device.await) {
            self.device.set(Some(device));
        }
        self.allow();
    }

    /// Offers only what the device can do, and says why not.
    fn allow(&self) {
        let device = self.device.get();
        let free = !self.busy.get();
        let text = match device.map(|device| (device.receives, device.sends)) {
            None => gettext("What this device can do is not known yet."),
            Some((true, true)) => gettext("This device receives and sends."),
            Some((true, false)) => gettext("This device only receives, so it cannot send codes."),
            Some((false, true)) => gettext("This device only sends, so it cannot record codes."),
            Some((false, false)) => {
                gettext("The driver of this device gives no times, so it is of no use here.")
            }
        };
        let problem = self.problem.borrow();
        let text = if problem.is_empty() { &text } else { &*problem };
        self.about.set_label(text);
        self.record
            .set_sensitive(free && device.is_some_and(|device| device.receives));
        for button in self.senders.borrow().iter() {
            button.set_sensitive(free && device.is_some_and(|device| device.sends));
        }
    }

    fn say(&self, text: &str) {
        self.state.set_label(text);
        self.state.set_visible(!text.is_empty());
    }

    async fn record(self: &Rc<Self>) {
        let Some(page) = self.page.upgrade() else {
            return;
        };
        let title = gettext("Record a button");
        let about = gettext(
            "A name for the button. Then aim the remote control at the receiver and press it only \
             for a moment.",
        );
        let Some(name) = ask_text(&self.record, &title, &about, &gettext("Record")).await else {
            return;
        };
        if !is_name(&name) {
            self.say(&gettext("A code cannot have this name."));
            return;
        }
        if path_of(&name).exists() {
            self.say(&gettext("There is another code with this name."));
            return;
        }
        self.busy.set(true);
        self.allow();
        self.say(&fill(
            &gettext("Press the button now. Waiting up to {n} s…"),
            &[("n", &SECONDS.to_string())],
        ));
        let code = async {
            page.lease().take().await?;
            let bus = page.lease().bus().to_owned();
            let daemon = page.lease().daemon();
            daemon
                .call(|client| async move { client.ir_record(&bus, SECONDS).await })
                .await
        };
        let code = code.await;
        self.busy.set(false);
        self.say("");
        if code
            .as_ref()
            .is_err_and(|error| error.code == ErrorCode::NoResponse)
        {
            self.say(&gettext(
                "No code was seen. Aim the remote control at the receiver from a few centimetres \
                 and try again.",
            ));
        } else if let Some(code) = page.report(code) {
            self.say(&match save(&name, &code) {
                Ok(()) => format!("{name}: {}", describe(&code)),
                Err(error) => fill(
                    &gettext("The code was not saved, but the session has it: {error}"),
                    &[("error", &error)],
                ),
            });
        }
        self.show();
    }

    async fn send(&self, name: &str) {
        let Some(page) = self.page.upgrade() else {
            return;
        };
        let code = match read(name) {
            Ok(code) => code,
            Err(error) => {
                self.say(&fill(
                    &gettext("It has errors: {error}"),
                    &[("error", &error)],
                ));
                return;
            }
        };
        self.busy.set(true);
        self.allow();
        self.say("");
        let sent = async {
            page.lease().take().await?;
            let bus = page.lease().bus().to_owned();
            let daemon = page.lease().daemon();
            daemon
                .call(|client| async move { client.ir_send(&bus, &code).await })
                .await
        };
        let sent = sent.await;
        self.busy.set(false);
        if page.report(sent).is_some() {
            self.say(&fill(
                &gettext("{name} was sent once. Look whether the device obeyed."),
                &[("name", name)],
            ));
        }
        self.allow();
    }

    /// Lists the files, whoever made them.
    fn show(self: &Rc<Self>) {
        self.rows.remove_all();
        self.senders.borrow_mut().clear();
        // It does not exist until the first one is saved.
        let files = fs::read_dir(directory()).into_iter().flatten().flatten();
        let names = files.filter_map(|file| {
            let name = file.file_name().into_string().ok()?;
            Some(name.strip_suffix(".ir")?.to_owned())
        });
        let mut names: Vec<_> = names.collect();
        names.sort_unstable();
        for name in &names {
            self.rows.append(&self.row(name));
        }
        self.rows.set_visible(!names.is_empty());
        self.nothing.set_visible(names.is_empty());
        self.allow();
    }

    fn row(self: &Rc<Self>, name: &str) -> adw::ActionRow {
        let code = read(name);
        let about = match &code {
            Ok(code) => describe(code),
            Err(error) => fill(&gettext("It has errors: {error}"), &[("error", error)]),
        };
        let row = adw::ActionRow::builder()
            .use_markup(false)
            .title(name)
            .subtitle(about)
            .build();
        if code.is_ok_and(|code| code.complete) {
            let send = gtk::Button::builder()
                .label(gettext("Send"))
                .valign(gtk::Align::Center)
                .build();
            row.add_prefix(&gtk::Image::from_icon_name("document-edit-symbolic"));
            row.add_suffix(&send);
            let name = name.to_owned();
            when_pressed(&send, self, async move |view| view.send(&name).await);
            self.senders.borrow_mut().push(send);
        }
        let delete = gtk::Button::builder()
            .icon_name("user-trash-symbolic")
            .tooltip_text(fill(&gettext("Delete {name}…"), &[("name", name)]))
            .valign(gtk::Align::Center)
            .css_classes(["flat"])
            .build();
        row.add_suffix(&delete);
        let name = name.to_owned();
        when_pressed(&delete, self, async move |view| {
            let title = gettext("Delete this code?");
            let text = gettext("The session where it was recorded still has it.");
            if ask(&view.rows, &title, &text, &gettext("Delete")).await
                && fs::remove_file(path_of(&name)).is_ok()
            {
                view.show();
            }
        });
        row
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_says_how_long_it_is_or_why_it_is_no_use() {
        let code = IrCode {
            times_us: vec![9000, 4500, 560],
            carrier_hz: 0,
            complete: true,
            reason: String::new(),
        };
        assert_eq!(describe(&code), "2 pulses, 14.1 ms");
        let cut = IrCode {
            complete: false,
            reason: "it was cut".into(),
            ..code
        };
        assert!(describe(&cut).contains("cannot be sent: it was cut"));
    }
}
