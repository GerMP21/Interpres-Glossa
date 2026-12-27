// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The main window: the equipment on one side and what is open on the other.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use adw::{prelude::*, subclass::prelude::*};
use gtk::{gio, glib};
use interpres_client::{ApiError, Client};

use crate::{
    APP_ID, LICENSE, ble,
    bus_page::BusPage,
    daemon::{Daemon, State},
    devices::{Destination, Home, Open},
    modbus_tcp, network,
    protocols::Protocols,
    remote, scripts, sessions, settings,
    text::{self, fill, gettext},
    widgets::announce,
    wifi,
};

mod imp {
    use super::*;

    #[derive(Default, gtk::CompositeTemplate)]
    #[template(resource = "/eco/interpres/Glossa/window.ui")]
    pub struct Window {
        #[template_child]
        pub split: TemplateChild<adw::NavigationSplitView>,
        #[template_child]
        pub home: TemplateChild<Home>,
        #[template_child]
        pub outputs: TemplateChild<adw::Banner>,
        #[template_child]
        pub power: TemplateChild<adw::Banner>,
        #[template_child]
        pub sharing: TemplateChild<adw::Banner>,
        /// Number of the last power warning that is shown, and of the last hidden.
        pub warning: Cell<u32>,
        pub hidden: Cell<u32>,
        pub opened: RefCell<Option<Destination>>,
        /// Open pages: the visible one, and those that still have active outputs.
        pub pages: RefCell<Vec<(Destination, adw::NavigationPage)>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Window {
        const NAME: &'static str = "GlossaWindow";
        type Type = super::Window;
        type ParentType = adw::ApplicationWindow;

        fn class_init(class: &mut Self::Class) {
            Home::ensure_type();
            class.bind_template();
        }

        fn instance_init(object: &glib::subclass::InitializingObject<Self>) {
            object.init_template();
        }
    }

    impl ObjectImpl for Window {}
    impl WidgetImpl for Window {}
    impl WindowImpl for Window {}
    impl ApplicationWindowImpl for Window {}
    impl AdwApplicationWindowImpl for Window {}
}

glib::wrapper! {
    pub struct Window(ObjectSubclass<imp::Window>)
        @extends adw::ApplicationWindow, gtk::ApplicationWindow, gtk::Window, gtk::Widget,
        @implements gio::ActionGroup, gio::ActionMap, gtk::Accessible, gtk::Buildable,
            gtk::ConstraintTarget, gtk::Native, gtk::Root, gtk::ShortcutManager;
}

impl Window {
    #[must_use]
    pub fn new(daemon: &Daemon) -> Self {
        let window: Self = glib::Object::new();
        let about = gio::ActionEntry::builder("about")
            .activate(|window: &Self, _, _| window.about())
            .build();
        let settings = gio::ActionEntry::builder("settings")
            .activate(glib::clone!(
                #[strong]
                daemon,
                move |window: &Self, _, _| window.open(&daemon, Destination::Settings)
            ))
            .build();
        window.add_action_entries([about, settings]);
        let open: Open = Rc::new(glib::clone!(
            #[weak]
            window,
            #[strong]
            daemon,
            move |destination| window.open(&daemon, destination)
        ));
        window.imp().home.start(daemon, &open);
        window.imp().outputs.connect_button_clicked(glib::clone!(
            #[weak]
            window,
            move |_| {
                glib::spawn_future_local(async move { window.release_outputs().await });
            }
        ));
        window.imp().power.connect_button_clicked(glib::clone!(
            #[weak]
            window,
            move |banner| {
                let own = window.imp();
                own.hidden.set(own.warning.get());
                banner.set_revealed(false);
            }
        ));
        window.imp().sharing.connect_button_clicked(glib::clone!(
            #[weak]
            window,
            #[strong]
            daemon,
            move |_| {
                let daemon = daemon.clone();
                glib::spawn_future_local(async move {
                    let stop = |client: Client| async move { client.sharing_stop().await };
                    if let Err(error) = daemon.call(stop).await {
                        window.warn(&error);
                    }
                });
            }
        ));
        daemon.follow(&window, |window, state| {
            window.show_outputs();
            window.show_sharing(state);
            window.show_power(state);
        });
        window
    }

