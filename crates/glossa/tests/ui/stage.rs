// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! A simulated daemon, and hands and eyes for the window.

use std::{
    env,
    path::PathBuf,
    sync::mpsc as channel,
    thread,
    time::{Duration, Instant},
};

use adw::prelude::*;
use glossa::{daemon::Daemon, spectrum::chart::SpectrumChart, window::Window};
use gtk::{gdk, glib, graphene};
use interpres::{
    flags,
    hardware::{Adapters, Hardware},
    operations::Operator,
    service::Service,
    sessions::Recorder,
    sim::I2cBus,
};
use interpres_testing::{AccessPoint, Bluez, Bus, NetworkManager, Polkit, Sysfs};
use tokio::{
    runtime::{self, Handle},
    sync::mpsc::{self, Sender},
    task::JoinHandle,
};
use zbus::connection;

const LIMIT: Duration = Duration::from_secs(15);

/// The daemon's side.
pub struct Equipment {
    pub bus: Bus,
    pub sysfs: Sysfs,
    pub polkit: Polkit,
    pub bluez: Bluez,
    pub networks: NetworkManager,
    handle: Handle,
    running: Option<(Sender<()>, JoinHandle<()>)>,
}

impl Equipment {
    /// A bus without the daemon.
    pub fn new() -> Self {
        let runtime = runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("it starts");
        let handle = runtime.handle().clone();
        thread::spawn(move || runtime.block_on(std::future::pending::<()>()));
        let bus = Bus::start_for_current_user();
        let (bus, polkit, bluez, networks) = wait(&handle, async move {
            let polkit = Polkit::start(&bus).await;
            let bluez = Bluez::start(&bus).await;
            let networks = NetworkManager::start(&bus, access_points(), Some(0)).await;
            (bus, polkit, bluez, networks)
        });
        Self {
            bus,
            sysfs: Sysfs::new(),
            polkit,
            bluez,
            networks,
            handle,
            running: None,
        }
    }

    pub fn start(&mut self, flags: &str, adapters: Adapters) {
        let path = self.bus.directory().join("flags.toml");
        std::fs::write(&path, flags).expect("the flags are written");
        let flags = flags::load(&path).expect("they are valid");
        let (sender, changes) = mpsc::channel(1);
        let hardware = Hardware {
            sysfs: self.sysfs.path().into(),
            changes,
            adapters,
        };
        let recorder = Recorder::new(self.bus.directory().join("sessions")).expect("it works");
        let address = self.bus.address().to_owned();
        #[allow(clippy::async_yields_async, reason = "the service keeps running")]
        let task = wait(&self.handle, async move {
            let builder = connection::Builder::address(address.as_str());
            let service = Service::start(builder, flags, hardware, Operator::new(recorder))
                .await
                .expect("the service starts");
            tokio::spawn(async move {
                let _ = service.run().await;
            })
        });
        self.running = Some((sender, task));
    }

    /// The usual one, with an I2C bus.
    pub fn start_simple(&mut self) -> I2cBus {
        let i2c = I2cBus::new();
        self.start("", i2c.adapters());
        i2c
    }

    /// Stops the daemon.
    pub fn stop(&mut self) {
        if let Some((changes, task)) = self.running.take() {
            // It ends by itself without them, and closes its connection. If it were
            // aborted, its own objects would keep it open, unlike in a process.
            drop(changes);
            wait(&self.handle, async move {
                let _ = task.await;
            });
        }
    }

    /// A Bluetooth device announces itself.
    pub fn announce(&self, address: &str, name: Option<&str>, rssi: i16) {
        let (bluez, address) = (self.bluez.clone(), address.to_owned());
        let name = name.map(ToOwned::to_owned);
        wait(&self.handle, async move {
            bluez.announce(&address, name.as_deref(), rssi).await;
        });
    }

    /// Tells the daemon that the device tree changed.
    pub fn changed(&self) {
        let sender = self.running.as_ref().expect("it is running").0.clone();
        wait(&self.handle, async move {
            sender.send(()).await.expect("it is running");
        });
    }

    pub fn run<T: Send + 'static>(&self, action: impl Future<Output = T> + Send + 'static) -> T {
        wait(&self.handle, action)
    }
}

