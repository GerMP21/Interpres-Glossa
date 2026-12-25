// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `WiFi`: which networks reach this place, and how strong they are. It only looks.

use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    rc::Rc,
    time::Duration,
};

use adw::prelude::*;
use gtk::glib;
use interpres_client::{ErrorCode, WifiNetwork, WifiScan, WifiStatus};

use crate::{
    chart::{Chart, Point},
    daemon::Daemon,
    error_view::ErrorView,
    live_list::{Entry, LiveList},
    log::printable,
    radio::{Problem, Radio, no_connection, problem},
    text::{fill, gettext, ngettext},
    uart::padded,
    widgets::{action_button, announce_changes, column, note, scrolled, when_pressed},
};

/// Time between two looks at the radio, and between two readings of a signal.
const LOOK: Duration = Duration::from_secs(1);
/// A reading older than this does not say how the signal is here and now.
const OLD_S: u32 = 10;

/// Position in the list and address of the access point.
type Key = (usize, String);

struct Networks {
    daemon: Daemon,
    navigation: adw::NavigationView,
    error: ErrorView,
    problem: Problem,
    usable: gtk::Box,
    interfaces: gtk::DropDown,
    names: RefCell<Vec<String>>,
    status: gtk::Label,
    scan: gtk::Button,
    warning: gtk::Label,
    count: gtk::Label,
    list: Rc<LiveList<Key>>,
    found: RefCell<Vec<WifiNetwork>>,
    scanned: Cell<bool>,
}

/// The page with the networks.
#[must_use]
pub fn page(daemon: &Daemon) -> adw::NavigationPage {
    let networks = Rc::new(Networks {
        daemon: daemon.clone(),
        navigation: adw::NavigationView::new(),
        error: glib::Object::new(),
        problem: Problem::default(),
        usable: gtk::Box::new(gtk::Orientation::Vertical, 0),
        interfaces: gtk::DropDown::from_strings(&[]),
        names: RefCell::default(),
        status: note(""),
        scan: action_button("system-search-symbolic", &gettext("Look for networks")),
        warning: note(""),
        count: note(""),
        list: LiveList::new(&gettext("Networks")),
        found: RefCell::default(),
        scanned: Cell::default(),
    });
    networks.navigation.add(&networks.build());
    networks.connect();
    let page = adw::NavigationPage::builder()
        .title("WiFi")
        .tag("wifi")
        .child(&networks.navigation)
        .build();
    let weak = Rc::downgrade(&networks);
    page.connect_destroy(move |_| {
        let _ = &networks;
    });
    glib::spawn_future_local(async move {
        while let Some(networks) = weak.upgrade() {
            networks.look().await;
            drop(networks);
            glib::timeout_future(LOOK).await;
        }
    });
    page
}

impl Networks {
    fn build(&self) -> adw::NavigationPage {
        let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
        let top = padded(gtk::Orientation::Vertical);
        self.error.set_visible(false);
        top.append(&self.error);
        top.append(&self.problem.root);
        self.interfaces
            .set_tooltip_text(Some(&gettext("The interface that listens")));
        self.interfaces.set_visible(false);
        top.append(&self.interfaces);
        content.append(&top);
        let own = padded(gtk::Orientation::Vertical);
        own.append(&self.status);
        self.scan.add_css_class("suggested-action");
        own.append(&self.scan);
        announce_changes(&self.warning);
        own.append(&self.warning);
        own.append(&self.count);
        self.usable.append(&own);
        self.list.root.set_vexpand(true);
        self.usable.append(&self.list.root);
        self.usable.set_vexpand(true);
        content.append(&self.usable);
        self.show();
        let view = adw::ToolbarView::builder().content(&content).build();
        view.add_top_bar(&adw::HeaderBar::new());
        adw::NavigationPage::builder()
            .title("WiFi")
            .child(&view)
            .build()
    }

    fn connect(self: &Rc<Self>) {
        when_pressed(&self.scan, self, async |networks| networks.scan().await);
        let weak = Rc::downgrade(self);
        self.list.connect_open(move |(_, bssid)| {
            let Some(networks) = weak.upgrade() else {
                return;
            };
            let found = networks.found.borrow();
            let Some(network) = found.iter().find(|one| one.bssid == *bssid) else {
                return;
            };
            let page = Signal::page(&networks.daemon, &networks.interface(), network);
            drop(found);
            networks.navigation.push(&page);
        });
    }

    /// The chosen interface, or empty.
    fn interface(&self) -> String {
        let names = self.names.borrow();
        let name = names.get(self.interfaces.selected() as usize);
        name.cloned().unwrap_or_default()
    }

