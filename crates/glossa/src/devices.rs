// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Home: the connected bridges and their buses.

use std::{cell::RefCell, collections::HashMap, rc::Rc};

use adw::{prelude::*, subclass::prelude::*};
use gtk::glib;
use interpres_client::{Bridge, Bus, BusState, FlagState};

use crate::{
    daemon::{Daemon, Equipment, State},
    error_view::ErrorView,
    text::{Protocol, fill, gettext},
};

/// Where a row leads.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Destination {
    Protocols,
    Sessions,
    Scripts,
    Settings,
    Ble,
    Wifi,
    Network,
    ModbusTcp,
    Remote,
    Bus { id: String, protocol: Protocol },
}

pub type Open = Rc<dyn Fn(Destination)>;

mod imp {
    use super::*;

    #[derive(Default, gtk::CompositeTemplate)]
    #[template(resource = "/eco/interpres/Glossa/home.ui")]
    pub struct Home {
        #[template_child]
        pub error: TemplateChild<ErrorView>,
        #[template_child]
        pub connecting: TemplateChild<adw::Spinner>,
        #[template_child]
        pub empty: TemplateChild<adw::StatusPage>,
        #[template_child]
        pub destinations: TemplateChild<adw::PreferencesGroup>,
        #[template_child]
        pub protocols: TemplateChild<adw::ActionRow>,
        #[template_child]
        pub sessions: TemplateChild<adw::ActionRow>,
        #[template_child]
        pub scripts: TemplateChild<adw::ActionRow>,
        #[template_child]
        pub ble: TemplateChild<adw::ActionRow>,
        #[template_child]
        pub wifi: TemplateChild<adw::ActionRow>,
        #[template_child]
        pub network: TemplateChild<adw::ActionRow>,
        #[template_child]
        pub modbus_tcp: TemplateChild<adw::ActionRow>,
        #[template_child]
        pub remote: TemplateChild<adw::ActionRow>,
        #[template_child]
        pub bridges: TemplateChild<gtk::Box>,
        /// The bridges that have a group now.
        pub shown: RefCell<Vec<Bridge>>,
        pub rows: RefCell<Vec<(String, adw::ActionRow)>>,
        pub warnings: RefCell<HashMap<String, adw::ActionRow>>,
        pub open: RefCell<Option<Open>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Home {
        const NAME: &'static str = "GlossaHome";
        type Type = super::Home;
        type ParentType = adw::Bin;

        fn class_init(class: &mut Self::Class) {
            ErrorView::ensure_type();
            class.bind_template();
        }

        fn instance_init(object: &glib::subclass::InitializingObject<Self>) {
            object.init_template();
        }
    }

