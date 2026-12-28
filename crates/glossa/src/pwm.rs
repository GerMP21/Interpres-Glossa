// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! PWM: signals that only change when they are applied, and stop with the page.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use adw::prelude::*;
use gtk::glib;
use interpres_client::{ApiError, Client, PwmChannel};
use interpres_common::pwm::{self, Wanted, time_text};

use crate::{
    bus_page::BusPage,
    daemon::State,
    text::{fill, gettext, signal},
    widgets::{CommandLine, action_button, ask, column, note, scrolled, when_pressed},
};

/// The usual signal of a servo, with its pulse in the middle.
const PERIOD: &str = "20ms";
const PULSE: &str = "1.5ms";

struct Entry {
    number: u32,
    row: adw::ExpanderRow,
    period: adw::EntryRow,
    pulse: adw::EntryRow,
    /// The part of the period that is high, which only writes the pulse.
    part: gtk::Scale,
    state: gtk::Label,
    apply: gtk::Button,
    stop: gtk::Button,
    command: CommandLine,
    /// The last thing that was applied, and what the driver answered.
    applied: Cell<Option<Wanted>>,
    /// The slider and the pulse change each other.
    linking: Cell<bool>,
}

struct View {
    page: glib::WeakRef<BusPage>,
    group: adw::PreferencesGroup,
    entries: RefCell<Vec<Rc<Entry>>>,
    channels: RefCell<Vec<PwmChannel>>,
    /// Channels that this page tried to turn on. After an error, one can still be on.
    ours: RefCell<Vec<u32>>,
    busy: Cell<bool>,
    generation: Cell<Option<u64>>,
}

/// Fills the page of a bus.
#[must_use]
pub fn view(page: &BusPage) -> gtk::Widget {
    let content = column();
    let group = adw::PreferencesGroup::builder()
        .title(gettext("Channels"))
        .description(gettext(
            "Nothing changes in the circuit until you apply it. The signals stop when you leave \
             the bus.",
        ))
        .build();
    content.append(&group);
    content.append(&note(&gettext(
        "A pin gives 3.3 V and a few milliamperes. A motor needs a driver, and a servo needs its \
         own supply, with its GND joined to the one of the board. This is for the bench: never \
         use it on a machine.",
    )));
    let view = Rc::new(View {
        page: page.downgrade(),
        group,
        entries: RefCell::default(),
        channels: RefCell::default(),
        ours: RefCell::default(),
        busy: Cell::default(),
        generation: Cell::default(),
    });
    let weak = Rc::downgrade(&view);
    page.connect_released(move |_| {
        if let Some(view) = weak.upgrade() {
            glib::spawn_future_local(async move { view.refresh().await });
        }
    });
    let weak = Rc::downgrade(&view);
    page.lease().daemon().follow(page, move |page, state| {
        if let Some(view) = weak.upgrade() {
            view.follow(page, state);
        }
    });
    page.keep(view);
    scrolled(&content).upcast()
}