    async fn look(&self) {
        if !self.list.root.is_mapped() && !self.problem.root.is_mapped() && !self.usable.is_mapped()
        {
            return;
        }
        if self.daemon.state().equipment().is_none() {
            self.usable.set_visible(false);
            self.status.set_visible(false);
            self.problem.show(Some(no_connection()));
            return;
        }
        let ask = |client: interpres_client::Client| async move { client.wifi_status().await };
        let statuses = match self.daemon.call(ask).await {
            Ok(statuses) => statuses,
            Err(error) => {
                self.usable.set_visible(false);
                self.error.show_error(&error);
                return;
            }
        };
        if !self.usable.is_visible() && !self.problem.root.is_visible() {
            // The connection returned.
            self.error.set_visible(false);
        }
        let names: Vec<_> = statuses.iter().map(|one| one.interface.clone()).collect();
        if *self.names.borrow() != names {
            let chosen = self.interface();
            let texts: Vec<_> = names.iter().map(String::as_str).collect();
            self.interfaces
                .set_model(Some(&gtk::StringList::new(&texts)));
            let at = names.iter().position(|name| *name == chosen).unwrap_or(0);
            self.interfaces.set_selected(u32::try_from(at).unwrap_or(0));
            self.interfaces.set_visible(names.len() > 1);
            self.names.replace(names);
        }
        let status = statuses.get(self.interfaces.selected() as usize);
        let Some(status) = status.or(statuses.first()) else {
            return;
        };
        let wrong = problem(Radio::Wifi, status.state);
        self.usable.set_visible(wrong.is_none());
        self.problem.show(wrong);
        self.status.set_label(&connection(status));
        self.status.set_visible(true);
    }

    async fn scan(&self) {
        let interface = self.interface();
        let scan =
            |client: interpres_client::Client| async move { client.wifi_scan(&interface).await };
        let Some(scan) = self.error.report(self.daemon.call(scan).await) else {
            return;
        };
        let WifiScan {
            fresh, networks, ..
        } = scan;
        self.warning.set_label(&if fresh {
            String::new()
        } else {
            gettext(
                "The system did not look again, so this is what it already knew. Look at the age \
                 of each network.",
            )
        });
        self.warning.set_visible(!fresh);
        self.found.replace(networks);
        self.scanned.set(true);
        self.show();
    }

    fn show(&self) {
        let found = self.found.borrow();
        let entries: BTreeMap<Key, Entry> = found
            .iter()
            .enumerate()
            .map(|(place, network)| ((place, network.bssid.clone()), row(network)))
            .collect();
        let count = ngettext("{n} access point", "{n} access points", found.len());
        self.count.set_label(&count);
        self.count.set_visible(!found.is_empty());
        let nothing = if self.scanned.get() {
            gettext("No network was heard.")
        } else {
            gettext("Looking for networks does not change the connection.")
        };
        self.list.update(entries, &nothing, |_| None);
    }
}

fn connection(status: &WifiStatus) -> String {
    if !status.connected {
        return fill(
            &gettext("{interface}: not connected"),
            &[("interface", &status.interface)],
        );
    }
    fill(
        &gettext("{interface}: connected to {name}, {signal}"),
        &[
            ("interface", &status.interface),
            ("name", &name(&status.network)),
            ("signal", &strength(&status.network)),
        ],
    )
}

fn name(network: &WifiNetwork) -> String {
    if network.name.is_empty() {
        gettext("Hidden network")
    } else {
        printable(&network.name)
    }
}

/// Each number with its unit. None is calculated from the other.
fn strength(network: &WifiNetwork) -> String {
    let percent = format!("{} %", network.strength_percent);
    if network.signal_known {
        format!("{} dBm · {percent}", network.signal_dbm)
    } else {
        percent
    }
}

fn place(network: &WifiNetwork) -> String {
    if network.channel == 0 {
        return format!("{} MHz", network.frequency_mhz);
    }
    let channel = network.channel.to_string();
    fill(
        &gettext("channel {channel}, {band}"),
        &[("channel", &channel), ("band", &network.band)],
    )
}

fn age(network: &WifiNetwork) -> String {
    if network.age_known {
        let seconds = network.age_s.to_string();
        fill(&gettext("heard {n} s ago"), &[("n", &seconds)])
    } else {
        gettext("it is unknown when it was heard")
    }
}

fn security(network: &WifiNetwork) -> String {
    if network.security == "open" {
        gettext("without a password")
    } else {
        network.security.clone()
    }
}

fn row(network: &WifiNetwork) -> Entry {
    let mut details = vec![place(network), security(network), age(network)];
    if network.connected {
        details.insert(0, gettext("connected"));
    }
    Entry {
        title: name(network),
        value: strength(network),
        details: format!("{}\n{}", details.join(" · "), network.bssid),
        recent: false,
        dim: !network.age_known || network.age_s > OLD_S,
    }
}

/// The signal of one access point over time.
struct Signal {
    daemon: Daemon,
    interface: String,
    bssid: String,
    error: ErrorView,
    now: gtk::Label,
    how_old: gtk::Label,
    power: Chart,
    quality: Chart,
}

