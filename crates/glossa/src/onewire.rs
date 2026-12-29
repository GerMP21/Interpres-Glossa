// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! 1-Wire: which devices there are, and the last temperature of each thermometer.

use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    rc::Rc,
};

use adw::prelude::*;
use gtk::glib;
use interpres_client::{ApiError, OneWireDevice, OneWireStatus, OneWireTemperature};
use interpres_common::onewire::celsius;

use crate::{
    bus_page::BusPage,
    daemon::State,
    text::{fill, gettext},
    widgets::{action_button, announce_changes, column, note, scrolled, when_pressed},
};

/// A device and what is known about it.
struct Known {
    device: OneWireDevice,
    /// The last good measurement, and when it was.
    last: Option<(OneWireTemperature, String)>,
    /// Why the last attempt, which is newer, gave nothing.
    failure: Option<String>,
}

struct View {
    page: glib::WeakRef<BusPage>,
    about: gtk::Label,
    search: gtk::Button,
    state: gtk::Label,
    rows: gtk::ListBox,
    known: RefCell<BTreeMap<String, Known>>,
    status: RefCell<Option<OneWireStatus>>,
    /// A search or a measurement that has not finished.
    busy: Cell<bool>,
    buttons: RefCell<Vec<gtk::Button>>,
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
        search: action_button("system-search-symbolic", &gettext("Look for devices")),
        state: note(""),
        rows: gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .css_classes(["boxed-list"])
            .visible(false)
            .build(),
        known: RefCell::default(),
        status: RefCell::default(),
        busy: Cell::default(),
        buttons: RefCell::default(),
        generation: Cell::default(),
    });
    view.about.remove_css_class("caption");
    // It can have a command to copy.
    view.about.set_selectable(true);
    view.about.set_can_focus(false);
    announce_changes(&view.state);
    let warning = note(&gettext(
        "In 1-Wire even reading sends commands to the bus, so Glossa asks for permission. If \
         something fails, it is not tried again. Connect the supply wire of each device, and a \
         resistor of 4.7 kΩ between the line and 3.3 V.",
    ));
    for widget in [
        view.about.upcast_ref::<gtk::Widget>(),
        view.search.upcast_ref(),
        view.state.upcast_ref(),
        view.rows.upcast_ref(),
        warning.upcast_ref(),
    ] {
        content.append(widget);
    }
    when_pressed(&view.search, &view, async |view| view.look().await);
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

fn now() -> String {
    let now = glib::DateTime::now_local().and_then(|now| now.format("%H:%M:%S"));
    now.map(Into::into).unwrap_or_default()
}

/// The temperature of a row, and everything needed to judge it.
fn describe(known: &Known) -> (String, String) {
    let device = &known.device;
    let mut details = vec![if !device.valid {
        gettext("⚠ Its number arrived damaged. Look for devices again.")
    } else if device.model.is_empty() {
        fill(
            &gettext("Family {family}, which Interpres does not read"),
            &[("family", &format!("{:02x}", device.family))],
        )
    } else {
        device.model.clone()
    }];
    let mut title = device.number.clone();
    if let Some((temperature, time)) = &known.last {
        title = celsius(temperature.celsius, temperature.resolution_bits);
        details[0] = format!("{} · {}", device.model, device.number);
        details.push(fill(
            &gettext("Measured at {time}, with {bits} bits"),
            &[
                ("time", time),
                ("bits", &temperature.resolution_bits.to_string()),
            ],
        ));
        if temperature.may_be_initial {
            details.push(gettext(
                "⚠ It may not be the temperature: a thermometer also has 85 °C when it did not \
                 measure, for example because it lost its supply.",
            ));
        }
    }
    details.extend(known.failure.clone());
    (title, details.join("\n"))
}

impl View {
    fn follow(self: &Rc<Self>, page: &BusPage, state: &State) {
        let generation = state.equipment().map(|e| e.generation);
        let generation = generation.filter(|_| page.is_ready());
        if self.generation.replace(generation) != generation {
            self.status.replace(None);
            if generation.is_some() {
                let view = Rc::clone(self);
                glib::spawn_future_local(async move { view.ask_status().await });
            }
        }
        self.allow();
    }

    async fn ask_status(&self) {
        let Some(page) = self.page.upgrade() else {
            return;
        };
        let status = async {
            page.lease().take().await?;
            let bus = page.lease().bus().to_owned();
            let daemon = page.lease().daemon();
            daemon
                .call(|client| async move { client.onewire_describe(&bus).await })
                .await
        };
        if let Some(status) = page.report(status.await) {
            self.status.replace(Some(status));
        }
        self.allow();
    }