/// Two with the same name, the second one heard long ago, and a hidden one.
fn access_points() -> Vec<AccessPoint> {
    vec![
        AccessPoint::new("Workshop", "02:00:00:00:00:01", 2437, 71),
        AccessPoint {
            age: Some(40),
            ..AccessPoint::new("Workshop", "02:00:00:00:00:02", 5500, 88)
        },
        AccessPoint {
            flags: 0,
            rsn: 0,
            age: None,
            ..AccessPoint::new("", "02:00:00:00:00:03", 5180, 20)
        },
    ]
}

fn wait<T: Send + 'static>(handle: &Handle, action: impl Future<Output = T> + Send + 'static) -> T {
    let (sender, receiver) = channel::channel();
    handle.spawn(async move {
        let _ = sender.send(action.await);
    });
    receiver.recv_timeout(LIMIT).expect("it ends")
}

/// Prepares GTK like the program does.
pub fn prepare() {
    if gtk::is_initialized() {
        return;
    }
    adw::init().expect("there is a compositor");
    glossa::prepare();
    adw::StyleManager::default().set_color_scheme(adw::ColorScheme::ForceLight);
    gtk::Settings::default()
        .expect("there is a display")
        .set_gtk_enable_animations(false);
}

/// Hands and eyes for a window.
pub struct Stand {
    pub window: gtk::Window,
}

/// The person who uses the application.
pub type User = Stand;

impl Stand {
    /// The whole application.
    pub fn start(equipment: &Equipment, width: i32) -> Self {
        prepare();
        let daemon = Daemon::start(Some(equipment.bus.address().into())).expect("it starts");
        Self::show(Window::new(&daemon).upcast(), width)
    }

    /// The whole application, with the daemon of the system.
    pub fn of_the_system(width: i32) -> Self {
        prepare();
        let daemon = Daemon::start(None).expect("it starts");
        Self::show(Window::new(&daemon).upcast(), width)
    }

    /// Only a part of it.
    pub fn new(part: &impl IsA<gtk::Widget>, width: i32) -> Self {
        let window = adw::Window::builder().content(part).build();
        Self::show(window.upcast(), width)
    }

    fn show(window: gtk::Window, width: i32) -> Self {
        window.set_default_size(width, 800);
        window.present();
        let stand = Self { window };
        stand.until("the window has its size", |s| s.window.width() == width);
        stand
    }

    pub fn resize(&self, width: i32) {
        self.window.set_default_size(width, 800);
        self.until("the window has its size", |user| {
            user.window.width() == width
        });
        self.rest();
    }

    /// Leaves less height, like the keyboard of a phone.
    pub fn shrink(&self, height: i32) {
        self.window.set_default_size(self.window.width(), height);
        self.until("the window has its size", |user| {
            user.window.height() == height
        });
        self.rest();
    }

    /// One turn of the interface.
    #[allow(clippy::unused_self, reason = "it reads better")]
    pub fn turn(&self) {
        turn();
    }

    /// Lets the interface work until the condition holds.
    pub fn until(&self, what: &str, condition: impl Fn(&Self) -> bool) {
        let start = Instant::now();
        while !condition(self) {
            if start.elapsed() > LIMIT {
                self.picture("failure");
                panic!("it never happened: {what}. Visible: {:#?}", self.texts());
            }
            turn();
        }
    }

    /// Lets the interface settle.
    pub fn rest(&self) {
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(150) {
            turn();
        }
    }

    /// Lets time pass.
    pub fn wait(&self, time: Duration) {
        let start = Instant::now();
        while start.elapsed() < time {
            turn();
        }
    }

    /// Every widget that can be seen or reached by scrolling.
    pub fn widgets(&self) -> Vec<gtk::Widget> {
        let mut found = Vec::new();
        collect(self.window.upcast_ref(), &mut found);
        found
    }

    pub fn texts(&self) -> Vec<String> {
        self.widgets().iter().filter_map(text_of).collect()
    }

    pub fn sees(&self, text: &str) -> bool {
        self.texts().iter().any(|seen| seen.contains(text))
    }

