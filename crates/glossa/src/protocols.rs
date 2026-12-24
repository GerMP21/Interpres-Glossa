// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: GPL-3.0-or-later

//! From what the user wants to connect to, to the buses that can do it.

use std::{cell::RefCell, rc::Rc};

use adw::{prelude::*, subclass::prelude::*};
use gtk::glib;
use interpres_client::{FlagState, FlagStatus};

use crate::{
    daemon::{Daemon, State},
    devices::{Open, bus_row},
    text::{Protocol, fill, gettext, ngettext},
};

/// A row for each protocol, with the rows inside it that depend on the equipment.
struct Entry {
    protocol: Protocol,
    row: adw::ExpanderRow,
    inside: Vec<adw::ActionRow>,
}

/// What the rows depend on: the buses with their protocols, and the flags.
type Shown = (Vec<(String, String)>, Vec<FlagStatus>);

mod imp {
    use super::*;

    #[derive(Default, gtk::CompositeTemplate)]
    #[template(resource = "/eco/interpres/Glossa/protocols.ui")]
    pub struct Protocols {
        #[template_child]
        pub list: TemplateChild<adw::PreferencesGroup>,
        pub(super) entries: RefCell<Vec<Entry>>,
        pub(super) shown: RefCell<Option<Shown>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Protocols {
        const NAME: &'static str = "GlossaProtocols";
        type Type = super::Protocols;
        type ParentType = adw::NavigationPage;

        fn class_init(class: &mut Self::Class) {
            class.bind_template();
        }

        fn instance_init(object: &glib::subclass::InitializingObject<Self>) {
            object.init_template();
        }
    }

    impl ObjectImpl for Protocols {}
    impl WidgetImpl for Protocols {}
    impl NavigationPageImpl for Protocols {}
}

glib::wrapper! {
    pub struct Protocols(ObjectSubclass<imp::Protocols>)
        @extends adw::NavigationPage, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Protocols {
    #[must_use]
    pub fn new(daemon: &Daemon, open: &Open) -> Self {
        let page: Self = glib::Object::new();
        for protocol in Protocol::ALL {
            let row = adw::ExpanderRow::builder()
                .use_markup(false)
                .title(protocol.name())
                .build();
            row.add_prefix(&gtk::Image::from_icon_name(protocol.icon()));
            page.imp().list.add(&row);
            page.imp().entries.borrow_mut().push(Entry {
                protocol,
                row,
                inside: Vec::new(),
            });
        }
        let open = Rc::clone(open);
        daemon.follow(&page, move |page, state| page.update(state, &open));
        page
    }

    fn update(&self, state: &State, open: &Open) {
        let own = self.imp();
        own.list.set_sensitive(state.equipment().is_some());
        let shown = state.equipment().map(|equipment| {
            let buses = equipment.bridges.iter().flat_map(|bridge| &bridge.buses);
            (
                buses.map(|b| (b.id.clone(), b.protocol.clone())).collect(),
                equipment.capabilities.flags.clone(),
            )
        });
        // An open row must not close because another program took a bus.
        if shown.is_none() && own.shown.borrow().is_some() || *own.shown.borrow() == shown {
            return;
        }
        for entry in own.entries.borrow_mut().iter_mut() {
            let (buses, flags) = shown.clone().unwrap_or_default();
            entry.update(&buses, &flags, open);
        }
        own.shown.replace(shown);
    }
}

impl Entry {
    fn update(&mut self, buses: &[(String, String)], flags: &[FlagStatus], open: &Open) {
        for row in self.inside.drain(..) {
            self.row.remove(&row);
        }
        let protocol = self.protocol;
        let flag = flags.iter().find(|flag| flag.name == protocol.flag());
        let buses: Vec<_> = buses
            .iter()
            .filter(|(_, name)| Some(name.as_str()) == protocol.bus())
            .collect();
        let explain = |text: &str| {
            adw::ActionRow::builder()
                .use_markup(false)
                .title(text)
                .build()
        };
        let state = match flag.map(|flag| flag.state) {
            _ if protocol == Protocol::Spi => {
                self.inside.push(explain(&protocol.bridges()));
                gettext("Not available yet")
            }
            Some(FlagState::On) if buses.is_empty() => {
                self.inside.push(explain(&protocol.bridges()));
                gettext("Needs a bridge")
            }
            Some(FlagState::On) => {
                for (bus, _) in &buses {
                    self.inside.push(bus_row(bus, protocol, bus, open));
                }
                ngettext("{n} bus", "{n} buses", buses.len())
            }
            Some(FlagState::NotCompiled) | None => {
                self.inside.push(explain(&gettext(
                    "This build of Interpres does not include it.",
                )));
                gettext("Not included")
            }
            Some(FlagState::Off) => {
                let text = gettext(
                    "It is off in the configuration, so nothing is wrong with the connection. The \
                     administrator can turn on {flag} in /etc/interpres/flags.toml and restart \
                     the service.",
                );
                let text = fill(&text, &[("flag", protocol.flag())]);
                self.inside.push(explain(&text));
                gettext("Off")
            }
        };
        for row in &self.inside {
            self.row.add_row(row);
        }
        let subtitle = format!("{}\n{state}", protocol.purpose());
        self.row.set_subtitle(&subtitle);
    }
}
