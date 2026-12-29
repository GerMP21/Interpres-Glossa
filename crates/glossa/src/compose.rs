// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Something to send, always with its exact bytes in sight before it goes.

use std::{
    cell::{Cell, OnceCell},
    pin::Pin,
    rc::Rc,
};

use adw::prelude::*;
use gtk::glib;

use crate::{
    console,
    log::hex,
    text::{fill, gettext},
    widgets::{check_button, line_direction, name_field},
};

/// What can follow a text.
const ENDINGS: [(&str, &[u8]); 4] = [("CR", b"\r"), ("LF", b"\n"), ("CR LF", b"\r\n"), ("—", b"")];
/// Position of the ending that adds nothing.
pub const NO_ENDING: u32 = 3;

type Sending = Pin<Box<dyn Future<Output = bool>>>;

pub struct Composer {
    pub root: gtk::Box,
    entry: gtk::Entry,
    ending: gtk::DropDown,
    as_bytes: gtk::CheckButton,
    preview: gtk::Label,
    send: gtk::Button,
    /// Whether something is being sent, which is never done twice at once.
    sending: Cell<bool>,
    action: OnceCell<Box<dyn Fn(Vec<u8>) -> Sending>>,
    /// Other buttons that send, which wait like the main one.
    keys: OnceCell<gtk::Widget>,
}

impl Composer {
    /// With the position of the ending that is chosen at first.
    #[must_use]
    pub fn new(ending: u32) -> Rc<Self> {
        let composer = Rc::new(Self {
            root: gtk::Box::new(gtk::Orientation::Vertical, 6),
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
            action: OnceCell::new(),
            keys: OnceCell::new(),
        });
        composer.ending.set_selected(ending);
        composer.build();
        composer.connect();
        composer
    }

    /// Chooses what sends the bytes, and returns whether they were sent.
    pub fn on_send(&self, action: impl Fn(Vec<u8>) -> Sending + 'static) {
        let _ = self.action.set(Box::new(action));
    }

    /// Adds other buttons that send. They cannot be pressed meanwhile, instead of losing
    /// what was pressed.
    pub fn set_keys(&self, keys: &impl IsA<gtk::Widget>) {
        let _ = self.keys.set(keys.clone().upcast());
    }

    pub fn focus(&self) {
        self.entry.grab_focus();
    }

    fn build(&self) {
        self.root.append(&self.preview);
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        name_field(&self.entry, &gettext("Text to send"));
        row.append(&self.entry);
        row.append(&self.send);
        self.root.append(&row);
        let options = gtk::Box::new(line_direction(), 6);
        let label = gtk::Label::new(Some(&gettext("Line ending")));
        self.ending
            .set_tooltip_text(Some(&gettext("What is sent after the text")));
        options.append(&label);
        options.append(&self.ending);
        options.append(&self.as_bytes);
        self.root.append(&options);
    }

    fn connect(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        let update = move || {
            if let Some(own) = weak.upgrade() {
                own.show_preview();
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
            if let Some(own) = weak.upgrade() {
                glib::spawn_future_local(async move { own.send_entry().await });
            }
        };
        self.entry.connect_activate({
            let send = send.clone();
            move |_| send()
        });
        self.send.connect_clicked(move |_| send());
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
    pub async fn transmit(&self, bytes: Vec<u8>) -> bool {
        let Some(action) = self.action.get().filter(|_| !self.sending.get()) else {
            return false;
        };
        let root = self.root.root();
        let focused = root.as_ref().and_then(RootExt::focus);
        let focused = focused.filter(|own| self.keys.get().is_some_and(|k| own.is_ancestor(k)));
        self.set_sending(true);
        let sent = action(bytes).await;
        self.set_sending(false);
        // Who uses the keyboard can press the same key again.
        if let Some(key) = focused.filter(|_| root.is_some_and(|root| root.focus().is_none())) {
            key.grab_focus();
        }
        sent
    }

    fn set_sending(&self, sending: bool) {
        self.sending.set(sending);
        if let Some(keys) = self.keys.get() {
            keys.set_sensitive(!sending);
        }
        self.show_preview();
    }
}