    pub fn expect(&self, text: &str) {
        self.until(&format!("“{text}” appears"), |user| user.sees(text));
    }

    pub fn expect_gone(&self, text: &str) {
        self.until(&format!("“{text}” disappears"), |user| !user.sees(text));
    }

    /// Presses the button or row that has a text or a tooltip.
    pub fn press(&self, text: &str) {
        self.press_nth(text, 0);
    }

    pub fn press_nth(&self, text: &str, position: usize) {
        self.until(&format!("“{text}” can be pressed"), |user| {
            user.targets(text).len() > position
        });
        let target = &self.targets(text)[position];
        if let Some(check) = target.downcast_ref::<gtk::CheckButton>() {
            check.set_active(!check.is_active());
        } else if let Some(button) = target.downcast_ref::<gtk::Button>() {
            button.emit_clicked();
        } else if let Some(row) = target.downcast_ref::<adw::ExpanderRow>() {
            row.set_expanded(!row.is_expanded());
        } else if let Some(row) = target.downcast_ref::<adw::ActionRow>() {
            adw::prelude::ActionRowExt::activate(row);
        } else {
            target.activate();
        }
        self.rest();
    }

    /// A field, by its title.
    pub fn entry(&self, title: &str) -> adw::EntryRow {
        let widgets = self.widgets();
        let mut rows = widgets
            .iter()
            .filter_map(|w| w.downcast_ref::<adw::EntryRow>());
        let row = rows.find(|row| row.title() == title);
        row.unwrap_or_else(|| panic!("no field {title}")).clone()
    }

    /// Writes in the question for a name, once it is asked.
    pub fn answer_name(&self, name: &str) {
        let entries = |user: &Self| {
            let widgets = user.widgets().into_iter();
            let mut entries = widgets.filter_map(|w| w.downcast::<gtk::Entry>().ok());
            entries.next_back()
        };
        self.until("it asks for a name", |user| entries(user).is_some());
        entries(self).expect("it is there").set_text(name);
    }

    /// A button, even if it is off.
    pub fn button(&self, text: &str) -> gtk::Button {
        // A title can have the same text.
        let widgets = self.widgets().into_iter();
        let mut buttons = widgets
            .filter(|widget| text_of(widget).is_some_and(|own| own == text))
            .filter_map(|label| label.ancestor(gtk::Button::static_type()).and_downcast());
        let button = buttons.next();
        button.unwrap_or_else(|| panic!("no button {text}"))
    }

    /// The settings of a bus in a narrow window, which are in a sheet.
    fn sheet(&self) -> adw::BottomSheet {
        let find = |user: &Self| {
            let mut widgets = user.widgets().into_iter();
            widgets.find_map(|w| w.downcast::<adw::BottomSheet>().ok())
        };
        self.until("there is a sheet", |user| find(user).is_some());
        find(self).expect("it is there")
    }

    pub fn open_settings(&self) {
        self.sheet().set_open(true);
        self.rest();
    }

    pub fn close_settings(&self) {
        self.sheet().set_open(false);
        self.rest();
    }

    /// Uses the header's button to return.
    pub fn back(&self) {
        let find = |user: &Self| user.widgets().into_iter().find(|w| w.has_css_class("back"));
        self.until("there is a way back", |user| find(user).is_some());
        let button = find(self).and_downcast::<gtk::Button>();
        button.expect("it is a button").emit_clicked();
        self.rest();
    }

    /// Everything must be reachable without scrolling sideways.
    pub fn expect_no_overflow(&self) {
        // A new widget has no place yet, and a busy computer takes a while to give it one.
        let start = Instant::now();
        let wide = loop {
            self.rest();
            let wide = self.too_wide();
            if wide.is_empty() || start.elapsed() > Duration::from_secs(5) {
                break wide;
            }
        };
        if !wide.is_empty() {
            self.picture("failure");
            panic!("too wide: {wide:#?}");
        }
    }

