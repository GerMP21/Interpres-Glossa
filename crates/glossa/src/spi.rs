// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! SPI: a guided copy of a flash memory, and free transfers. Nothing here erases or
//! programs a memory by itself.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

use adw::prelude::*;
use gtk::glib;
use interpres_client::{
    ApiError, CapacitySource, ErrorCode, FlashComparison, FlashDump, FlashDumpRequest,
    FlashIdentity, FlashProgress, FlashSettings, SfdpState, SpiTransferRequest,
};
use interpres_common::command;

use crate::{
    bus_page::BusPage,
    console::{Console, Described, Field, Kind, Operation, Value},
    log::hex,
    text::{self, fill, gettext, ngettext},
    widgets::{
        action_button, announce_changes, ask, check_button, column, focus_new, note, scrolled,
        switcher, when_pressed,
    },
};

/// Of one transfer. What the bridge allows is checked by the daemon.
const LONGEST_READ: u32 = 4096;
/// What can be chosen, in Hz. The first one is the clock of the bridge.
const CLOCKS: [u32; 5] = [0, 100_000, 400_000, 1_000_000, 10_000_000];
/// Capacities of a memory that does not say its own, as powers of 2: 64 KiB to 256 MiB.
const CAPACITIES: std::ops::RangeInclusive<u32> = 16..=28;
const POLL: Duration = Duration::from_millis(300);
/// Before this there is not enough progress to say how long the rest takes.
const ENOUGH: Duration = Duration::from_secs(5);

/// A copy, for the person who has to decide whether to trust it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Quality {
    Verified,
    /// It was only read once.
    Unverified,
    /// Two readings were different.
    Unreliable,
    Partial,
}

/// How much a copy can be trusted.
#[must_use]
pub fn quality(dump: &FlashDump) -> Quality {
    match dump.comparison {
        _ if !dump.is_complete() => Quality::Partial,
        FlashComparison::Identical => Quality::Verified,
        FlashComparison::Different => Quality::Unreliable,
        FlashComparison::NotDone => Quality::Unverified,
    }
}

impl Quality {
    fn title(self) -> String {
        match self {
            Self::Verified => gettext("Verified copy"),
            Self::Unverified => gettext("Copy without verification"),
            Self::Unreliable => gettext("UNRELIABLE copy"),
            Self::Partial => gettext("PARTIAL copy"),
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Self::Verified => "object-select-symbolic",
            _ => "dialog-warning-symbolic",
        }
    }

    fn explanation(self, dump: &FlashDump) -> String {
        match self {
            Self::Verified => gettext("The memory was read twice, and both readings are the same."),
            Self::Unverified => gettext(
                "A bad contact may have changed something. Copy it again with the comparison.",
            ),
            Self::Unreliable => fill(
                &gettext(
                    "The two readings are different in {n} bytes, from address {address} on. Do \
                     not use this copy. Check the clip and that nothing else uses the memory, and \
                     copy it again.",
                ),
                &[
                    ("n", &dump.different_bytes.to_string()),
                    ("address", &format!("{:X}", dump.first_difference)),
                ],
            ),
            Self::Partial => fill(
                &gettext(
                    "Only the first {valid} of {all} bytes are in the file. Check the clip and \
                     copy it again.",
                ),
                &[
                    ("valid", &dump.valid_bytes.to_string()),
                    ("all", &dump.capacity.to_string()),
                ],
            ),
        }
    }
}

/// How long the rest of a copy takes, if the past is enough to say it.
#[must_use]
pub fn remaining(done: u64, total: u64, elapsed: Duration) -> Option<Duration> {
    // At least one part in fifty.
    if done == 0 || elapsed < ENOUGH || done.saturating_mul(50) < total {
        return None;
    }
    #[allow(clippy::cast_precision_loss, reason = "it is an estimate")]
    let rest = total.saturating_sub(done) as f64 / done as f64;
    Some(elapsed.mul_f64(rest))
}

