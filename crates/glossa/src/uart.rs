// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: GPL-3.0-or-later

//! Serial terminal: listening, finding the speed, and sending only what was shown.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
};

use adw::prelude::*;
use gtk::glib;
use interpres_client::{ApiError, StreamRecord, UartCandidate, UartDetection, UartSettings};

use crate::{
    bus_page::BusPage,
    console,
    daemon::State,
    log::{Marks, Reception, hex},
    port::{FORMATS, PortForm},
    terminal::{Decoder, Terminal},
    text::{fill, gettext},
    widgets::{
        action_button, announce_changes, check_button, column, has_large_text, line_direction,
        name_field, note, scrolled, when_pressed,
    },
};

const USUAL_BAUD: u32 = 115_200;
/// Longest search for the speed.
const SEARCH_SECONDS: u32 = 20;

/// Keys that the keyboard of a phone does not have, with what they send.
const KEYS: [(&str, &[u8]); 7] = [
    ("Ctrl-C", b"\x03"),
    ("Tab", b"\t"),
    ("Esc", b"\x1b"),
    ("↑", b"\x1b[A"),
    ("↓", b"\x1b[B"),
    ("←", b"\x1b[D"),
    ("→", b"\x1b[C"),
];

/// What can follow a text.
const ENDINGS: [(&str, &[u8]); 4] = [("CR", b"\r"), ("LF", b"\n"), ("CR LF", b"\r\n"), ("—", b"")];

struct View {
    page: glib::WeakRef<BusPage>,
    screens: gtk::Stack,
    port: Rc<PortForm>,
    start: gtk::Button,
    detect: gtk::Button,
    found: adw::PreferencesGroup,
    candidates: RefCell<Vec<adw::ActionRow>>,
    result: gtk::Label,
    status: gtk::Label,
    terminal: Rc<Terminal>,
    reception: RefCell<Option<Reception>>,
    enable: gtk::Button,
    input: gtk::Box,
    entry: gtk::Entry,
    ending: gtk::DropDown,
    as_bytes: gtk::CheckButton,
    preview: gtk::Label,
    send: gtk::Button,
    /// Whether something is being sent, which is never done twice at once.
    sending: Cell<bool>,
}

/// Fills the page of a bus.
#[must_use]
pub fn view(page: &BusPage) -> gtk::Widget {
    let view = Rc::new(View {
        page: page.downgrade(),
        screens: gtk::Stack::new(),
        port: PortForm::new(USUAL_BAUD, FORMATS),
        start: action_button("media-playback-start-symbolic", &gettext("Listen")),
        detect: action_button("system-search-symbolic", &gettext("Find the speed")),
        found: adw::PreferencesGroup::builder()
            .title(gettext("Possible speeds"))
            .description(gettext(
                "They are proposals. Choose one, and check that what arrives makes sense.",
            ))
            .visible(false)
            .build(),
        candidates: RefCell::default(),
        result: note(""),
        status: gtk::Label::builder()
            .hexpand(true)
            .xalign(0.0)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .css_classes(["caption"])
            .build(),
        terminal: Terminal::new(),
        reception: RefCell::default(),
        enable: action_button("document-edit-symbolic", &gettext("Enable sending…")),
        input: gtk::Box::new(gtk::Orientation::Vertical, 6),
        entry: gtk::Entry::builder()
            .hexpand(true)
            .placeholder_text(gettext("Text to send"))
            .input_hints(gtk::InputHints::NO_SPELLCHECK | gtk::InputHints::NO_EMOJI)
            .css_classes(["monospace"])
            .build(),
        ending: gtk::DropDown::from_strings(&ENDINGS.map(|(name, _)| name)),
        as_bytes: check_button(&gettext("Bytes")),
        preview: gtk::Label::builder()
            .wrap(true)
            .wrap_mode(gtk::pango::WrapMode::WordChar)
            .xalign(0.0)
            .lines(3)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .css_classes(["monospace", "caption"])
            .build(),
        send: gtk::Button::builder()
            .label(gettext("Send"))
            .css_classes(["destructive-action"])
            .build(),
        sending: Cell::default(),
    });
    view.screens.add_named(&view.settings(), Some("settings"));
    view.screens.add_named(&view.monitor(), Some("monitor"));
    view.port.add_to(page);
    view.connect();
    let weak = Rc::downgrade(&view);
    page.lease().daemon().follow(page, move |page, state| {
        if let Some(view) = weak.upgrade() {
            view.follow(page, state);
        }
    });
    let screens = view.screens.clone();
    page.keep(view);
    screens.upcast()
}