    /// What goes past the sides of the window at this moment.
    fn too_wide(&self) -> Vec<String> {
        // The theme draws header bars one pixel past each side.
        let limit = self.window.width() as f32 + 1.0;
        let mut wide = Vec::new();
        for widget in self.widgets() {
            // The theme draws the handles of scroll bars past their edge.
            if widget.ancestor(gtk::Scrollbar::static_type()).is_some() {
                continue;
            }
            let area = widget.compute_bounds(&self.window).expect("it is inside");
            if area.x() < -1.0 || area.x() + area.width() > limit {
                let (least, ..) = widget.measure(gtk::Orientation::Horizontal, -1);
                let (kind, texts) = (widget.type_(), texts_in(&widget));
                wide.push(format!(
                    "{kind} needs {least}, takes {area:?}: {texts:.200?}"
                ));
            }
        }
        wide
    }

    /// What any person needs from a screen: everything fits, and every control has a
    /// name and can be reached with the keyboard.
    pub fn expect_usable(&self) {
        self.expect_no_overflow();
        self.expect_names();
        self.expect_keyboard();
    }

    /// No button hides a part of its text.
    pub fn expect_whole_actions(&self) {
        for widget in self.widgets() {
            let Some(label) = widget.downcast_ref::<gtk::Label>() else {
                continue;
            };
            let button = label.ancestor(gtk::Button::static_type());
            assert!(
                button.is_none() || !label.layout().is_ellipsized(),
                "cut: {}",
                label.text()
            );
        }
    }

    /// A picture without what depends on the moment, such as the time, so that it can
    /// be compared with another.
    pub fn steady_picture(&self) -> gdk::Texture {
        self.rest();
        gtk::prelude::GtkWindowExt::set_focus(&self.window, gtk::Widget::NONE);
        self.window.set_focus_visible(false);
        for _ in 0..50 {
            self.show_first_rows();
            self.remove_times();
            // One layout, but less than what live data takes to change.
            self.wait(Duration::from_millis(40));
            let picture = self.draw_now();
            // Live data may have written the time again meanwhile.
            if !self.remove_times() && !self.show_first_rows() {
                return picture;
            }
        }
        panic!("the window never stops changing");
    }

    /// Whether a list was not at its start.
    ///
    /// Going through the window with the keyboard scrolls the lists. After that, GTK
    /// chooses their position from the sizes that the window had on its way, and this
    /// is not the same on every computer.
    fn show_first_rows(&self) -> bool {
        let mut found = false;
        let widgets = self.widgets();
        let measured = widgets
            .iter()
            .any(|own| own.widget_name() == "loop-values" && own.is_mapped());
        for widget in widgets {
            // These pages are longer than the window, and start at what they are about.
            let subject = widget.is::<SpectrumChart>()
                || (widget.is_mapped()
                    && match &*widget.widget_name() {
                        "chip-values" | "loop-values" | "heard-sensors" => true,
                        // They stay above the values, which matter more.
                        "loop-warnings" => !measured,
                        _ => false,
                    });
            if subject
                && let Some(page) = widget.ancestor(gtk::ScrolledWindow::static_type())
                && let Some(place) = widget.compute_point(&page, &graphene::Point::zero())
            {
                let page = page.downcast::<gtk::ScrolledWindow>();
                let position = page.expect("it is one").vadjustment();
                let before = position.value();
                position.set_value(before + f64::from(place.y()).round());
                found |= (position.value() - before).abs() >= 1.0;
            }
            let list = widget.downcast_ref::<gtk::ListView>();
            let position = list.and_then(gtk::prelude::ScrollableExt::vadjustment);
            if let Some(position) = position.filter(|own| own.value() > 0.0) {
                position.set_value(0.0);
                found = true;
            }
        }
        found
    }

    /// Whether there was something to remove.
    fn remove_times(&self) -> bool {
        let mut found = false;
        for widget in self.widgets() {
            if let Some(label) = widget.downcast_ref::<gtk::Label>() {
                let steady = without_times(&label.text());
                if steady != label.text() {
                    label.set_label(&steady);
                    found = true;
                }
            }
        }
        found
    }