fn size(bytes: u64) -> String {
    if bytes >= 1 << 20 && bytes.is_multiple_of(1 << 20) {
        format!("{} MiB", bytes >> 20)
    } else if bytes >= 1 << 10 && bytes.is_multiple_of(1 << 10) {
        format!("{} KiB", bytes >> 10)
    } else {
        format!("{bytes} B")
    }
}

fn clock_name(hz: u32) -> String {
    match hz {
        0 => gettext("The one of the bridge"),
        1_000_000.. => format!("{} MHz", hz / 1_000_000),
        _ => format!("{} kHz", hz / 1000),
    }
}

struct View {
    page: glib::WeakRef<BusPage>,
    clock: adw::ComboRow,
    mode: adw::ComboRow,
    cs_high: adw::SwitchRow,
    /// Voltage for which the user measured the signals of the bridge.
    signals: Cell<Option<u32>>,
    help: gtk::Label,
    chip: adw::PreferencesGroup,
    rows: RefCell<Vec<adw::ActionRow>>,
    capacity: adw::ComboRow,
    twice: gtk::CheckButton,
    identify: gtk::Button,
    copy: gtk::Button,
    identity: RefCell<Option<FlashIdentity>>,
    working: gtk::Box,
    bar: gtk::ProgressBar,
    stage: gtk::Label,
    stop: gtk::Button,
    result: adw::PreferencesGroup,
    quality: adw::ActionRow,
    symbol: gtk::Image,
    file: adw::ActionRow,
    hash: gtk::Label,
    announced: gtk::Label,
}

/// Fills the page of a bus.
#[must_use]
pub fn view(page: &BusPage) -> gtk::Widget {
    let stack = gtk::Stack::builder().vhomogeneous(false).build();
    let content = column();
    let experimental = note("");
    experimental.add_css_class("warning");
    content.append(&experimental);
    show_experimental(page, &experimental);
    let memory = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let free = gtk::Box::new(gtk::Orientation::Vertical, 12);
    stack.add_named(&memory, Some("memory"));
    stack.add_named(&free, Some("console"));
    let pages = [
        ("memory", gettext("Copy a memory")),
        ("console", gettext("Console")),
    ];
    content.append(&switcher(&stack, &pages));
    content.append(&stack);

    let view = Rc::new(View::new(page, &memory));
    view.connect();
    view.show_chip();
    add_console(&view, &free);
    page.keep(view);
    scrolled(&content).upcast()
}

/// Says it before anything is done, and not only in the list of bridges.
fn show_experimental(page: &BusPage, label: &gtk::Label) {
    let label = label.clone();
    page.lease().daemon().follow(page, move |page, state| {
        let equipment = state.equipment();
        let bridge = equipment.and_then(|equipment| equipment.bridge_of(page.lease().bus()));
        // While it is away, what was said is still true.
        let Some(bridge) = bridge else { return };
        let experimental = bridge
            .limits
            .iter()
            .any(|limit| limit.name == "experimental");
        label.set_visible(experimental);
        label.set_label(&gettext(
            "Experimental bridge. Nobody has tested it on our bench: do not trust its results \
             without another tool.",
        ));
    });
}

fn combo(title: &str, names: &[String]) -> adw::ComboRow {
    let names: Vec<_> = names.iter().map(String::as_str).collect();
    adw::ComboRow::builder()
        .title(title)
        .model(&gtk::StringList::new(&names))
        .build()
}

fn property(title: &str, value: &str) -> adw::ActionRow {
    adw::ActionRow::builder()
        .use_markup(false)
        .title(title)
        .subtitle(value)
        .subtitle_selectable(true)
        .css_classes(["property"])
        .build()
}