impl View {
    /// What to choose before listening.
    fn settings(&self) -> gtk::Widget {
        let content = column();
        content.append(&note(&gettext(
            "An RS-232 line destroys a 3.3 V or 5 V adapter, and Glossa cannot see which one it \
             is. Measure the idle line against GND first: a negative voltage means RS-232.",
        )));
        self.start.add_css_class("suggested-action");
        content.append(&self.start);
        content.append(&self.detect);
        content.append(&note(&gettext(
            "Listening and finding the speed send nothing. To find it, the device must be \
             sending: if it only does so when it starts, restart it meanwhile.",
        )));
        content.append(&self.result);
        announce_changes(&self.result);
        content.append(&self.found);
        scrolled(&content).upcast()
    }

    /// What arrives, and what can be sent.
    fn monitor(self: &Rc<Self>) -> gtk::Widget {
        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        let bar = padded(line_direction());
        let state = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let stop = gtk::Button::builder()
            .icon_name("media-playback-stop-symbolic")
            .tooltip_text(gettext("Stop listening"))
            .build();
        when_pressed(&stop, self, async |view| view.stop().await);
        state.append(&stop);
        state.append(&self.status);
        bar.append(&state);
        announce_changes(&self.status);
        let choice = gtk::Box::builder().css_classes(["linked"]).build();
        let text = gtk::ToggleButton::with_label(&gettext("Text"));
        let hexadecimal = gtk::ToggleButton::with_label(&gettext("Hexadecimal"));
        hexadecimal.set_group(Some(&text));
        text.set_active(true);
        choice.append(&text);
        choice.append(&hexadecimal);
        bar.append(&choice);
        let terminal = Rc::downgrade(&self.terminal);
        hexadecimal.connect_toggled(move |button| {
            if let Some(terminal) = terminal.upgrade() {
                terminal.show_hex(button.is_active());
            }
        });
        let times = gtk::ToggleButton::builder()
            .icon_name("preferences-system-time-symbolic")
            .tooltip_text(gettext("Show when each line started to arrive"))
            .build();
        let terminal = Rc::downgrade(&self.terminal);
        times.connect_toggled(move |button| {
            if let Some(terminal) = terminal.upgrade() {
                terminal.show_times(button.is_active());
            }
        });
        bar.append(&times);
        root.append(&bar);
        root.append(&self.terminal.root);

        let bottom = padded(gtk::Orientation::Vertical);
        bottom.append(&self.enable);
        self.input.set_visible(false);
        self.input.append(&self.preview);
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        name_field(&self.entry, &gettext("Text to send"));
        row.append(&self.entry);
        row.append(&self.send);
        self.input.append(&row);
        let options = gtk::Box::new(line_direction(), 6);
        let label = gtk::Label::new(Some(&gettext("Line ending")));
        self.ending
            .set_tooltip_text(Some(&gettext("What is sent after the text")));
        options.append(&label);
        options.append(&self.ending);
        options.append(&self.as_bytes);
        self.input.append(&options);
        self.input.append(&self.keys());
        bottom.append(&self.input);
        root.append(&bottom);
        root.upcast()
    }

    fn keys(self: &Rc<Self>) -> gtk::FlowBox {
        let per_line = if has_large_text() { 4 } else { 7 };
        let keys = gtk::FlowBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .min_children_per_line(per_line)
            .max_children_per_line(per_line)
            .css_classes(["addresses"])
            .build();
        for (name, bytes) in KEYS {
            let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
            content.append(&gtk::Label::new(Some(name)));
            let sent = gtk::Label::builder()
                .label(hex(bytes))
                .css_classes(["key-bytes"])
                .build();
            content.append(&sent);
            let key = gtk::Button::builder()
                .child(&content)
                .focus_on_click(false)
                .css_classes(["terminal-key"])
                .build();
            when_pressed(&key, self, async |view| {
                view.transmit(bytes.to_vec()).await;
            });
            let child = gtk::FlowBoxChild::builder()
                .child(&key)
                .focusable(false)
                .build();
            keys.append(&child);
        }
        keys
    }