    impl ObjectImpl for Home {}
    impl WidgetImpl for Home {}
    impl BinImpl for Home {}
}

glib::wrapper! {
    pub struct Home(ObjectSubclass<imp::Home>)
        @extends adw::Bin, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Home {
    pub fn start(&self, daemon: &Daemon, open: &Open) {
        let own = self.imp();
        own.open.replace(Some(Rc::clone(open)));
        for (row, destination) in [
            (&own.protocols, Destination::Protocols),
            (&own.sessions, Destination::Sessions),
            (&own.scripts, Destination::Scripts),
            (&own.ble, Destination::Ble),
            (&own.wifi, Destination::Wifi),
            (&own.network, Destination::Network),
            (&own.modbus_tcp, Destination::ModbusTcp),
            (&own.remote, Destination::Remote),
        ] {
            let leave = Rc::clone(open);
            row.connect_activated(move |_| leave(destination.clone()));
        }
        daemon.follow(self, Self::update);
    }

    fn update(&self, state: &State) {
        let own = self.imp();
        own.connecting
            .set_visible(matches!(state, State::Connecting));
        own.error.set_visible(false);
        let equipment = state.equipment();
        own.empty
            .set_visible(equipment.is_some_and(|e| e.bridges.is_empty()));
        own.bridges.set_sensitive(equipment.is_some());
        match state {
            State::Connecting => {}
            // The equipment stays visible but cannot be used.
            State::Unavailable(error) => own.error.show_error(error),
            State::Connected(equipment) => {
                if *own.shown.borrow() != equipment.bridges {
                    self.rebuild(&equipment.bridges);
                }
                for (bus, row) in own.rows.borrow().iter() {
                    row.set_subtitle(&bus_state(equipment, bus));
                }
                for bridge in &equipment.bridges {
                    if let Some(row) = own.warnings.borrow().get(&bridge.id) {
                        let warning = warning(equipment, bridge);
                        row.set_visible(warning.is_some());
                        row.set_title(&warning.unwrap_or_default());
                    }
                }
            }
        }
    }

    fn rebuild(&self, bridges: &[Bridge]) {
        let own = self.imp();
        while let Some(group) = own.bridges.first_child() {
            own.bridges.remove(&group);
        }
        let (mut rows, mut warnings) = (Vec::new(), HashMap::new());
        for bridge in bridges {
            let group = adw::PreferencesGroup::builder()
                .title(glib::markup_escape_text(&bridge.model))
                .description(glib::markup_escape_text(&bridge.id))
                .build();
            let warning = adw::ActionRow::builder().use_markup(false).build();
            warning.add_prefix(&gtk::Image::from_icon_name("dialog-warning-symbolic"));
            group.add(&warning);
            warnings.insert(bridge.id.clone(), warning);
            for bus in &bridge.buses {
                for protocol in Protocol::all_of_bus(&bus.protocol) {
                    let row = self.bus_row(&bus.id, protocol);
                    row.set_title(&title(bridge, bus, protocol));
                    group.add(&row);
                    rows.push((bus.id.clone(), row));
                }
            }
            group.add(&details(bridge));
            own.bridges.append(&group);
        }
        own.rows.replace(rows);
        own.warnings.replace(warnings);
        own.shown.replace(bridges.to_vec());
    }

    fn bus_row(&self, bus: &str, protocol: Protocol) -> adw::ActionRow {
        let open = self.imp().open.borrow().clone().expect("it has started");
        bus_row(bus, protocol, &protocol.name(), &open)
    }
}

/// The name of a bus, which says which one it is if the bridge has several like it.
fn title(bridge: &Bridge, bus: &Bus, protocol: Protocol) -> String {
    let name = protocol.name();
    let alike = |other: &&Bus| other.protocol == bus.protocol;
    match bus.id.rsplit_once('/') {
        Some((_, own)) if bridge.buses.iter().filter(alike).count() > 1 => {
            format!("{name} ({own})")
        }
        _ => name,
    }
}

/// A row that opens a bus.
pub fn bus_row(bus: &str, protocol: Protocol, title: &str, open: &Open) -> adw::ActionRow {
    let row = adw::ActionRow::builder()
        .use_markup(false)
        .title(title)
        .activatable(true)
        .build();
    row.add_prefix(&gtk::Image::from_icon_name(protocol.icon()));
    row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
    let (id, open) = (bus.to_owned(), Rc::clone(open));
    row.connect_activated(move |_| {
        open(Destination::Bus {
            id: id.clone(),
            protocol,
        });
    });
    row
}

/// Everything the bridge says about itself.
fn details(bridge: &Bridge) -> adw::ExpanderRow {
    let row = adw::ExpanderRow::builder()
        .title(gettext("Details and limits"))
        .build();
    let add = |title: &str, value: &str| {
        let detail = adw::ActionRow::builder()
            .use_markup(false)
            .title(title)
            .subtitle(value)
            .subtitle_selectable(true)
            .build();
        detail.add_css_class("property");
        row.add_row(&detail);
    };
    add("USB", &format!("{}, {}", bridge.usb_id, bridge.port));
    if !bridge.serial.is_empty() {
        add(&gettext("Serial number"), &bridge.serial);
    }
    for limit in &bridge.limits {
        // The daemon's names are technical terms, the same as in the documentation.
        add(&limit.name, &limit.value);
    }
    row
}

/// Whether this program has the bus.
fn is_ours(client: &str) -> bool {
    client.ends_with(&format!("(PID {})", std::process::id()))
}

/// Whether a bus can be used, and who uses it.
#[must_use]
pub fn bus_state(equipment: &Equipment, bus: &str) -> String {
    match equipment.status(bus) {
        Some(status) => match status.state {
            BusState::Free => gettext("Free"),
            BusState::InUse if is_ours(&status.client) => gettext("Open in Glossa"),
            BusState::InUse => fill(
                &gettext("In use by {program}"),
                &[("program", &status.client)],
            ),
            BusState::Degraded => gettext("Stuck"),
        },
        None => gettext("Unknown"),
    }
}

/// The most serious problem of a bridge. The rest is in its details.
fn warning(equipment: &Equipment, bridge: &Bridge) -> Option<String> {
    let statuses = || bridge.buses.iter().filter_map(|b| equipment.status(&b.id));
    if statuses().any(|status| status.state == BusState::Degraded) {
        return Some(gettext(
            "A bus is stuck. Disconnect the bridge and connect it again.",
        ));
    }
    if bridge
        .limits
        .iter()
        .any(|limit| limit.name == "experimental")
    {
        // What works without the module of the kernel.
        let mut others = bridge.buses.iter().filter(|bus| bus.protocol != "uart");
        let only_serial = others.clone().all(|bus| bus.protocol == "logic");
        let has_analyzer = others.next().is_some();
        // Its flag has the name with which the identifier starts.
        let flag = bridge.id.split('-').next().unwrap_or_default();
        return Some(match equipment.flag(flag) {
            Some(FlagState::On) if only_serial && has_analyzer => gettext(
                "Experimental. Its kernel module is not loaded, so it only has serial ports and the logic analyzer.",
            ),
            Some(FlagState::On) if only_serial => gettext(
                "Experimental. Its kernel module is not loaded, so it only has serial ports.",
            ),
            Some(FlagState::On) => gettext(
                "Experimental. Nobody has tested it on our bench: do not trust its results without another tool.",
            ),
            _ if bridge.buses.is_empty() => fill(
                &gettext(
                    "Experimental, so it is off. To try it, turn on {flag} in /etc/interpres/flags.toml.",
                ),
                &[("flag", flag)],
            ),
            _ => fill(
                &gettext(
                    "Experimental, so only its serial port is on. To try the rest, turn on {flag} in /etc/interpres/flags.toml.",
                ),
                &[("flag", flag)],
            ),
        });
    }
    let off = |bus: &&Bus| {
        let mut all = Protocol::all_of_bus(&bus.protocol).peekable();
        all.peek().is_none() || all.any(|own| equipment.flag(own.flag()) != Some(FlagState::On))
    };
    if bridge.buses.iter().any(|bus| off(&bus)) {
        return Some(gettext(
            "One of its functions is off. Choose by protocol to see why.",
        ));
    }
    let clock = bridge.limits.iter().find(|l| l.name == "i2c clock")?;
    clock.value.strip_prefix("400 kHz").map(|_| {
        gettext(
            "Its I2C clock is fixed at 400 kHz, too fast for devices that only support 100 kHz.",
        )
    })
}