/// A number that somebody compares: without the hyphens that GTK adds when it breaks a
/// line, since they are not part of it.
fn exact(text: &str) -> gtk::Label {
    let label = note(text);
    let attributes = gtk::pango::AttrList::new();
    attributes.insert(gtk::pango::AttrInt::new_insert_hyphens(false));
    label.set_attributes(Some(&attributes));
    label.set_selectable(true);
    label.set_visible(true);
    label.set_margin_top(12);
    label.add_css_class("monospace");
    label
}

impl View {
    fn new(page: &BusPage, root: &gtk::Box) -> Self {
        let settings = adw::PreferencesGroup::builder()
            .title(gettext("Bus"))
            .build();
        let clock = combo(&gettext("Highest clock"), &CLOCKS.map(clock_name));
        let modes = [0, 1, 2, 3].map(|mode: u8| mode.to_string());
        let mode = combo(&gettext("Mode, only in the console"), &modes);
        let cs_high = adw::SwitchRow::builder()
            .title(gettext("Select with a high level, only in the console"))
            .build();
        settings.add(&clock);
        settings.add(&mode);
        settings.add(&cs_high);
        page.add_settings(&settings);

        let prepare = adw::PreferencesGroup::builder()
            .title(gettext("1. Prepare"))
            .build();
        for (title, text) in [
            (
                gettext("Turn the equipment off"),
                gettext(
                    "Disconnect its supply and its battery. If its processor works, both use the \
                     memory at the same time.",
                ),
            ),
            (
                gettext("Look for the voltage in the datasheet"),
                gettext(
                    "Many memories are of 3.3 V, but others are of 1.8 V, which these bridges \
                     destroy.",
                ),
            ),
            (
                gettext("Place the clip"),
                gettext(
                    "Pin 1 has a mark: 1 CS, 2 MISO, 3 WP, 4 GND, 5 MOSI, 6 CLK, 7 HOLD, 8 VCC. \
                     This is the usual order; check yours.",
                ),
            ),
        ] {
            let row = adw::ActionRow::builder()
                .use_markup(false)
                .title(title)
                .subtitle(text)
                .build();
            prepare.add(&row);
        }
        root.append(&prepare);

        let chip = adw::PreferencesGroup::builder()
            .title(gettext("2. Identify"))
            .description(gettext(
                "It only reads. The voltage must be declared before, and the system asks for a \
                 confirmation.",
            ))
            .build();
        let identify = action_button("system-search-symbolic", &gettext("Identify the memory"));
        let help = note("");
        root.append(&chip);
        root.append(&identify);
        root.append(&help);

        let copying = adw::PreferencesGroup::builder()
            .title(gettext("3. Copy"))
            .description(gettext(
                "If you open something else or close Glossa, the copy ends there. The screen can turn off.",
            ))
            .build();
        let mut capacities = vec![gettext("Choose it")];
        capacities.extend(CAPACITIES.map(|power| size(1 << power)));
        let capacity = combo(&gettext("Capacity in the datasheet"), &capacities);
        capacity.set_visible(false);
        copying.add(&capacity);
        let twice = check_button(&gettext("Read it twice and compare"));
        twice.set_active(true);
        let copy = action_button("document-save-symbolic", &gettext("Copy the memory"));
        for widget in [
            copying.upcast_ref::<gtk::Widget>(),
            twice.upcast_ref(),
            copy.upcast_ref(),
        ] {
            root.append(widget);
        }
        let working = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(12)
            .visible(false)
            .build();
        let bar = gtk::ProgressBar::new();
        let name = gettext("Progress of the copy");
        bar.update_property(&[gtk::accessible::Property::Label(&name)]);
        let stage = note("");
        let stop = action_button("process-stop-symbolic", &gettext("Stop the copy"));
        working.append(&bar);
        working.append(&stage);
        working.append(&stop);
        root.append(&working);

        let result = adw::PreferencesGroup::builder()
            .title(gettext("Result"))
            .visible(false)
            .build();
        let quality = adw::ActionRow::builder().use_markup(false).build();
        let symbol = gtk::Image::new();
        symbol.set_accessible_role(gtk::AccessibleRole::Presentation);
        quality.add_prefix(&symbol);
        let file = property(&gettext("File"), "");
        // It has the focus when a copy ends, which also scrolls to it.
        quality.set_focusable(true);
        result.add(&quality);
        result.add(&file);
        root.append(&result);
        let hash = exact("");
        result.add(&hash);
        // Only for screen readers: the rows are not announced.
        let announced = gtk::Label::new(None);
        announced.set_visible(false);
        announce_changes(&announced);
        root.append(&announced);
        Self {
            page: page.downgrade(),
            clock,
            mode,
            cs_high,
            signals: Cell::default(),
            help,
            chip,
            rows: RefCell::default(),
            capacity,
            twice,
            identify,
            copy,
            identity: RefCell::default(),
            working,
            bar,
            stage,
            stop,
            result,
            quality,
            symbol,
            file,
            hash,
            announced,
        }
    }