    fn open(&self, daemon: &Daemon, destination: Destination) {
        let own = self.imp();
        // Opening the same again returns to it as it was.
        if own.opened.borrow().as_ref() != Some(&destination) {
            let leave: Open = Rc::new(glib::clone!(
                #[weak(rename_to = window)]
                self,
                #[strong]
                daemon,
                move |destination| window.open(&daemon, destination)
            ));
            // Closing a page releases its outputs, and that must not be a surprise.
            // What is shared or looked at also continues.
            own.pages
                .borrow_mut()
                .retain(|(place, page)| *place == Destination::Remote || has_outputs(page));
            let known = own
                .pages
                .borrow()
                .iter()
                .find(|(d, _)| *d == destination)
                .cloned();
            let page = known.map_or_else(
                || {
                    let page = self.create(daemon, &destination, &leave);
                    let entry = (destination.clone(), page.clone());
                    own.pages.borrow_mut().push(entry);
                    page
                },
                |(_, page)| page,
            );
            own.split.set_content(Some(&page));
            own.opened.replace(Some(destination));
            self.show_outputs();
        }
        own.split.set_show_content(true);
    }

    fn create(
        &self,
        daemon: &Daemon,
        destination: &Destination,
        leave: &Open,
    ) -> adw::NavigationPage {
        match destination {
            Destination::Protocols => Protocols::new(daemon, leave).upcast(),
            Destination::Sessions => sessions::page(daemon),
            Destination::Scripts => scripts::page(daemon),
            Destination::Settings => settings::page(daemon),
            Destination::Ble => ble::page(daemon),
            Destination::Wifi => wifi::page(daemon),
            Destination::Network => network::page(daemon),
            Destination::ModbusTcp => modbus_tcp::page(daemon),
            Destination::Remote => remote::page(daemon),
            Destination::Bus { id, protocol } => {
                let page = BusPage::new(daemon, id, *protocol);
                let window = self.downgrade();
                page.connect_outputs_changed(move |_| {
                    if let Some(window) = window.upgrade() {
                        window.show_outputs();
                    }
                });
                page.upcast()
            }
        }
    }

    /// The notice that stays while something is an output, wherever the user is.
    fn show_outputs(&self) {
        let own = self.imp();
        let (mut active, mut certain) = (Vec::new(), true);
        for (_, page) in own.pages.borrow().iter() {
            if let Some(page) = page.downcast_ref::<BusPage>().filter(|_| has_outputs(page)) {
                let lines: Vec<_> = page.outputs().iter().map(u32::to_string).collect();
                active.push(format!("{}: {}", page.lease().bus(), lines.join(", ")));
                certain &= page.is_ready();
            }
        }
        own.outputs.set_revealed(!active.is_empty());
        if !active.is_empty() {
            let text = if certain {
                gettext("Active outputs. {lines}")
            } else {
                gettext("There is no connection, so these outputs may still be active. {lines}")
            };
            let text = fill(&text, &[("lines", &active.join("; "))]);
            own.outputs.set_title(&glib::markup_escape_text(&text));
        }
    }

