// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Remote access: letting another computer look at this one, and looking at another.
//! Nothing here can operate the equipment of the other computer.

mod look;

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use adw::prelude::*;
use gtk::{gdk, glib};
use interpres_client::{Client, SharingGuest, SharingPlace, SharingState};
use interpres_common::qr::Qr;

use crate::{
    daemon::{Daemon, State},
    error_view::ErrorView,
    radio::{Problem, turned_off_problem},
    sessions::in_page,
    text::{fill, gettext, ngettext},
    widgets::{action_button, announce, ask, column, note, when_pressed},
};

/// How long a code can be valid, in minutes.
const TIMES: [u32; 3] = [60, 480, 1440];

/// `EADDRINUSE` of Linux.
const IN_USE: i32 = 98;

struct Access {
    daemon: Daemon,
    navigation: adw::NavigationView,
    error: ErrorView,
    problem: Problem,
    form: gtk::Box,
    place: adw::ComboRow,
    places: RefCell<Vec<SharingPlace>>,
    time: adw::ComboRow,
    start: gtk::Button,
    active: gtk::Box,
    facts: adw::PreferencesGroup,
    address: adw::ActionRow,
    refused: adw::ActionRow,
    guests: adw::PreferencesGroup,
    rows: RefCell<Vec<adw::ActionRow>>,
    /// Only the program that asked for a code has it.
    codes: RefCell<Vec<(u32, String)>>,
    shown: RefCell<Option<SharingState>>,
    code: adw::PasswordEntryRow,
    connect: gtk::Button,
    looking: ErrorView,
    /// Whether the interfaces were asked for since the connection.
    asked: Cell<bool>,
}

/// The page of both sides.
#[must_use]
pub fn page(daemon: &Daemon) -> adw::NavigationPage {
    let times = TIMES.map(|minutes| {
        let hours = usize::try_from(minutes / 60).unwrap_or_default();
        ngettext("{n} hour", "{n} hours", hours)
    });
    let times: Vec<_> = times.iter().map(String::as_str).collect();
    let property = |title: String| crate::sessions::property(&title, "");
    let access = Rc::new(Access {
        daemon: daemon.clone(),
        navigation: adw::NavigationView::new(),
        error: glib::Object::new(),
        problem: Problem::default(),
        form: gtk::Box::new(gtk::Orientation::Vertical, 12),
        place: adw::ComboRow::builder()
            .title(gettext("Network"))
            .subtitle(gettext("Only computers of this one can connect"))
            .build(),
        places: RefCell::default(),
        time: adw::ComboRow::builder()
            .title(gettext("The code is valid for"))
            .model(&gtk::StringList::new(&times))
            .selected(1)
            .build(),
        start: action_button("network-transmit-symbolic", &gettext("Share…")),
        active: gtk::Box::new(gtk::Orientation::Vertical, 12),
        facts: adw::PreferencesGroup::new(),
        address: property(gettext("Shared at")),
        refused: property(gettext("Connections that were refused")),
        guests: adw::PreferencesGroup::builder()
            .title(gettext("Codes"))
            .description(gettext(
                "Each one is for one computer. Send it in a private message.",
            ))
            .build(),
        rows: RefCell::default(),
        codes: RefCell::default(),
        shown: RefCell::default(),
        code: adw::PasswordEntryRow::builder()
            .title(gettext("Code of the other computer"))
            .build(),
        connect: action_button("network-receive-symbolic", &gettext("Look")),
        looking: glib::Object::new(),
        asked: Cell::default(),
    });
    access.navigation.add(&access.build());
    access.connect();
    let page = adw::NavigationPage::builder()
        .title(gettext("Remote access"))
        .tag("remote")
        .child(&access.navigation)
        .build();
    let weak = Rc::downgrade(&access);
    page.connect_destroy(move |_| {
        let _ = &access;
    });
    daemon.follow(&page, move |_, state| {
        if let Some(access) = weak.upgrade() {
            access.update(state);
        }
    });
    page
}

impl Access {
    fn build(self: &Rc<Self>) -> adw::NavigationPage {
        let content = column();
        let title = |text: String, about: String| {
            adw::PreferencesGroup::builder()
                .title(text)
                .description(about)
                .build()
        };
        let share = title(
            gettext("Share this computer"),
            gettext(
                "Somebody with the code can look at what you capture: the traffic and the \
                 session. They cannot operate anything. Ask your client first.",
            ),
        );
        content.append(&share);
        self.error.set_visible(false);
        content.append(&self.error);
        content.append(&self.problem.root);
        let form = adw::PreferencesGroup::new();
        form.add(&self.place);
        form.add(&self.time);
        self.form.append(&form);
        self.start.add_css_class("suggested-action");
        self.form.append(&self.start);
        self.form.append(&note(&gettext(
            "If the other person is somewhere else, start a tunnel such as WireGuard first, and \
             choose it here.",
        )));
        content.append(&self.form);

        self.facts.add(&self.address);
        self.facts.add(&self.refused);
        self.active.append(&self.facts);
        let more = gtk::Button::builder()
            .icon_name("list-add-symbolic")
            .tooltip_text(gettext("Another code"))
            .valign(gtk::Align::Center)
            .css_classes(["flat"])
            .build();
        when_pressed(&more, self, async |access| access.invite().await);
        self.guests.set_header_suffix(Some(&more));
        self.active.append(&self.guests);
        let stop = action_button("media-playback-stop-symbolic", &gettext("Stop sharing"));
        stop.add_css_class("destructive-action");
        when_pressed(&stop, self, async |access| {
            let stop = |client: Client| async move { client.sharing_stop().await };
            access.error.report(access.daemon.call(stop).await);
        });
        self.active.append(&stop);
        self.active.set_visible(false);
        content.append(&self.active);

        let look = title(
            gettext("Look at another computer"),
            gettext("The other person shares theirs, and sends you a code."),
        );
        look.add(&self.code);
        content.append(&look);
        self.looking.set_visible(false);
        content.append(&self.looking);
        content.append(&self.connect);
        in_page(&gettext("Remote access"), &content)
    }