    fn connect(self: &Rc<Self>) {
        when_pressed(&self.identify, self, async |view| {
            view.copy.set_sensitive(false);
            view.identify_memory().await;
            view.show_chip();
            if view.copy.is_sensitive() {
                focus_new(&view.copy);
            }
        });
        let view = Rc::downgrade(self);
        self.capacity.connect_selected_notify(move |_| {
            if let Some(view) = view.upgrade() {
                view.allow_copy();
            }
        });
        // Not `when_pressed`, which would let it be pressed again without a memory.
        let view = Rc::downgrade(self);
        self.copy.connect_clicked(move |_| {
            let Some(view) = view.upgrade() else { return };
            glib::spawn_future_local(async move {
                view.identify.set_sensitive(false);
                view.copy.set_sensitive(false);
                view.copy_memory().await;
                view.working.set_visible(false);
                view.identify.set_sensitive(true);
                view.allow_copy();
            });
        });
        when_pressed(&self.stop, self, async |view| {
            let Some(page) = view.page.upgrade() else {
                return;
            };
            let bus = page.lease().bus().to_owned();
            let daemon = page.lease().daemon();
            let stopped = daemon.call(|client| async move { client.flash_stop(&bus).await });
            page.report(stopped.await);
        });
    }

    fn clock_hz(&self) -> u32 {
        let chosen = usize::try_from(self.clock.selected()).unwrap_or_default();
        CLOCKS.get(chosen).copied().unwrap_or_default()
    }

    /// Capacity that the user chose, or 0.
    fn declared_capacity(&self) -> u64 {
        match self.capacity.selected() {
            place if self.capacity.is_visible() && place > 0 => {
                1 << (CAPACITIES.start() + place - 1)
            }
            _ => 0,
        }
    }

    fn signals_checked(&self, page: &BusPage) -> bool {
        let voltage = page.lease().voltage().map(|check| check.declared_mv);
        voltage.is_some() && self.signals.get() == voltage
    }

    /// Does something that needs the bus and a declared voltage. If the bridge can
    /// drive more than that, it asks and does it with the answer. Returns nothing if
    /// the user decided not to.
    async fn with_signals<T>(
        &self,
        page: &BusPage,
        action: impl AsyncFn(bool) -> Result<T, ApiError>,
    ) -> Result<Option<T>, ApiError> {
        page.lease().take().await?;
        if !page.ensure_voltage().await? {
            return Ok(None);
        }
        match action(self.signals_checked(page)).await {
            // Nothing was sent, so this is a question and not a second attempt.
            Err(error) if error.code == ErrorCode::ConfirmationRequired => {
                let answer = ask(
                    page,
                    &gettext("Did you measure the signals?"),
                    &gettext(
                        "Some of these programmers drive their signals at 5 V, even at 3.3 V of \
                         supply, and that can destroy the chip. Without a chip, measure CS, CLK \
                         and MOSI with a multimeter.",
                    ),
                    &gettext("They are right for the chip"),
                )
                .await;
                if !answer {
                    return Ok(None);
                }
                self.signals
                    .set(page.lease().voltage().map(|check| check.declared_mv));
                action(true).await.map(Some)
            }
            done => done.map(Some),
        }
    }