    /// Whoever works here must always know that others can look, and who does.
    fn show_sharing(&self, state: &State) {
        let banner = &self.imp().sharing;
        let sharing = state.equipment().map(|equipment| &equipment.sharing);
        let Some(sharing) = sharing.filter(|sharing| sharing.active) else {
            banner.set_revealed(false);
            banner.set_title("");
            return;
        };
        let guests = sharing
            .guests
            .iter()
            .map(|guest| remote::host(&guest.address));
        let guests: Vec<_> = guests.filter(|address| !address.is_empty()).collect();
        let text = if guests.is_empty() {
            gettext("This computer is shared. Nobody is looking now.")
        } else {
            fill(
                &gettext("Looking at this computer: {addresses}"),
                &[("addresses", &guests.join(", "))],
            )
        };
        let title = glib::markup_escape_text(&text);
        if banner.title() != title {
            let widget = banner.upcast_ref::<gtk::Widget>();
            announce(widget, &text, gtk::AccessibleAnnouncementPriority::High);
        }
        banner.set_title(&title);
        banner.set_revealed(true);
    }

    /// The last USB power problem, until somebody hides it. It can be the reason of
    /// a failure anywhere.
    fn show_power(&self, state: &State) {
        let own = self.imp();
        let Some(equipment) = state.equipment() else {
            return;
        };
        let Some(warning) = equipment.capabilities.power_warnings.last() else {
            // Another daemon, which counts from the start.
            own.hidden.set(0);
            own.power.set_revealed(false);
            return;
        };
        own.warning.set(warning.number);
        let bridges = if warning.bridges.is_empty() {
            gettext("None of the known bridges is in that hub.")
        } else {
            fill(
                &gettext("May be affected: {bridges}."),
                &[("bridges", &warning.bridges.join(", "))],
            )
        };
        let time = warning.time.get(11..19).unwrap_or(&warning.time);
        let text = fill(
            &gettext(
                "Too much current in the USB port {port} at {time}. {bridges} Disconnect the \
                 circuit and use a powered hub.",
            ),
            &[
                ("port", &warning.port),
                ("time", time),
                ("bridges", &bridges),
            ],
        );
        let title = glib::markup_escape_text(&text);
        let shows = own.hidden.get() < warning.number;
        if shows && own.power.title() != title {
            let banner = own.power.upcast_ref::<gtk::Widget>();
            announce(banner, &text, gtk::AccessibleAnnouncementPriority::High);
        }
        own.power.set_title(&title);
        own.power.set_revealed(shows);
    }

    async fn release_outputs(&self) {
        let pages: Vec<_> = self
            .imp()
            .pages
            .borrow()
            .iter()
            .map(|p| p.1.clone())
            .collect();
        for page in pages.iter().filter(|page| has_outputs(page)) {
            if let Some(page) = page.downcast_ref::<BusPage>()
                && let Err(error) = page.release().await
            {
                self.warn(&error);
            }
        }
    }

    /// Explains something that happened before the window existed.
    pub fn explain(&self, heading: &str, body: &str) {
        let dialog = adw::AlertDialog::builder()
            .heading(heading)
            .body(body)
            .build();
        dialog.add_response("close", &gettext("Close"));
        dialog.present(Some(self));
    }

    /// Shows an error that must be seen wherever the user is.
    fn warn(&self, error: &ApiError) {
        let (title, action) = text::error(error.code);
        self.explain(&title, &format!("{action}\n\n{error}"));
    }

    fn about(&self) {
        let dialog = adw::AboutDialog::builder()
            .application_name("Glossa")
            .application_icon(APP_ID)
            .version(env!("CARGO_PKG_VERSION"))
            .developer_name("German Martinez")
            .license(license())
            .comments(gettext(
                "Diagnosis of buses through USB bridges, with Interpres.",
            ))
            .build();
        dialog.present(Some(self));
    }
}

/// GTK has no name for a choice of two licenses, so both texts are here.
fn license() -> String {
    let texts = concat!(
        include_str!("../../../LICENSE-MIT"),
        "\n\n",
        include_str!("../../../LICENSE-APACHE")
    );
    format!("{LICENSE}\n\n{}", glib::markup_escape_text(texts))
}

fn has_outputs(page: &adw::NavigationPage) -> bool {
    let page = page.downcast_ref::<BusPage>();
    page.is_some_and(|page| !page.outputs().is_empty())
}