    fn expect_names(&self) {
        let mut nameless = Vec::new();
        for widget in self.widgets().iter().filter(|w| is_control(w)) {
            // GTK gives the button inside a menu button the name of the latter.
            let menu = widget.parent().filter(|w| w.is::<gtk::MenuButton>());
            let field = widget.ancestor(gtk::Entry::static_type());
            let named = widget.tooltip_text().is_some()
                || field.is_some_and(|field| {
                    gtk::test_accessible_has_property(&field, gtk::AccessibleProperty::Label)
                })
                || menu.is_some_and(|menu| menu.tooltip_text().is_some())
                || gtk::test_accessible_has_property(widget, gtk::AccessibleProperty::Label)
                || gtk::test_accessible_has_relation(widget, gtk::AccessibleRelation::LabelledBy)
                || !texts_in(widget).is_empty()
                || belongs_to_named_row(widget);
            if !named {
                nameless.push(format!("{widget:?} in {:?}", widget.parent()));
            }
        }
        assert!(nameless.is_empty(), "without a name: {nameless:#?}");
    }

    /// Goes through the window with the Tab key.
    fn expect_keyboard(&self) {
        let reached = self.tab_through();
        let mut missed = Vec::new();
        // What is behind a question cannot be used until it is answered.
        let widgets = self.widgets();
        let dialog = widgets.iter().rfind(|w| w.is::<adw::Dialog>());
        let sheet = widgets.iter().find_map(|w| {
            let own = w.downcast_ref::<adw::BottomSheet>()?;
            own.sheet().filter(|_| own.is_open())
        });
        let visible = |w: &&gtk::Widget| match (dialog, &sheet) {
            (Some(own), _) => w.is_ancestor(own),
            (None, Some(sheet)) => w.is_ancestor(sheet),
            (None, None) => true,
        };
        for widget in widgets.iter().filter(|w| is_control(w)).filter(visible) {
            let list = list_of(widget);
            let good = !widget.is_sensitive()
                || reached
                    .iter()
                    .any(|own| own == widget || own.is_ancestor(widget))
                || widget.is_focusable() && list.is_some_and(|l| is_reached(&l, &reached))
                || is_of_a_reached_group(widget, &reached);
            // The buttons of the window have their own shortcuts.
            let of_window = widget.ancestor(gtk::WindowControls::static_type());
            if !good && of_window.is_none() {
                missed.push(format!("{widget:?} {:?}", texts_in(widget)));
            }
        }
        let path: Vec<_> = reached
            .iter()
            .map(|own| format!("{} {:?}", own.type_(), texts_in(own)))
            .collect();
        assert!(
            missed.is_empty(),
            "the keyboard cannot reach {missed:#?}, only {path:#?}"
        );
    }

    /// Everything that has the focus in turn, without the inside of the lists.
    ///
    /// The compositor of the tests has no keyboard, so no window is active, and then
    /// the lists of GTK never let the focus go. They are left behind once reached.
    pub fn tab_through(&self) -> Vec<gtk::Widget> {
        // There is no focus in a window that has not been drawn yet.
        self.rest();
        self.until("the window takes the focus", |user| {
            user.window.child_focus(gtk::DirectionType::TabForward)
        });
        gtk::prelude::GtkWindowExt::set_focus(&self.window, gtk::Widget::NONE);
        let mut reached: Vec<gtk::Widget> = Vec::new();
        let mut left = Vec::new();
        while self.window.child_focus(gtk::DirectionType::TabForward) {
            let focus = gtk::prelude::GtkWindowExt::focus(&self.window);
            let focus = focus.expect("something has it");
            if reached.last() == Some(&focus) {
                let list = list_of(&focus).filter(WidgetExt::can_focus);
                if list.is_none() && reached.len() == 1 {
                    // There is nothing else in the window.
                    break;
                }
                let list = list.unwrap_or_else(|| panic!("the focus cannot leave {focus:?}"));
                list.set_can_focus(false);
                left.push(list);
            } else if reached.contains(&focus) {
                break;
            } else {
                reached.push(focus);
            }
        }
        left.iter().for_each(|list| list.set_can_focus(true));
        reached
    }