    async fn identify_memory(&self) {
        let Some(page) = self.page.upgrade() else {
            return;
        };
        self.result.set_visible(false);
        self.help.set_visible(false);
        self.identity.replace(None);
        let bus = page.lease().bus().to_owned();
        let clock_hz = self.clock_hz();
        let done = self
            .with_signals(&page, async |signals_checked| {
                let bus = bus.clone();
                let settings = FlashSettings {
                    clock_hz,
                    signals_checked,
                };
                let daemon = page.lease().daemon();
                daemon
                    .call(|client| async move { client.flash_identify(&bus, &settings).await })
                    .await
            })
            .await;
        if done
            .as_ref()
            .is_err_and(|e| e.code == ErrorCode::NoResponse)
        {
            self.help.set_label(&gettext(
                "Nothing answered. Check in this order: that the clip touches the eight pins, \
                 that pin 1 is where it must be, that the memory has voltage between VCC and GND, \
                 and that the equipment is off. The memory is not necessarily faulty.",
            ));
            self.help.set_visible(true);
        }
        if let Some(Some(identity)) = page.report(done) {
            self.identity.replace(Some(identity));
        }
    }

    /// Shows what is known about the memory, and what can be done with it.
    fn show_chip(&self) {
        for row in self.rows.borrow_mut().drain(..) {
            self.chip.remove(&row);
        }
        let identity = self.identity.borrow();
        self.capacity.set_selected(0);
        self.capacity
            .set_visible(identity.as_ref().is_some_and(|own| own.capacity == 0));
        if let Some(identity) = &*identity {
            let known = |text: &str| match text {
                "" => gettext("Not known"),
                text => text.to_owned(),
            };
            let capacity = match identity.capacity {
                0 => gettext("Not known. Choose the one of its datasheet, below."),
                capacity => {
                    let source = match identity.capacity_source {
                        CapacitySource::Sfdp => gettext("the memory says it"),
                        CapacitySource::Datasheet => gettext("from its datasheet"),
                        CapacitySource::User | CapacitySource::Unknown => String::new(),
                    };
                    format!("{}, {source}", size(capacity))
                }
            };
            let mut rows = vec![
                property(&gettext("Manufacturer"), &known(&identity.manufacturer)),
                property(&gettext("Memory"), &known(&identity.name)),
                property(&gettext("Capacity"), &capacity),
                property("JEDEC ID", &hex(&identity.jedec_id)),
            ];
            let mut warn = |text: String| rows.push(property(&gettext("Attention"), &text));
            if identity.sfdp == SfdpState::Damaged {
                warn(gettext(
                    "What the memory says about itself is not valid, so it was not used. It may be \
                     a bad contact.",
                ));
            }
            if identity.busy {
                warn(gettext(
                    "It is erasing or programming, so another chip is using it. Turn the \
                     equipment off.",
                ));
            }
            if identity.capacity > 0 && identity.read_command == 0 {
                warn(gettext(
                    "It does not say how to read all of it, so it cannot be copied.",
                ));
            }
            for row in rows {
                self.chip.add(&row);
                self.rows.borrow_mut().push(row);
            }
        }
        drop(identity);
        self.allow_copy();
    }

    fn allow_copy(&self) {
        let allowed = self.identity.borrow().as_ref().is_some_and(|identity| {
            if identity.capacity == 0 {
                self.declared_capacity() > 0
            } else {
                identity.read_command != 0
            }
        });
        self.copy
            .set_sensitive(allowed && !self.working.is_visible());
    }