impl Entry {
    fn new(number: u32) -> Self {
        let field = |title: &str, text: &str| {
            adw::EntryRow::builder()
                .title(title)
                .text(text)
                .use_markup(false)
                .build()
        };
        let part = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 100.0, 0.1);
        part.set_hexpand(true);
        part.set_margin_start(6);
        part.set_margin_end(6);
        let state = note("");
        state.remove_css_class("caption");
        let entry = Self {
            number,
            row: adw::ExpanderRow::builder().use_markup(false).build(),
            period: field(&gettext("Period, such as 20ms"), PERIOD),
            pulse: field(&gettext("Pulse, such as 1.5ms"), PULSE),
            part,
            state,
            apply: action_button("media-playback-start-symbolic", &gettext("Apply")),
            stop: action_button("media-playback-stop-symbolic", &gettext("Turn off")),
            command: CommandLine::new(),
            applied: Cell::default(),
            linking: Cell::default(),
        };
        let name = fill(
            &gettext("Pulse of channel {channel}, as a part of the period"),
            &[("channel", &number.to_string())],
        );
        entry
            .part
            .update_property(&[gtk::accessible::Property::Label(&name)]);
        for (button, name) in [
            (&entry.apply, gettext("Apply to channel {channel}")),
            (&entry.stop, gettext("Turn off channel {channel}")),
        ] {
            let name = fill(&name, &[("channel", &number.to_string())]);
            button.set_tooltip_text(Some(&name));
            button.set_hexpand(true);
        }
        let buttons = gtk::Box::builder().spacing(6).homogeneous(true).build();
        buttons.append(&entry.apply);
        buttons.append(&entry.stop);
        let rest = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(9)
            .margin_top(9)
            .margin_bottom(12)
            .margin_start(12)
            .margin_end(12)
            .build();
        rest.append(&entry.part);
        rest.append(&entry.state);
        rest.append(&buttons);
        rest.append(&entry.command.root);
        let rest = gtk::ListBoxRow::builder()
            .child(&rest)
            .activatable(false)
            .focusable(false)
            .build();
        entry.row.add_row(&entry.period);
        entry.row.add_row(&entry.pulse);
        entry.row.add_row(&rest);
        entry
    }

    /// What is written now, or nothing if it is not a signal.
    fn wanted(&self) -> Option<Wanted> {
        let time = |field: &adw::EntryRow| {
            let text: String = field.text().split_whitespace().collect();
            pwm::parse_time(&text).ok()
        };
        let wanted = Wanted {
            period_ns: time(&self.period)?,
            pulse_ns: time(&self.pulse)?,
        };
        (wanted.pulse_ns <= wanted.period_ns).then_some(wanted)
    }

    /// The slider follows the pulse that is written.
    fn follow_text(&self) {
        if let Some(wanted) = self.wanted() {
            self.linking.set(true);
            let part = wanted.pulse_ns as f64 / wanted.period_ns as f64;
            self.part.set_value(part * 100.0);
            self.linking.set(false);
        }
    }

    /// The pulse follows the slider when the user moves it.
    fn follow_slider(&self) {
        let text: String = self.period.text().split_whitespace().collect();
        if self.linking.get() {
            return;
        }
        let Ok(period) = pwm::parse_time(&text) else {
            return;
        };
        let pulse = (period as f64 * self.part.value() / 100.0).round();
        self.linking.set(true);
        self.pulse.set_text(&time_text((pulse as u64).max(1)));
        self.linking.set(false);
    }

    /// Everything that is known: what is on, and what is written but not applied.
    fn show(&self, channel: &PwmChannel, bus: &str, usable: bool) {
        let wanted = self.wanted();
        let on = |own: &PwmChannel| signal(own.period_ns, own.pulse_ns);
        let state = if channel.on {
            fill(&gettext("On: {signal}"), &[("signal", &on(channel))])
        } else {
            gettext("Off")
        };
        self.row.set_subtitle(&state);
        let changed = channel.on && wanted != self.applied.get();
        let text = match wanted {
            None => gettext(
                "Write two times with their unit, such as 20ms and 1.5ms. The pulse cannot be \
                 longer than the period.",
            ),
            Some(wanted) if changed => fill(
                &gettext("⚠ Not applied: {signal}"),
                &[("signal", &signal(wanted.period_ns, wanted.pulse_ns))],
            ),
            Some(_) if channel.on => {
                gettext("The bridge announces these values. Nobody measured them.")
            }
            Some(wanted) => signal(wanted.period_ns, wanted.pulse_ns),
        };
        self.state.set_label(&text);
        self.state.set_visible(true);
        self.apply.set_sensitive(usable && wanted.is_some());
        self.stop.set_sensitive(usable && channel.on);
        let command = wanted.map_or_else(String::new, |own| {
            format!(
                "interpres-cli pwm set {bus} {} --period {}ns --pulse {}ns --voltage 3.3",
                self.number, own.period_ns, own.pulse_ns
            )
        });
        self.command.show(&command);
    }
}

impl View {
    fn follow(self: &Rc<Self>, page: &BusPage, state: &State) {
        let generation = state.equipment().map(|e| e.generation);
        let generation = generation.filter(|_| page.is_ready());
        if self.generation.replace(generation) != generation && generation.is_some() {
            let view = Rc::clone(self);
            glib::spawn_future_local(async move { view.refresh().await });
        }
        self.show();
    }

    async fn refresh(self: &Rc<Self>) {
        let Some(page) = self.page.upgrade() else {
            return;
        };
        let channels = async {
            page.lease().take().await?;
            let bus = page.lease().bus().to_owned();
            let daemon = page.lease().daemon();
            daemon
                .call(|client| async move { client.pwm_describe(&bus).await })
                .await
        };
        // A previous error stays, because this reading does not solve it.
        let channels = match channels.await {
            Ok(channels) => channels,
            Err(error) => {
                page.report::<()>(Err(error));
                return;
            }
        };
        if self.entries.borrow().len() != channels.len() {
            self.create(&channels);
        }
        self.ours
            .borrow_mut()
            .retain(|own| channels.iter().any(|new| new.channel == *own && new.on));
        self.channels.replace(channels);
        page.set_outputs(self.ours.borrow().clone());
        self.show();
    }