    fn connect(self: &Rc<Self>) {
        when_pressed(&self.start, self, async |access| access.share().await);
        when_pressed(&self.connect, self, async |access| access.look().await);
        let weak = Rc::downgrade(self);
        self.code.connect_entry_activated(move |_| {
            if let Some(access) = weak.upgrade() {
                glib::spawn_future_local(async move { access.look().await });
            }
        });
    }

    fn update(self: &Rc<Self>, state: &State) {
        let equipment = state.equipment();
        let wrong = turned_off_problem(equipment.map(|e| &**e), "net_api");
        let sharing = equipment.map(|equipment| equipment.sharing.clone());
        let active = sharing.as_ref().is_some_and(|sharing| sharing.active);
        self.form.set_visible(wrong.is_none() && !active);
        self.active.set_visible(active);
        if equipment.is_none() {
            self.asked.set(false);
        } else if wrong.is_none() && !self.asked.replace(true) {
            let access = Rc::clone(self);
            glib::spawn_future_local(async move { access.find_places().await });
        }
        self.problem.show(wrong);
        if !active {
            self.codes.borrow_mut().clear();
        }
        if let Some(sharing) = sharing.filter(|sharing| sharing.active) {
            self.show(sharing);
        } else {
            self.shown.take();
        }
    }

    async fn find_places(&self) {
        let ask = |client: Client| async move { client.sharing_places().await };
        let Some(places) = self.error.report(self.daemon.call(ask).await) else {
            return;
        };
        let names: Vec<_> = places
            .iter()
            .map(|place| {
                let name = format!("{} · {}", place.interface, place.address);
                if place.tunnel {
                    format!("{name} · {}", gettext("tunnel"))
                } else {
                    name
                }
            })
            .collect();
        let names: Vec<_> = names.iter().map(String::as_str).collect();
        self.place.set_model(Some(&gtk::StringList::new(&names)));
        self.start.set_sensitive(!places.is_empty());
        self.places.replace(places);
    }

    async fn share(self: &Rc<Self>) {
        let chosen = self.place.selected() as usize;
        let place = self.places.borrow().get(chosen).cloned();
        let Some(place) = place else {
            self.find_places().await;
            return;
        };
        let minutes = TIMES[self.time.selected() as usize % TIMES.len()];
        let start = |client: Client| async move {
            let start = async |port| {
                let interface = &place.interface;
                client.sharing_start(interface, port, minutes, "").await
            };
            match start(interpres_client::REMOTE_PORT).await {
                // Another program has the usual port. The code says which one it is.
                Err(error) if error.errno == Some(IN_USE) => start(0).await,
                started => started,
            }
        };
        let started = self.daemon.call(start).await;
        // The network may be another one now.
        self.asked.set(false);
        if let Some((state, code)) = self.error.report(started) {
            self.keep(&state, code);
        }
    }

    async fn invite(self: &Rc<Self>) {
        let minutes = TIMES[self.time.selected() as usize % TIMES.len()];
        let invite = |client: Client| async move {
            let code = client.sharing_invite(minutes).await?;
            Ok((client.sharing_state().await?, code))
        };
        if let Some((state, code)) = self.error.report(self.daemon.call(invite).await) {
            self.keep(&state, code);
        }
    }

    /// Keeps the code that was just created, which has the last number, and shows it.
    fn keep(self: &Rc<Self>, state: &SharingState, code: String) {
        let Some(number) = state.guests.iter().map(|guest| guest.number).max() else {
            return;
        };
        self.codes.borrow_mut().push((number, code.clone()));
        self.shown.take();
        self.form.set_visible(false);
        self.active.set_visible(true);
        self.show(state.clone());
        self.show_code(&code);
    }

    fn show(self: &Rc<Self>, state: SharingState) {
        if self.shown.borrow().as_ref() == Some(&state) {
            return;
        }
        let kind = if state.tunnel {
            gettext("tunnel")
        } else {
            gettext("network")
        };
        let address = format!("{} · {} {}", state.address, kind, state.interface);
        self.address.set_subtitle(&address);
        self.refused.set_subtitle(&state.refused.to_string());
        self.refused.set_visible(state.refused > 0);
        for row in self.rows.take() {
            self.guests.remove(&row);
        }
        for guest in &state.guests {
            let row = self.guest_row(guest);
            self.guests.add(&row);
            self.rows.borrow_mut().push(row);
        }
        self.shown.replace(Some(state));
    }