    /// Moves the focus with the keyboard to a control with this text.
    pub fn tab_to(&self, text: &str) -> gtk::Widget {
        self.until(&format!("“{text}” is there"), |user| user.sees(text));
        let is_it = |widget: &gtk::Widget| {
            let row = widget.ancestor(adw::EntryRow::static_type());
            let holder = row.unwrap_or_else(|| widget.clone());
            texts_in(&holder).iter().any(|own| own == text)
        };
        for own in self.tab_through() {
            let inside = list_of(&own).map(|list| {
                let mut parts = Vec::new();
                collect(&list, &mut parts);
                parts.retain(|w| w.is_focusable() && !w.is::<gtk::ListBox>());
                parts
            });
            let found = inside.unwrap_or_else(|| vec![own]).into_iter().find(is_it);
            if let Some(found) = found {
                assert!(found.grab_focus(), "it takes the focus");
                self.window.set_focus_visible(true);
                return found;
            }
        }
        panic!("the keyboard does not reach “{text}”");
    }

    fn targets(&self, text: &str) -> Vec<gtk::Widget> {
        let mut found: Vec<gtk::Widget> = Vec::new();
        for widget in self.widgets() {
            let named = text_of(&widget).is_some_and(|own| own == text)
                || widget.tooltip_text().is_some_and(|own| own == text);
            if !named {
                continue;
            }
            let mut candidate = Some(widget);
            while let Some(widget) = candidate {
                // The visible part of an expander row is another row.
                let inside = widget.has_css_class("header") && !widget.is::<adw::ExpanderRow>();
                if is_target(&widget) && !inside {
                    if widget.is_sensitive() && !found.contains(&widget) {
                        found.push(widget);
                    }
                    break;
                }
                candidate = widget.parent();
            }
        }
        found
    }

    /// Keeps a picture, if someone asked for them.
    pub fn picture(&self, name: &str) {
        let Some(directory) = env::var_os("SCREENSHOTS") else {
            return;
        };
        let path = PathBuf::from(directory).join(format!("{name}.png"));
        self.draw().save_to_png(path).expect("the directory exists");
    }

    /// What the window shows now.
    pub fn draw(&self) -> gdk::Texture {
        self.rest();
        self.draw_now()
    }

    fn draw_now(&self) -> gdk::Texture {
        let (width, height) = (self.window.width(), self.window.height());
        let size = (width as f32, height as f32);
        let paintable = gtk::WidgetPaintable::new(Some(&self.window));
        let draw = || {
            let snapshot = gtk::Snapshot::new();
            paintable.snapshot(&snapshot, f64::from(size.0), f64::from(size.1));
            snapshot.to_node()
        };
        // There is nothing to draw between a change and its new layout.
        let start = Instant::now();
        let node = loop {
            if let Some(node) = draw() {
                break node;
            }
            assert!(start.elapsed() < LIMIT, "the window has no content");
            turn();
        };
        let renderer = self.window.renderer().expect("the window is shown");
        let area = graphene::Rect::new(0.0, 0.0, size.0, size.1);
        renderer.render_texture(node, Some(&area))
    }
}

/// What a person can use. The parts of another control are not included.
fn is_control(widget: &gtk::Widget) -> bool {
    let control = widget.is::<gtk::Button>()
        || widget.is::<gtk::CheckButton>()
        || widget.is::<gtk::Switch>()
        || widget.is::<gtk::DropDown>()
        || widget.is::<gtk::Text>()
        || widget.is::<gtk::TextView>()
        // There is nothing to use in an empty one.
        || widget
            .downcast_ref::<gtk::ListView>()
            .and_then(gtk::ListView::model)
            .is_some_and(|rows| rows.n_items() > 0)
        || widget
            .downcast_ref::<gtk::ListBoxRow>()
            .is_some_and(gtk::ListBoxRow::is_activatable);
    control && widget.can_target()
}

/// The fields of a row have the title of the row.
fn belongs_to_named_row(widget: &gtk::Widget) -> bool {
    let row = widget.ancestor(adw::PreferencesRow::static_type());
    let row = row.and_downcast::<adw::PreferencesRow>();
    let search = widget.ancestor(gtk::SearchEntry::static_type());
    row.is_some_and(|row| !row.title().is_empty())
        || search.is_some_and(|own| {
            own.tooltip_text().is_some()
                || gtk::test_accessible_has_property(&own, gtk::AccessibleProperty::Label)
        })
}