    fn create(self: &Rc<Self>, channels: &[PwmChannel]) {
        let mut entries = self.entries.borrow_mut();
        for entry in entries.drain(..) {
            self.group.remove(&entry.row);
        }
        for channel in channels {
            let entry = Rc::new(Entry::new(channel.channel));
            let number = channel.channel.to_string();
            let mut title = fill(
                &gettext("Channel {channel} · {pin}"),
                &[("channel", &number), ("pin", &channel.pin)],
            );
            if let Some(other) = channel.shares_period_with.first() {
                let shared = fill(
                    &gettext("same period as channel {channel}"),
                    &[("channel", &other.to_string())],
                );
                title = format!("{title} · {shared}");
            }
            entry.row.set_title(&title);
            entry.follow_text();
            for field in [&entry.period, &entry.pulse] {
                let (view, own) = (Rc::downgrade(self), Rc::downgrade(&entry));
                field.connect_changed(move |_| {
                    if let (Some(view), Some(own)) = (view.upgrade(), own.upgrade()) {
                        if !own.linking.get() {
                            own.follow_text();
                        }
                        view.show();
                    }
                });
            }
            let own = Rc::downgrade(&entry);
            entry.part.connect_value_changed(move |_| {
                if let Some(own) = own.upgrade() {
                    own.follow_slider();
                }
            });
            let own = Rc::downgrade(&entry);
            when_pressed(&entry.apply, self, async move |view| {
                if let Some(own) = own.upgrade() {
                    view.apply(&own).await;
                }
            });
            let own = Rc::downgrade(&entry);
            when_pressed(&entry.stop, self, async move |view| {
                if let Some(own) = own.upgrade() {
                    view.turn_off(&own).await;
                }
            });
            self.group.add(&entry.row);
            entries.push(entry);
        }
    }

    fn show(&self) {
        let Some(page) = self.page.upgrade() else {
            return;
        };
        let usable = page.is_ready() && !self.busy.get();
        let channels = self.channels.borrow();
        for (entry, channel) in self.entries.borrow().iter().zip(channels.iter()) {
            entry.show(channel, page.lease().bus(), usable);
            if !page.is_ready() {
                entry.row.set_subtitle(&gettext("State unknown"));
            }
        }
    }

    /// Shows what the bridge would make, and asks for it if the user accepts it.
    async fn apply(self: &Rc<Self>, entry: &Entry) {
        let (Some(page), Some(wanted)) = (self.page.upgrade(), entry.wanted()) else {
            return;
        };
        self.busy.set(true);
        self.show();
        let done = self.set(&page, entry, wanted).await;
        self.busy.set(false);
        page.report(done);
        self.refresh().await;
    }

    async fn set(&self, page: &BusPage, entry: &Entry, wanted: Wanted) -> Result<(), ApiError> {
        if !page.ensure_voltage().await? {
            return Ok(());
        }
        let (bus, number) = (page.lease().bus().to_owned(), entry.number);
        let daemon = page.lease().daemon();
        let seen = {
            let bus = bus.clone();
            let round = move |client: Client| async move {
                let Wanted {
                    period_ns,
                    pulse_ns,
                } = wanted;
                client.pwm_round(&bus, number, period_ns, pulse_ns).await
            };
            daemon.call(round).await?
        };
        let text = fill(
            &gettext(
                "Channel {channel} will make {signal}.\n\nIt can move whatever is connected. It \
                 goes on while the computer sleeps, if the USB port keeps its power. It stops \
                 when you turn it off, leave the bus or close Glossa.",
            ),
            &[
                ("channel", &number.to_string()),
                ("signal", &signal(seen.period_ns, seen.pulse_ns)),
            ],
        );
        let title = gettext("Turn on this signal?");
        if !ask(page, &title, &text, &gettext("Turn on")).await {
            return Ok(());
        }
        // From here it may be on, even if there is an error.
        if !self.ours.borrow().contains(&number) {
            self.ours.borrow_mut().push(number);
        }
        let turn_on =
            move |client: Client| async move { pwm::turn_on(&client, &bus, wanted, seen).await };
        daemon.call(turn_on).await?;
        entry.applied.set(Some(wanted));
        Ok(())
    }

    async fn turn_off(self: &Rc<Self>, entry: &Entry) {
        let Some(page) = self.page.upgrade() else {
            return;
        };
        let (bus, number) = (page.lease().bus().to_owned(), entry.number);
        let daemon = page.lease().daemon();
        let done = daemon.call(|client| async move { client.pwm_release(&bus, number).await });
        page.report(done.await);
        self.refresh().await;
    }
}