    fn connect(self: &Rc<Self>) {
        when_pressed(&self.start, self, async |view| view.listen().await);
        when_pressed(&self.detect, self, async |view| view.search().await);
        when_pressed(&self.enable, self, async |view| {
            let Some(page) = view.page.upgrade() else {
                return;
            };
            if page.report(page.ensure_voltage().await) == Some(true) {
                view.set_input(true);
                view.entry.grab_focus();
            }
        });
        let weak = Rc::downgrade(self);
        let update = move || {
            if let Some(view) = weak.upgrade() {
                view.show_preview();
            }
        };
        self.entry.connect_changed({
            let update = update.clone();
            move |_| update()
        });
        self.ending.connect_selected_notify({
            let update = update.clone();
            move |_| update()
        });
        self.as_bytes.connect_toggled({
            let update = update.clone();
            move |_| update()
        });
        update();
        let weak = Rc::downgrade(self);
        let send = move || {
            if let Some(view) = weak.upgrade() {
                glib::spawn_future_local(async move { view.send_entry().await });
            }
        };
        self.entry.connect_activate({
            let send = send.clone();
            move |_| send()
        });
        self.send.connect_clicked(move |_| send());
    }

    fn follow(&self, page: &BusPage, _: &State) {
        if !page.is_ready() {
            // The declared level was about what was connected.
            self.set_input(false);
        }
        self.enable.set_sensitive(page.is_ready());
        self.start.set_sensitive(page.is_ready());
        self.detect.set_sensitive(page.is_ready());
    }

    fn set_input(&self, active: bool) {
        self.input.set_visible(active);
        self.enable.set_visible(!active);
    }

    async fn listen(self: &Rc<Self>) {
        let (Some(page), Some(settings)) = (self.page.upgrade(), self.port.settings()) else {
            return;
        };
        let opened = open(&page, settings).await;
        let Some((port, stream)) = page.report(opened) else {
            return;
        };
        self.terminal.clear();
        let inbox = self.terminal.inbox();
        if !port.errors_available {
            inbox.note(gettext(
                "This bridge does not report reception errors, so there may be some.",
            ));
        }
        let ended = Arc::new(AtomicBool::new(false));
        let mut sink = Marks::default().into_sink(inbox);
        let mark = Arc::clone(&ended);
        let reception = Reception::start(page.lease().daemon(), stream, move |record| {
            let end = matches!(record, StreamRecord::End { .. });
            sink(record);
            mark.fetch_or(end, Relaxed);
        });
        self.reception.replace(Some(reception));
        let status = format!("{} {}", port.baud, settings.format());
        self.status.set_label(&status);
        self.set_input(false);
        self.screens.set_visible_child_name("monitor");
        page.lock_settings(Some(&gettext("Stop listening to change these settings.")));
        self.watch_end(ended);
    }

    /// Nothing can be sent through a port that closed.
    fn watch_end(self: &Rc<Self>, ended: Arc<AtomicBool>) {
        let weak = Rc::downgrade(self);
        glib::timeout_add_local(std::time::Duration::from_millis(200), move || {
            let Some(view) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            if ended.load(Relaxed) {
                view.set_input(false);
                view.enable.set_visible(false);
                view.status.set_label(&gettext("Reception ended"));
                if let Some(page) = view.page.upgrade() {
                    page.lock_settings(None);
                }
                return glib::ControlFlow::Break;
            }
            // Another reception has its own mark.
            if Arc::strong_count(&ended) == 1 {
                return glib::ControlFlow::Break;
            }
            glib::ControlFlow::Continue
        });
    }

    async fn stop(&self) {
        self.reception.take();
        self.screens.set_visible_child_name("settings");
        if let Some(page) = self.page.upgrade() {
            page.lock_settings(None);
            let _ = page.release().await;
        }
    }

    /// Looks for the speed, and proposes without choosing.
    async fn search(self: &Rc<Self>) {
        let Some(page) = self.page.upgrade() else {
            return;
        };
        self.show_candidates(&[]);
        self.start.set_sensitive(false);
        self.say(&fill(
            &gettext("Listening at the usual speeds. It can take {n} seconds…"),
            &[("n", &SEARCH_SECONDS.to_string())],
        ));
        page.lock_settings(Some(&gettext("Glossa is looking for the speed.")));
        let found = detect(&page).await;
        page.lock_settings(None);
        self.start.set_sensitive(page.is_ready());
        self.say("");
        if let Some(found) = page.report(found) {
            self.say(&conclusion(&found));
            self.show_candidates(&found.candidates);
        }
    }

    fn say(&self, text: &str) {
        self.result.set_label(text);
        self.result.set_visible(!text.is_empty());
    }

    fn show_candidates(self: &Rc<Self>, candidates: &[UartCandidate]) {
        let mut rows = self.candidates.borrow_mut();
        rows.drain(..).for_each(|row| self.found.remove(&row));
        self.found.set_visible(!candidates.is_empty());
        for candidate in candidates {
            let title = format!("{} {}", candidate.baud, candidate.format);
            let row = adw::ActionRow::builder()
                .use_markup(false)
                .title(&title)
                .subtitle(describe(candidate))
                .build();
            let choose = gtk::Button::builder()
                .label(gettext("Use"))
                .valign(gtk::Align::Center)
                .build();
            let (weak, baud) = (Rc::downgrade(self), candidate.baud);
            let format = candidate.format.clone();
            choose.connect_clicked(move |_| {
                if let Some(view) = weak.upgrade() {
                    view.port.set(baud, &format);
                    view.start.grab_focus();
                }
            });
            row.add_suffix(&choose);
            self.found.add(&row);
            rows.push(row);
        }
    }