    async fn copy_memory(self: &Rc<Self>) {
        let Some(page) = self.page.upgrade() else {
            return;
        };
        self.result.set_visible(false);
        // They must not keep the page: if it is closed, the bus is given back and the
        // daemon ends the copy.
        let (daemon, bus) = (page.lease().daemon().clone(), page.lease().bus().to_owned());
        let (clock_hz, capacity) = (self.clock_hz(), self.declared_capacity());
        let once = !self.twice.is_active();
        // The voltage can have been forgotten, if the bridge was away.
        let ready = async {
            page.lease().take().await?;
            page.ensure_voltage().await
        };
        if page.report(ready.await) != Some(true) {
            return;
        }
        let request = FlashDumpRequest {
            settings: FlashSettings {
                clock_hz,
                signals_checked: self.signals_checked(&page),
            },
            capacity,
            once,
        };
        let awake = StayAwake::new(&page);
        drop(page);
        self.show_progress(FlashProgress::default(), once, None);
        self.working.set_visible(true);
        focus_new(&self.stop);
        let polling = {
            let (view, daemon, bus) = (Rc::downgrade(self), daemon.clone(), bus.clone());
            glib::spawn_future_local(async move {
                let mut started = None;
                loop {
                    glib::timeout_future(POLL).await;
                    let bus = bus.clone();
                    let asked =
                        daemon.call(|client| async move { client.flash_progress(&bus).await });
                    let Ok(progress) = asked.await else { continue };
                    let Some(view) = view.upgrade() else { return };
                    if progress.read > 0 {
                        started.get_or_insert_with(Instant::now);
                    }
                    let elapsed = started.map(|started: Instant| started.elapsed());
                    view.show_progress(progress, once, elapsed);
                }
            })
        };
        let done = daemon
            .call(|client| async move { client.flash_dump(&bus, &request).await })
            .await;
        polling.abort();
        drop(awake);
        if let Some(page) = self.page.upgrade()
            && let Some(dump) = page.report(done)
        {
            self.show_result(&dump);
        }
    }

    fn show_progress(&self, progress: FlashProgress, once: bool, elapsed: Option<Duration>) {
        // There is no capacity until the memory answers.
        if progress.capacity == 0 {
            self.bar.set_fraction(0.0);
            self.stage.set_visible(true);
            self.stage
                .set_label(&gettext("Waiting for the confirmation and for the memory…"));
            return;
        }
        let comparing = progress.compared > 0;
        let done = if comparing {
            progress.compared
        } else {
            progress.read
        };
        let text = if comparing {
            gettext("Comparing: {percent} %, {done} of {all} bytes")
        } else {
            gettext("Reading: {percent} %, {done} of {all} bytes")
        };
        let percent = done.saturating_mul(100) / progress.capacity;
        let mut text = fill(
            &text,
            &[
                ("percent", &percent.to_string()),
                ("done", &done.to_string()),
                ("all", &progress.capacity.to_string()),
            ],
        );
        let whole = progress.read + progress.compared;
        let total = progress.capacity * if once { 1 } else { 2 };
        #[allow(clippy::cast_precision_loss, reason = "it is only drawn")]
        self.bar.set_fraction(whole as f64 / total as f64);
        if let Some(rest) = elapsed.and_then(|elapsed| remaining(whole, total, elapsed)) {
            let minutes = usize::try_from(rest.as_secs().div_ceil(60)).unwrap_or(usize::MAX);
            let left = ngettext(
                "About {n} minute left",
                "About {n} minutes left",
                minutes.max(1),
            );
            text = format!("{text}\n{left}");
        }
        self.stage.set_label(&text);
    }