/// The outermost list, inside of which the arrows move the focus.
fn list_of(widget: &gtk::Widget) -> Option<gtk::Widget> {
    let is_list = |widget: &gtk::Widget| {
        widget.is::<gtk::ListView>() || widget.is::<gtk::ListBox>() || widget.is::<gtk::FlowBox>()
    };
    let mut list = None;
    let mut next = Some(widget.clone());
    while let Some(widget) = next {
        next = widget.parent();
        list = Some(widget).filter(is_list).or(list);
    }
    list
}

fn is_reached(list: &gtk::Widget, reached: &[gtk::Widget]) -> bool {
    reached
        .iter()
        .any(|own| own == list || own.is_ancestor(list))
}

/// In a group of buttons only one is reached with Tab, and the arrows do the rest.
fn is_of_a_reached_group(widget: &gtk::Widget, reached: &[gtk::Widget]) -> bool {
    let parent = widget.parent();
    widget.is::<gtk::ToggleButton>()
        && reached
            .iter()
            .any(|own| own.is::<gtk::ToggleButton>() && own.parent() == parent)
}

/// Puts zeros in the times, the dates and the durations.
fn without_times(text: &str) -> String {
    // The times of a PWM signal are what somebody asked for, and do not change.
    if text.contains("Hz, ") && text.ends_with(" %)") {
        return text.into();
    }
    let words: Vec<_> = text.split_inclusive([' ', '\n']).collect();
    let mut steady = String::new();
    for (position, word) in words.iter().enumerate() {
        let digits = word.bytes().filter(u8::is_ascii_digit).count();
        let letters = word.chars().any(char::is_alphabetic);
        // The number of a 1-Wire device can have only digits.
        let is_device = matches!(word.trim_end().split_once('-'), Some((own, number))
            if own.len() == 2 && number.len() == 12);
        let is_time = digits >= 4 && word.contains(':')
            || digits >= 8 && word.contains('-')
            || digits >= 6 && word.matches('/').count() == 2;
        let unit = words.get(position + 1).map(|next| {
            let next = next.trim_end();
            next.trim_end_matches(['.', ','])
        });
        let is_number = word.trim_end().parse::<f64>().is_ok();
        if is_number && matches!(unit, Some("s" | "ms")) {
            steady += "0 ";
        } else if is_time && !letters && !is_device {
            steady += &word.replace(|c: char| c.is_ascii_digit(), "0");
        } else {
            steady += word;
        }
    }
    steady
}

fn texts_in(widget: &gtk::Widget) -> Vec<String> {
    let mut parts = Vec::new();
    collect(widget, &mut parts);
    parts.iter().filter_map(text_of).collect()
}

fn is_target(widget: &gtk::Widget) -> bool {
    let row = widget.downcast_ref::<adw::ActionRow>();
    widget.is::<gtk::Button>()
        || widget.is::<gtk::CheckButton>()
        || widget.is::<adw::ExpanderRow>()
        || widget.is::<gtk::Expander>()
        || row.is_some_and(|row| row.is_activatable())
        || widget
            .parent()
            .is_some_and(|parent| parent.is::<gtk::ListView>())
}

fn text_of(widget: &gtk::Widget) -> Option<String> {
    let label = widget.downcast_ref::<gtk::Label>()?;
    Some(label.text().into()).filter(|text: &String| !text.is_empty())
}

fn collect(widget: &gtk::Widget, found: &mut Vec<gtk::Widget>) {
    if !widget.is_mapped() || !widget.is_child_visible() {
        return;
    }
    found.push(widget.clone());
    let mut child = widget.first_child();
    while let Some(widget) = child {
        collect(&widget, found);
        child = widget.next_sibling();
    }
}

/// One turn of the interface, or a short wait if it has nothing to do.
fn turn() {
    let timer = glib::timeout_add_local_once(Duration::from_millis(10), || {});
    glib::MainContext::default().iteration(true);
    if let Some(source) = glib::MainContext::default().find_source_by_id(&timer) {
        source.destroy();
    }
}