    /// The exact bytes that would be sent.
    fn bytes(&self) -> Option<Vec<u8>> {
        let text = self.entry.text();
        if self.as_bytes.is_active() {
            let digits: String = text.split_whitespace().collect();
            return console::bytes(&digits);
        }
        let ending = ENDINGS.get(self.ending.selected() as usize)?.1;
        let bytes = [text.as_bytes(), ending].concat();
        Some(bytes).filter(|bytes| !bytes.is_empty())
    }

    fn show_preview(&self) {
        let as_bytes = self.as_bytes.is_active();
        self.ending.set_sensitive(!as_bytes);
        let bytes = self.bytes();
        self.send
            .set_sensitive(bytes.is_some() && !self.sending.get());
        self.preview.set_label(&match bytes {
            Some(bytes) => fill(&gettext("Will send: {bytes}"), &[("bytes", &hex(&bytes))]),
            None if as_bytes => {
                gettext("Bytes are pairs of hexadecimal digits, such as 27 or 01 FF.")
            }
            None => gettext("Nothing to send."),
        });
    }

    async fn send_entry(&self) {
        let Some(bytes) = self.bytes() else { return };
        if self.transmit(bytes).await {
            self.entry.set_text("");
        }
    }

    /// Returns whether it was sent. A failure is never tried again.
    async fn transmit(&self, bytes: Vec<u8>) -> bool {
        let Some(page) = self.page.upgrade().filter(|_| !self.sending.get()) else {
            return false;
        };
        self.sending.set(true);
        self.show_preview();
        let bus = page.lease().bus().to_owned();
        let daemon = page.lease().daemon();
        let sent = daemon.call(|client| async move { client.uart_send(&bus, &bytes).await });
        let sent = page.report(sent.await).is_some();
        self.sending.set(false);
        self.show_preview();
        sent
    }
}

fn padded(orientation: gtk::Orientation) -> gtk::Box {
    gtk::Box::builder()
        .orientation(orientation)
        .spacing(6)
        .margin_top(6)
        .margin_bottom(6)
        .margin_start(12)
        .margin_end(12)
        .build()
}

async fn open(
    page: &BusPage,
    settings: UartSettings,
) -> Result<(interpres_client::UartPort, interpres_client::LiveStream), ApiError> {
    let lease = page.lease();
    lease.take().await?;
    let bus = lease.bus().to_owned();
    let open = |client: interpres_client::Client| async move {
        client.uart_monitor(&bus, &settings).await
    };
    lease.daemon().call(open).await
}

async fn detect(page: &BusPage) -> Result<UartDetection, ApiError> {
    let lease = page.lease();
    lease.take().await?;
    let bus = lease.bus().to_owned();
    let detect = |client: interpres_client::Client| async move {
        client.uart_detect(&bus, &[], SEARCH_SECONDS).await
    };
    lease.daemon().call(detect).await
}

/// What a search means.
fn conclusion(found: &UartDetection) -> String {
    let mut text = if found.candidates.is_empty() {
        gettext(
            "Nothing arrived at any speed. Check that the device is sending, its TX and GND, and \
             search again.",
        )
    } else if found.baud == 0 {
        gettext("The evidence is not enough to prefer one speed.")
    } else {
        fill(
            &gettext("The most likely speed is {baud}."),
            &[("baud", &found.baud.to_string())],
        )
    };
    if !found.refused.is_empty() {
        let refused: Vec<_> = found.refused.iter().map(u32::to_string).collect();
        text.push('\n');
        text += &fill(
            &gettext("The bridge does not accept these speeds: {speeds}"),
            &[("speeds", &refused.join(", "))],
        );
    }
    text
}

/// What arrived at a speed, and why it is likely or not.
fn describe(candidate: &UartCandidate) -> String {
    let mut decoder = Decoder::default();
    let sample = &candidate.sample[..candidate.sample.len().min(48)];
    let pieces = decoder.add(sample);
    let text: String = pieces.into_iter().map(|piece| piece.0).collect();
    let text = (text + &decoder.unfinished()).replace('\n', " ⏎ ");
    format!("{text}\n{}", candidate.evidence.join(". "))
}