    fn guest_row(self: &Rc<Self>, guest: &SharingGuest) -> adw::ActionRow {
        let number = guest.number.to_string();
        let what = if guest.address.is_empty() {
            gettext("Nobody uses it")
        } else {
            fill(
                &gettext("{address} is looking since {time}"),
                &[
                    ("address", host(&guest.address)),
                    ("time", clock(&guest.since)),
                ],
            )
        };
        let until = fill(
            &gettext("Valid until {time}"),
            &[("time", clock(&guest.expires))],
        );
        let row = adw::ActionRow::builder()
            .use_markup(false)
            .title(fill(&gettext("Code {n}"), &[("n", &number)]))
            .subtitle(format!("{what}\n{until}"))
            .build();
        let codes = self.codes.borrow();
        let code = codes.iter().find(|(own, _)| *own == guest.number);
        if let Some((_, code)) = code {
            let show = gtk::Button::builder()
                .icon_name("view-reveal-symbolic")
                .tooltip_text(fill(&gettext("Show the code {n}"), &[("n", &number)]))
                .valign(gtk::Align::Center)
                .css_classes(["flat"])
                .build();
            let (weak, code) = (Rc::downgrade(self), code.clone());
            show.connect_clicked(move |_| {
                if let Some(access) = weak.upgrade() {
                    access.show_code(&code);
                }
            });
            row.add_suffix(&show);
        }
        let revoke = gtk::Button::builder()
            .icon_name("user-trash-symbolic")
            .tooltip_text(fill(&gettext("Revoke the code {n}"), &[("n", &number)]))
            .valign(gtk::Align::Center)
            .css_classes(["flat"])
            .build();
        let number = guest.number;
        when_pressed(&revoke, self, async move |access| {
            let title = gettext("Revoke this code?");
            let text = gettext("Whoever uses it stops looking now, and cannot return with it.");
            if ask(&access.active, &title, &text, &gettext("Revoke")).await {
                let revoke = |client: Client| async move { client.sharing_revoke(number).await };
                access.error.report(access.daemon.call(revoke).await);
            }
        });
        row.add_suffix(&revoke);
        row
    }

    fn show_code(&self, code: &str) {
        let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
        if let Some(picture) = qr(code) {
            content.append(&picture);
        }
        let copy = action_button("edit-copy-symbolic", &gettext("Copy the code"));
        let own = code.to_owned();
        copy.connect_clicked(move |button| {
            button.clipboard().set_text(&own);
            let priority = gtk::AccessibleAnnouncementPriority::Medium;
            announce(button, &gettext("Copied"), priority);
        });
        content.append(&copy);
        let dialog = adw::AlertDialog::builder()
            .heading(gettext("Code to look at this computer"))
            .body(gettext(
                "Whoever has it can look until it ends or you revoke it. Send it only to the \
                 person who has to look.",
            ))
            .extra_child(&content)
            .close_response("close")
            .build();
        dialog.add_response("close", &gettext("Close"));
        dialog.present(Some(&self.navigation));
    }

    async fn look(self: &Rc<Self>) {
        let text = self.code.text();
        let connected = look::connect(&self.daemon, &text).await;
        if let Some(remote) = self.looking.report(connected) {
            // It is not needed any more, and nobody else should see it.
            self.code.set_text("");
            let page = look::page(&self.daemon, remote, &self.navigation);
            self.navigation.push(&page);
        }
    }
}

/// The computer that looks. Its port says nothing.
pub(crate) fn host(address: &str) -> &str {
    address.rsplit_once(':').map_or(address, |(host, _)| host)
}

/// Hours and minutes of a time of the daemon.
fn clock(time: &str) -> &str {
    time.get(11..16).unwrap_or(time)
}

/// Always dark on light, since not every reader understands the opposite.
fn qr(code: &str) -> Option<gtk::Picture> {
    /// Pixels of each module.
    const SCALE: usize = 4;
    let code = Qr::new(code)?;
    let side = code.size() * SCALE;
    let mut pixels = Vec::with_capacity(side * side * 3);
    for row in 0..side {
        for column in 0..side {
            let dark = code.is_dark(column / SCALE, row / SCALE);
            pixels.extend([if dark { 0 } else { 255 }; 3]);
        }
    }
    let size = i32::try_from(side).ok()?;
    let texture = gdk::MemoryTexture::new(
        size,
        size,
        gdk::MemoryFormat::R8g8b8,
        &glib::Bytes::from_owned(pixels),
        side * 3,
    );
    let picture = gtk::Picture::for_paintable(&texture);
    picture.set_can_shrink(true);
    picture.set_halign(gtk::Align::Center);
    picture.set_size_request(200, 200);
    picture.set_alternative_text(Some(&gettext("The code as a QR")));
    Some(picture)
}