impl Signal {
    fn page(daemon: &Daemon, interface: &str, network: &WifiNetwork) -> adw::NavigationPage {
        let signal = Rc::new(Self {
            daemon: daemon.clone(),
            interface: interface.into(),
            bssid: network.bssid.clone(),
            error: glib::Object::new(),
            now: gtk::Label::builder()
                .label("—")
                .wrap(true)
                .css_classes(["title-1", "numeric"])
                .build(),
            how_old: note(""),
            power: Chart::new(
                &gettext("Power that the radio measured"),
                "dBm",
                (-100.0, -20.0),
            ),
            quality: Chart::new(
                &gettext("Quality that NetworkManager calculates"),
                "%",
                (0.0, 100.0),
            ),
        });
        let content = column();
        signal.error.set_visible(false);
        content.append(&signal.error);
        content.append(&signal.now);
        signal.how_old.set_xalign(0.5);
        signal.how_old.set_justify(gtk::Justification::Center);
        content.append(&signal.how_old);
        content.append(&signal.power.root);
        content.append(&signal.quality.root);
        content.append(&note(&gettext(
            "There is a reading every second, and the session keeps all of them. Where the line \
             is missing, the network was not heard or that number is not known. A faint line is \
             an old reading.",
        )));
        if !network.connected {
            content.append(&note(&gettext(
                "This computer is not connected to it, so its signal only changes when the \
                 system looks for networks, every ten seconds at most. Wait at each place.",
            )));
        }
        let view = adw::ToolbarView::builder()
            .content(&scrolled(&content))
            .build();
        let heading = adw::WindowTitle::new(&name(network), &network.bssid);
        view.add_top_bar(&adw::HeaderBar::builder().title_widget(&heading).build());
        let page = adw::NavigationPage::builder()
            .title(name(network))
            .child(&view)
            .build();
        let weak = Rc::downgrade(&signal);
        page.connect_destroy(move |_| {
            let _ = &signal;
        });
        glib::spawn_future_local(async move {
            while let Some(signal) = weak.upgrade() {
                signal.read().await;
                drop(signal);
                glib::timeout_future(LOOK).await;
            }
        });
        page
    }

    async fn read(&self) {
        // Every reading is recorded, so there are none that nobody sees.
        if !self.now.is_mapped() {
            return;
        }
        let (interface, bssid) = (self.interface.clone(), self.bssid.clone());
        let read = |client: interpres_client::Client| async move {
            client.wifi_signal(&interface, &bssid).await
        };
        let network = match self.daemon.call(read).await {
            Ok(network) => Some(network),
            Err(error) if error.code == ErrorCode::NoResponse => None,
            Err(error) => {
                self.error.show_error(&error);
                self.add(None);
                return;
            }
        };
        self.error.set_visible(false);
        self.add(network.as_ref());
    }

    fn add(&self, network: Option<&WifiNetwork>) {
        let Some(network) = network else {
            self.now.set_label("—");
            self.how_old
                .set_label(&gettext("Not heard now. It can come back."));
            self.how_old.set_visible(true);
            self.power.push(None);
            self.quality.push(None);
            return;
        };
        let reading = Reading::new(network);
        self.now.set_label(&strength(network));
        self.how_old.set_label(&reading.age);
        self.how_old.set_visible(true);
        self.power.push(reading.power);
        self.quality.push(Some(reading.quality));
    }
}

/// What the charts show of one answer.
#[derive(Debug, PartialEq)]
struct Reading {
    power: Option<Point>,
    quality: Point,
    age: String,
}

impl Reading {
    fn new(network: &WifiNetwork) -> Self {
        let mut ages = Vec::new();
        if network.signal_known {
            let seconds = format!("{:.1}", f64::from(network.signal_age_ms) / 1000.0);
            ages.push(fill(&gettext("the power, {n} s ago"), &[("n", &seconds)]));
        }
        ages.push(age(network));
        Self {
            power: network.signal_known.then(|| Point {
                value: f64::from(network.signal_dbm),
                old: network.signal_age_ms > OLD_S * 1000,
            }),
            quality: Point {
                value: f64::from(network.strength_percent),
                old: !network.connected && (!network.age_known || network.age_s > OLD_S),
            },
            age: ages.join(" · "),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_unit_has_its_own_value_and_age() {
        let network = WifiNetwork {
            signal_dbm: -63,
            signal_known: true,
            signal_age_ms: 1200,
            strength_percent: 74,
            age_known: true,
            age_s: 40,
            ..WifiNetwork::default()
        };
        assert_eq!(strength(&network), "-63 dBm · 74 %");
        let reading = Reading::new(&network);
        let point = |value, old| Point { value, old };
        assert_eq!(reading.power, Some(point(-63.0, false)));
        assert_eq!(reading.quality, point(74.0, true));
        assert_eq!(reading.age, "the power, 1.2 s ago · heard 40 s ago");

        // Neither is calculated from the other.
        let unknown = WifiNetwork {
            signal_known: false,
            age_known: false,
            ..network
        };
        assert_eq!(strength(&unknown), "74 %");
        let reading = Reading::new(&unknown);
        assert_eq!((reading.power, reading.quality.old), (None, true));
        assert_eq!(reading.age, "it is unknown when it was heard");
    }
}