    fn show_result(&self, dump: &FlashDump) {
        let quality = quality(dump);
        let mut text = quality.explanation(dump);
        if dump.capacity_source == CapacitySource::User {
            text += "\n";
            text += &fill(
                &gettext(
                    "You chose {size}. If the memory has another capacity, the copy is wrong.",
                ),
                &[("size", &size(dump.capacity))],
            );
        }
        if !dump.problem.is_empty() {
            text = format!("{text}\n{}. {}", dump.problem, dump.action);
        }
        self.quality.set_title(&quality.title());
        self.quality.set_subtitle(&text);
        self.symbol.set_icon_name(Some(quality.icon()));
        for (class, own) in [
            ("success", quality == Quality::Verified),
            ("warning", quality == Quality::Unverified),
            (
                "error",
                matches!(quality, Quality::Unreliable | Quality::Partial),
            ),
        ] {
            if own {
                self.symbol.add_css_class(class);
            } else {
                self.symbol.remove_css_class(class);
            }
        }
        let place = fill(
            &gettext("{file} of the session {session}. Export it in Sessions."),
            &[("file", &dump.file), ("session", &dump.session)],
        );
        self.file.set_subtitle(&place);
        self.hash.set_label(&format!("SHA-256\n{}", dump.sha256));
        self.result.set_visible(true);
        focus_new(&self.quality);
        self.announced
            .set_label(&format!("{}. {text}", quality.title()));
    }
}

/// Asks the system not to suspend while this exists. The screen can turn off.
struct StayAwake(Option<(gtk::Application, u32)>);

impl StayAwake {
    fn new(page: &BusPage) -> Self {
        let window = page.root().and_downcast::<gtk::Window>();
        let application = window.as_ref().and_then(GtkWindowExt::application);
        Self(application.map(|application| {
            let reason = gettext("A memory is being copied");
            let flags = gtk::ApplicationInhibitFlags::SUSPEND;
            let cookie = application.inhibit(window.as_ref(), flags, Some(&reason));
            (application, cookie)
        }))
    }
}

impl Drop for StayAwake {
    fn drop(&mut self) {
        // 0 means that the system did not accept it.
        if let Some((application, cookie)) = self.0.take().filter(|(_, cookie)| *cookie != 0) {
            application.uninhibit(cookie);
        }
    }
}

fn add_console(view: &Rc<View>, root: &gtk::Box) {
    root.append(&note(&gettext(
        "It sends what you write, and shows what arrives at the same time. A chip can take any \
         byte as an order to write or erase, and SPI does not say whether a chip answered.",
    )));
    let fields = vec![
        Field {
            label: gettext("Bytes to send, hexadecimal"),
            kind: Kind::Bytes,
            optional: false,
            initial: "",
        },
        Field {
            label: gettext("Then read, how many bytes, optional"),
            kind: Kind::Count(LONGEST_READ),
            optional: true,
            initial: "",
        },
    ];
    let operations = vec![Operation {
        name: gettext("Transfer"),
        button: gettext("Send to the chip"),
        writes: true,
        fields: vec![0, 1],
    }];
    let result = note("");
    result.set_selectable(true);
    result.add_css_class("monospace");
    announce_changes(&result);
    let (described, owner, shown) = (Rc::downgrade(view), Rc::downgrade(view), result.clone());
    let console = Console::new(
        fields,
        operations,
        Box::new(move |_, values| {
            let view = described.upgrade();
            view.map_or_else(
                || Described {
                    text: String::new(),
                    command: String::new(),
                },
                |view| view.describe(values),
            )
        }),
        Box::new(move |_, values| {
            let (view, shown) = (owner.clone(), shown.clone());
            glib::spawn_future_local(async move {
                let view = view.upgrade()?;
                let page = view.page.upgrade()?;
                shown.set_visible(false);
                let result = view.transfer(&page, &values).await;
                let past = match &result {
                    Ok(text) => text.clone().map(Ok),
                    Err(error) => {
                        let title = text::error(error.code).0;
                        Some(Err(format!("{title}. {}", error.message)))
                    }
                };
                if let Some(text) = page.report(result).flatten() {
                    shown.set_label(&text);
                    shown.set_visible(true);
                }
                past
            })
        }),
    );
    root.append(&console.root);
    root.append(&result);
    root.append(&console.history);
    // The command line says them.
    let weak = Rc::downgrade(&console);
    let check = move || {
        if let Some(console) = weak.upgrade() {
            console.check();
        }
    };
    let again = check.clone();
    view.clock.connect_selected_notify(move |_| again());
    let again = check.clone();
    view.mode.connect_selected_notify(move |_| again());
    view.cs_high.connect_active_notify(move |_| check());
    if let Some(page) = view.page.upgrade() {
        page.keep(console);
    }
}