    /// Offers only what the bus can do now, and says why not.
    fn allow(&self) {
        let status = self.status.borrow();
        let text = match &*status {
            None => String::new(),
            Some(status) if !status.on => fill(
                &gettext(
                    "1-Wire is off in this board. The administrator of the computer can turn it \
                     on until the board is disconnected, and then its pin stops being GPIO:\n\
                     {command}\nClose this page and open it again after that.",
                ),
                &[("command", &format!("echo 1 | sudo tee {}", status.switch))],
            ),
            Some(status) if !status.problem.is_empty() => {
                gettext("The kernel of this computer does not let programs use 1-Wire.")
            }
            Some(_) => String::new(),
        };
        let usable = status.is_some() && text.is_empty();
        self.about.set_label(&text);
        self.about.set_visible(!text.is_empty());
        self.search.set_sensitive(usable && !self.busy.get());
        for button in self.buttons.borrow().iter() {
            button.set_sensitive(usable && !self.busy.get());
        }
    }

    fn say(&self, text: &str) {
        self.state.set_label(text);
        self.state.set_visible(!text.is_empty());
    }

    /// Runs something that sends commands, if the voltage is declared.
    async fn send<T: Send + 'static, F: Future<Output = Result<T, ApiError>> + Send + 'static>(
        &self,
        page: &BusPage,
        waiting: &str,
        action: impl FnOnce(interpres_client::Client, String) -> F + Send + 'static,
    ) -> Option<Result<T, ApiError>> {
        match page.ensure_voltage().await {
            Ok(true) => {}
            Ok(false) => return None,
            Err(error) => return Some(Err(error)),
        }
        self.busy.set(true);
        self.allow();
        self.say(waiting);
        let bus = page.lease().bus().to_owned();
        let daemon = page.lease().daemon();
        let result = daemon.call(|client| action(client, bus)).await;
        self.busy.set(false);
        self.say("");
        self.allow();
        Some(result)
    }

    async fn look(self: &Rc<Self>) {
        let Some(page) = self.page.upgrade() else {
            return;
        };
        let search = |client: interpres_client::Client, bus: String| async move {
            client.onewire_search(&bus).await
        };
        let Some(found) = self
            .send(&page, &gettext("Looking for devices…"), search)
            .await
        else {
            return;
        };
        let Some(found) = page.report(found) else {
            return;
        };
        if found.devices.is_empty() {
            self.say(&gettext(
                "No response observed. Check the resistor, the supply of the devices, and that \
                 the line is not shorted.",
            ));
        }
        let mut known = self.known.borrow_mut();
        let absent = fill(
            &gettext("⚠ It did not answer the search at {time}."),
            &[("time", &now())],
        );
        for own in known.values_mut() {
            own.failure = Some(absent.clone());
        }
        for device in found.devices {
            let entry = known.entry(device.number.clone()).or_insert_with(|| Known {
                device: device.clone(),
                last: None,
                failure: None,
            });
            entry.device = device;
            entry.failure = None;
        }
        drop(known);
        self.show();
    }

    async fn measure(self: &Rc<Self>, number: String) {
        let Some(page) = self.page.upgrade() else {
            return;
        };
        let own = number.clone();
        let measure = |client: interpres_client::Client, bus: String| async move {
            client.onewire_measure(&bus, &own).await
        };
        let Some(result) = self.send(&page, &gettext("Measuring…"), measure).await else {
            return;
        };
        let result = page.report(result);
        if let Some(known) = self.known.borrow_mut().get_mut(&number) {
            known.failure = result.is_none().then(|| {
                fill(
                    &gettext("⚠ There was no measurement at {time}."),
                    &[("time", &now())],
                )
            });
            if let Some(temperature) = result {
                known.last = Some((temperature, now()));
            }
        }
        self.show();
    }

    fn show(self: &Rc<Self>) {
        self.rows.remove_all();
        self.buttons.borrow_mut().clear();
        let known = self.known.borrow();
        for (number, own) in known.iter() {
            let (title, details) = describe(own);
            let row = adw::ActionRow::builder()
                .use_markup(false)
                .title(title)
                .subtitle(details)
                .subtitle_selectable(true)
                .build();
            if own.device.valid && !own.device.model.is_empty() {
                let measure = gtk::Button::builder()
                    .label(gettext("Measure"))
                    .tooltip_text(fill(
                        &gettext("Measure with {number}"),
                        &[("number", number)],
                    ))
                    .valign(gtk::Align::Center)
                    .build();
                row.add_suffix(&measure);
                let number = number.clone();
                when_pressed(&measure, self, async move |view| {
                    view.measure(number.clone()).await;
                });
                self.buttons.borrow_mut().push(measure);
            }
            self.rows.append(&row);
        }
        self.rows.set_visible(!known.is_empty());
        self.allow();
    }
}