impl View {
    /// What the form says, and how many bytes are read at the end.
    fn request(&self, values: &[Value], signals_checked: bool) -> (SpiTransferRequest, usize) {
        let mut data = match values.first() {
            Some(Value::Bytes(bytes)) => bytes.clone(),
            _ => unreachable!("the form checks it"),
        };
        let read = match values.get(1) {
            Some(Value::Count(count)) => *count as usize,
            _ => 0,
        };
        data.resize(data.len() + read, 0xff);
        let request = SpiTransferRequest {
            data,
            mode: u8::try_from(self.mode.selected()).unwrap_or_default(),
            clock_hz: self.clock_hz(),
            cs_high: self.cs_high.is_active(),
            signals_checked,
        };
        (request, read)
    }

    fn describe(&self, values: &[Value]) -> Described {
        let (request, read) = self.request(values, false);
        let sent = &request.data[..request.data.len() - read];
        let mode = request.mode.to_string();
        let mut text = fill(
            &gettext("Send {bytes} in mode {mode}"),
            &[("bytes", &hex(sent)), ("mode", &mode)],
        );
        if read > 0 {
            let more = gettext("then read bytes: {n}");
            text = format!("{text}, {}", fill(&more, &[("n", &read.to_string())]));
        }
        let command = self.page.upgrade().map(|page| {
            let voltage = page.lease().voltage().map(|check| check.declared_mv);
            command::spi_transfer(page.lease().bus(), &request, read, voltage)
        });
        Described {
            text,
            command: command.unwrap_or_default(),
        }
    }

    async fn transfer(&self, page: &BusPage, values: &[Value]) -> Result<Option<String>, ApiError> {
        let bus = page.lease().bus().to_owned();
        let read = self.request(values, false).1;
        let done = self
            .with_signals(page, async |signals_checked| {
                let (bus, request) = (bus.clone(), self.request(values, signals_checked).0);
                let daemon = page.lease().daemon();
                daemon
                    .call(|client| async move { client.spi_transfer(&bus, &request).await })
                    .await
            })
            .await?;
        Ok(done.map(|answer| {
            // While it sends, what arrives rarely means something.
            let start = if read > 0 {
                answer.data.len().saturating_sub(read)
            } else {
                0
            };
            let arrived = &answer.data[start..];
            let mut text = fill(&gettext("Received: {bytes}"), &[("bytes", &hex(arrived))]);
            if [0x00, 0xff]
                .iter()
                .any(|own| arrived.iter().all(|byte| byte == own))
            {
                text += "\n";
                text += &gettext("All the bits are the same, as if nothing had answered.");
            }
            text
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rest_is_only_said_with_enough_progress() {
        let seconds = Duration::from_secs;
        assert_eq!(remaining(0, 100, seconds(60)), None);
        assert_eq!(remaining(50, 100, seconds(1)), None);
        assert_eq!(remaining(1, 100, seconds(60)), None);
        assert_eq!(remaining(25, 100, seconds(60)), Some(seconds(180)));
        assert_eq!(remaining(100, 100, seconds(60)), Some(seconds(0)));
    }

    #[test]
    fn sizes_are_exact() {
        assert_eq!(size(8 << 20), "8 MiB");
        assert_eq!(size(512 << 10), "512 KiB");
        assert_eq!(size(1000), "1000 B");
        assert_eq!(size((1 << 20) + 1), "1048577 B");
    }
}
