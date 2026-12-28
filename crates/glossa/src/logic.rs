// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Logic analyzer: captures signals, shows them and decodes them.

use std::{
    cell::{Cell, RefCell},
    fs::File,
    io,
    rc::Rc,
    sync::{Arc, PoisonError, RwLock},
    time::{Duration, Instant},
};

use adw::prelude::*;
use gtk::{gio, glib};
use interpres_client::{
    ApiError, ErrorCode, LogicCapture, LogicCaptureRequest, LogicDevice, LogicLevel, UartParity,
};
use interpres_common::{
    capture::{Capture, Description, MANY_RATES, rate_text},
    decode::{Decoded, Settings, decode},
};
use interpres_decoders::logic::{Annotation, ENOUGH_SAMPLES, Problem};

use crate::{
    bus_page::BusPage,
    port::{FORMATS, PortForm},
    text::{fill, gettext, ngettext},
    wave::{
        Shared, Waveform,
        measure::time_text,
        summary::{MOST_BYTES, Summary},
    },
    widgets::{
        action_button, announce_changes, check_button, column, focus_new, note, scrolled,
        when_pressed,
    },
};

/// Offered for an analyzer that accepts any rate of a range.
const RATES: [u64; 9] = [
    20_000, 50_000, 100_000, 500_000, 1_000_000, 2_000_000, 4_000_000, 12_000_000, 24_000_000,
];
/// In milliseconds.
const TIMES: [u64; 7] = [1, 10, 100, 1000, 2000, 5000, 10_000];
/// Enough for I2C at 100 kHz, and small.
const USUAL_RATE: u64 = 1_000_000;
const USUAL_TIME: usize = 3;
/// How much of a capture can be from before its trigger, in percent.
const BEFORE: [u8; 6] = [0, 10, 25, 50, 75, 90];
/// How long to wait for a trigger, in seconds.
const WAITS: [u32; 5] = [10, 30, 60, 600, 3600];
const USUAL_WAIT: usize = 1;
/// The slowest rate that is offered of an analyzer that makes many.
const SLOWEST: u64 = 1000;
const POLL: Duration = Duration::from_millis(200);
/// Problems that have a row. The buttons go to all of them.
const MOST_ROWS: usize = 50;

/// What was captured, while the page exists.
struct Open {
    file: Rc<File>,
    description: Description,
}

/// What a capture waits for, if the analyzer can do it.
struct Trigger {
    group: adw::PreferencesGroup,
    row: adw::ExpanderRow,
    before: adw::ComboRow,
    wait: adw::ComboRow,
    levels: RefCell<Vec<(String, adw::ComboRow)>>,
}

impl Trigger {
    fn new() -> Self {
        let row = adw::ExpanderRow::builder()
            .title(gettext("Wait for some levels"))
            .subtitle(gettext(
                "The capture starts when all of them happen at once. They are levels, not \
                 changes: if they are already there, it starts now.",
            ))
            .show_enable_switch(true)
            .enable_expansion(false)
            .build();
        let before = combo(
            &gettext("From before that moment"),
            &BEFORE.map(|part| format!("{part} %")),
        );
        let waits = WAITS.map(|seconds| match seconds {
            0..60 => format!("{seconds} s"),
            60..3600 => format!("{} min", seconds / 60),
            _ => format!("{} h", seconds / 3600),
        });
        let wait = combo(&gettext("Wait at most"), &waits);
        wait.set_selected(u32::try_from(USUAL_WAIT).unwrap_or_default());
        row.add_row(&before);
        row.add_row(&wait);
        let group = adw::PreferencesGroup::builder().visible(false).build();
        group.add(&row);
        Self {
            group,
            row,
            before,
            wait,
            levels: RefCell::default(),
        }
    }

    fn show(&self, device: &LogicDevice) {
        for (_, row) in self.levels.take() {
            self.row.remove(&row);
        }
        self.group.set_visible(device.triggers);
        if !device.triggers {
            self.row.set_enable_expansion(false);
            return;
        }
        let choices = [gettext("Any"), gettext("Low"), gettext("High")];
        let levels = device.channels.iter().map(|name| {
            let title = fill(&gettext("Channel {name}"), &[("name", name)]);
            let row = combo(&title, &choices);
            self.row.add_row(&row);
            (name.clone(), row)
        });
        self.levels.replace(levels.collect());
    }

    fn is_wanted(&self) -> bool {
        self.group.is_visible() && self.row.enables_expansion()
    }

    /// The chosen levels.
    fn levels(&self) -> Vec<LogicLevel> {
        if !self.is_wanted() {
            return Vec::new();
        }
        let levels = self.levels.borrow();
        let chosen = levels.iter().filter(|(_, row)| row.selected() > 0);
        chosen
            .map(|(channel, row)| LogicLevel {
                channel: channel.clone(),
                high: row.selected() == 2,
            })
            .collect()
    }
}

struct View {
    page: glib::WeakRef<BusPage>,
    prepare: gtk::Button,
    settings: gtk::Box,
    group: adw::PreferencesGroup,
    rate: adw::ComboRow,
    time: adw::ComboRow,
    size: gtk::Label,
    channels: gtk::FlowBox,
    checks: RefCell<Vec<(String, gtk::CheckButton)>>,
    device: RefCell<LogicDevice>,
    trigger: Trigger,
    rates: RefCell<Vec<u64>>,
    start: gtk::Button,
    working: gtk::Box,
    bar: gtk::ProgressBar,
    stage: gtk::Label,
    stop: gtk::Button,
    result: gtk::Label,
    signals: gtk::Box,
    wave: Waveform,
    measured: gtk::Label,
    open: RefCell<Option<Open>>,
    protocol: adw::ComboRow,
    /// SCL and SDA, or clock, MOSI, MISO and CS, or the line of a serial port.
    lines: [adw::ComboRow; 7],
    mode: adw::ComboRow,
    port: Rc<PortForm>,
    decode: gtk::Button,
    found: gtk::Label,
    moves: gtk::Box,
    problems: gtk::ListBox,
    wrong: RefCell<Vec<Annotation>>,
    /// The problem that is shown.
    current: Cell<Option<usize>>,
}

/// The rates that can be chosen for an analyzer.
#[must_use]
pub fn rates(device: &LogicDevice) -> Vec<u64> {
    if device.rates_hz.len() > MANY_RATES {
        // One, two or five, and zeros.
        let is_round = |rate: &u64| {
            let zeros = rate.checked_ilog10().unwrap_or_default();
            [1, 2, 5].contains(&(rate / 10_u64.pow(zeros)))
                && rate.is_multiple_of(10_u64.pow(zeros))
                && *rate >= SLOWEST
        };
        return device.rates_hz.iter().copied().filter(is_round).collect();
    }
    if !device.rates_hz.is_empty() {
        return device.rates_hz.clone();
    }
    let fits = |rate: &u64| {
        (device.lowest_hz..=device.highest_hz).contains(rate)
            && (rate - device.lowest_hz).is_multiple_of(device.step_hz.max(1))
    };
    RATES.into_iter().filter(fits).collect()
}

/// Says why a capture is not whole, or nothing.
fn incomplete(capture: &LogicCapture) -> Option<String> {
    if capture.is_complete() {
        return None;
    }
    let text = gettext(
        "INCOMPLETE: it ends after {time}, and {n} samples are missing. The ones that are here \
         have no gaps.",
    );
    let missing = capture.requested.saturating_sub(capture.samples);
    let time = time_text(capture.samples as f64, capture.rate_hz.max(1));
    let mut text = fill(&text, &[("time", &time), ("n", &missing.to_string())]);
    if !capture.problem.is_empty() {
        let problem = capture.problem.trim_end_matches('.');
        text = format!("{text}\n{problem}. {}", capture.action);
    }
    Some(text)
}

fn problem_text(annotation: &Annotation) -> String {
    match annotation.problem {
        Some(Problem::NotAcknowledged) => gettext("Nobody answered"),
        Some(Problem::Parity) => gettext("Wrong parity"),
        Some(Problem::Framing) => gettext("There is no stop bit"),
        Some(Problem::Incomplete) => gettext("Incomplete message"),
        None => String::new(),
    }
}

/// The warnings of a result, in the language of the user.
fn warnings(decoded: &Decoded, shortest: Option<u64>) -> Vec<String> {
    let mut texts = Vec::new();
    if let Some(cycle) = shortest.filter(|cycle| *cycle < ENOUGH_SAMPLES) {
        texts.push(fill(
            &gettext(
                "NOT RELIABLE: a cycle has only {n} samples, and at least {least} are needed. \
                 Capture it again with a higher rate.",
            ),
            &[
                ("n", &cycle.to_string()),
                ("least", &ENOUGH_SAMPLES.to_string()),
            ],
        ));
    }
    if decoded.annotations.is_empty() {
        texts.push(gettext(
            "Nothing was found. Check the channels, the settings and that there was traffic.",
        ));
    }
    if decoded.truncated {
        texts.push(gettext(
            "There is too much for one screen, so the end is not decoded. Capture a shorter time.",
        ));
    }
    texts
}

fn combo(title: &str, names: &[String]) -> adw::ComboRow {
    let names: Vec<_> = names.iter().map(String::as_str).collect();
    adw::ComboRow::builder()
        .title(title)
        .model(&gtk::StringList::new(&names))
        .build()
}

fn chosen(row: &adw::ComboRow) -> Option<String> {
    let item = row.selected_item().and_downcast::<gtk::StringObject>();
    item.map(|item| item.string().into())
}

/// Fills the page of a bus.
#[must_use]
pub fn view(page: &BusPage) -> gtk::Widget {
    let content = column();
    let view = Rc::new(View::new(page, &content));
    view.connect();
    view.show_protocol();
    page.keep(view);
    scrolled(&content).upcast()
}

impl View {
    #[allow(clippy::too_many_lines, reason = "it is a list of widgets")]
    fn new(page: &BusPage, root: &gtk::Box) -> Self {
        let group = adw::PreferencesGroup::builder()
            .title(gettext("Capture"))
            .description(gettext(
                "The analyzer only listens. Too much voltage destroys it: an FX2 accepts 3.3 V \
                 or 5 V, and a Raspberry Pi Pico only 3.3 V. Connect GND first.",
            ))
            .build();
        root.append(&group);
        let prepare = action_button("system-search-symbolic", &gettext("Prepare the analyzer"));
        root.append(&prepare);
        let settings = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(12)
            .visible(false)
            .build();
        let rate = combo(&gettext("Samples per second"), &[]);
        rate.set_subtitle(&gettext(
            "At least four times the clock of the signal, and ten times is better",
        ));
        let times = TIMES.map(|time| time_text(time as f64, 1000));
        let time = combo(&gettext("Time"), &times);
        time.set_selected(u32::try_from(USUAL_TIME).unwrap_or_default());
        let options = adw::PreferencesGroup::new();
        options.add(&rate);
        options.add(&time);
        let size = note("");
        let channels = gtk::FlowBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .max_children_per_line(8)
            .min_children_per_line(2)
            .homogeneous(true)
            .build();
        channels.update_property(&[gtk::accessible::Property::Label(&gettext("Channels"))]);
        let start = action_button("media-record-symbolic", &gettext("Capture"));
        let trigger = Trigger::new();
        for widget in [
            options.upcast_ref::<gtk::Widget>(),
            channels.upcast_ref(),
            trigger.group.upcast_ref(),
            size.upcast_ref(),
            start.upcast_ref(),
        ] {
            settings.append(widget);
        }
        root.append(&settings);

        let working = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(12)
            .visible(false)
            .build();
        let bar = gtk::ProgressBar::new();
        bar.update_property(&[gtk::accessible::Property::Label(&gettext(
            "Progress of the capture",
        ))]);
        let stage = note("");
        let stop = action_button("process-stop-symbolic", &gettext("Stop the capture"));
        working.append(&bar);
        working.append(&stage);
        working.append(&stop);
        root.append(&working);
        let result = note("");
        result.set_selectable(true);
        announce_changes(&result);
        root.append(&result);

        let signals = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(12)
            .visible(false)
            .build();
        root.append(&signals);
        let title = adw::PreferencesGroup::builder()
            .title(gettext("Signals"))
            .description(gettext(
                "Drag to move and pinch to zoom, or use Ctrl and the wheel. Tap to place the \
                 cursor. Keys: arrows, + and −, 0 for all, and Shift with the arrows for the \
                 cursor.",
            ))
            .build();
        signals.append(&title);
        let wave = Waveform::default();
        wave.update_property(&[gtk::accessible::Property::Label(&gettext(
            "Signals of the capture",
        ))]);
        let tools = gtk::Box::builder()
            .homogeneous(true)
            .css_classes(["linked"])
            .build();
        for (icon, name, times) in [
            ("zoom-out-symbolic", gettext("Smaller"), 0.5),
            ("zoom-fit-best-symbolic", gettext("Show all"), 0.0),
            ("zoom-in-symbolic", gettext("Larger"), 2.0),
        ] {
            let button = gtk::Button::builder()
                .icon_name(icon)
                .tooltip_text(&name)
                .build();
            button.update_property(&[gtk::accessible::Property::Label(&name)]);
            button.connect_clicked(glib::clone!(
                #[weak]
                wave,
                move |_| if times == 0.0 {
                    wave.fit();
                } else {
                    wave.zoom(times, None);
                }
            ));
            tools.append(&button);
        }
        let mut first: Option<gtk::ToggleButton> = None;
        for (place, name) in ["A", "B"].into_iter().enumerate() {
            let button = gtk::ToggleButton::builder().label(name).build();
            let about = fill(&gettext("Move the cursor {name}"), &[("name", name)]);
            button.set_tooltip_text(Some(&about));
            button.update_property(&[gtk::accessible::Property::Label(&about)]);
            button.set_group(first.as_ref());
            button.connect_toggled(glib::clone!(
                #[weak]
                wave,
                move |button| if button.is_active() {
                    wave.choose_cursor(place);
                }
            ));
            tools.append(&button);
            first.get_or_insert(button);
        }
        if let Some(first) = first {
            first.set_active(true);
        }
        signals.append(&tools);
        signals.append(&wave);
        let measured = note("");
        measured.set_selectable(true);
        signals.append(&measured);

        let decoding = adw::PreferencesGroup::builder()
            .title(gettext("Decode"))
            .build();
        let protocol = combo(
            &gettext("Protocol"),
            &["I2C", "SPI", "UART"].map(String::from),
        );
        decoding.add(&protocol);
        let line = |name: &str| combo(name, &[]);
        let lines = [
            line("SCL"),
            line("SDA"),
            line("CLK"),
            line("MOSI"),
            line("MISO"),
            line("CS"),
            line(&gettext("Line")),
        ];
        for row in &lines {
            decoding.add(row);
        }
        let mode = combo(
            &gettext("Mode"),
            &[0, 1, 2, 3].map(|mode: u8| mode.to_string()),
        );
        decoding.add(&mode);
        let port = PortForm::new(115_200, FORMATS);
        let decode = action_button("edit-find-symbolic", &gettext("Decode"));
        let found = note("");
        announce_changes(&found);
        let moves = gtk::Box::builder()
            .homogeneous(true)
            .css_classes(["linked"])
            .visible(false)
            .build();
        let problems = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .css_classes(["boxed-list"])
            .visible(false)
            .build();
        problems.update_property(&[gtk::accessible::Property::Label(&gettext("Problems"))]);
        for widget in [
            decoding.upcast_ref::<gtk::Widget>(),
            port.group.upcast_ref(),
            decode.upcast_ref(),
            found.upcast_ref(),
            moves.upcast_ref(),
            problems.upcast_ref(),
        ] {
            signals.append(widget);
        }
        Self {
            page: page.downgrade(),
            prepare,
            settings,
            group,
            rate,
            time,
            size,
            channels,
            checks: RefCell::default(),
            device: RefCell::default(),
            trigger,
            rates: RefCell::default(),
            start,
            working,
            bar,
            stage,
            stop,
            result,
            signals,
            wave,
            measured,
            open: RefCell::default(),
            protocol,
            lines,
            mode,
            port,
            decode,
            found,
            moves,
            problems,
            wrong: RefCell::default(),
            current: Cell::default(),
        }
    }

    fn connect(self: &Rc<Self>) {
        when_pressed(&self.prepare, self, async |view| view.describe().await);
        when_pressed(&self.start, self, async |view| {
            view.prepare.set_sensitive(false);
            view.settings.set_sensitive(false);
            view.capture().await;
            view.working.set_visible(false);
            view.settings.set_sensitive(true);
            view.prepare.set_sensitive(true);
        });
        when_pressed(&self.stop, self, async |view| {
            let Some(page) = view.page.upgrade() else {
                return;
            };
            let bus = page.lease().bus().to_owned();
            let daemon = page.lease().daemon();
            let stopped = daemon.call(|client| async move { client.logic_stop(&bus).await });
            page.report(stopped.await);
        });
        when_pressed(&self.decode, self, async |view| view.decode().await);
        for row in [&self.rate, &self.time] {
            let view = Rc::downgrade(self);
            row.connect_selected_notify(move |_| {
                if let Some(view) = view.upgrade() {
                    view.show_size();
                }
            });
        }
        let view = Rc::downgrade(self);
        self.protocol.connect_selected_notify(move |_| {
            if let Some(view) = view.upgrade() {
                view.show_protocol();
            }
        });
        let view = Rc::downgrade(self);
        self.wave.connect_changed(move || {
            if let Some(view) = view.upgrade() {
                let text = view.wave.measurement();
                view.measured.set_visible(!text.is_empty());
                view.measured.set_label(&text);
            }
        });
        for (icon, name, forward) in [
            ("go-previous-symbolic", gettext("Previous problem"), false),
            ("go-next-symbolic", gettext("Next problem"), true),
        ] {
            let button = gtk::Button::builder()
                .icon_name(icon)
                .tooltip_text(&name)
                .build();
            button.update_property(&[gtk::accessible::Property::Label(&name)]);
            let view = Rc::downgrade(self);
            button.connect_clicked(move |_| {
                let Some(view) = view.upgrade() else { return };
                let count = view.wrong.borrow().len().max(1);
                let next = match view.current.get() {
                    None if forward => 0,
                    None => count - 1,
                    Some(now) if forward => (now + 1) % count,
                    Some(now) => (now + count - 1) % count,
                };
                view.go_to(next);
            });
            self.moves.append(&button);
        }
    }

    async fn describe(self: &Rc<Self>) {
        let Some(page) = self.page.upgrade() else {
            return;
        };
        self.group.set_description(Some(&gettext(
            "Preparing it. The first time it receives its firmware, which takes some seconds.",
        )));
        let bus = page.lease().bus().to_owned();
        let done = async {
            page.lease().take().await?;
            let daemon = page.lease().daemon();
            daemon
                .call(|client| async move { client.logic_describe(&bus).await })
                .await
        };
        let device = page.report(done.await);
        self.settings.set_visible(device.is_some());
        let Some(device) = device else {
            self.group.set_description(Some(&gettext(
                "It did not answer. Check its cable, and that sigrok-cli and its firmware for fx2 \
                 are installed.",
            )));
            return;
        };
        let mut about = format!("{} · {}", device.model, device.program);
        if device.memory > 0 {
            about += "\n";
            about += &gettext(
                "Its channels 0 to 15 are the pins GP0 to GP15, only for 3.3 V. It sends the \
                 samples when the capture ends.",
            );
        }
        self.group.set_description(Some(&about));
        self.trigger.show(&device);
        let rates = rates(&device);
        let names: Vec<_> = rates.iter().map(|rate| rate_text(*rate)).collect();
        let names: Vec<_> = names.iter().map(String::as_str).collect();
        let usual = rates.iter().position(|rate| *rate == USUAL_RATE);
        self.rates.replace(rates);
        self.rate.set_model(Some(&gtk::StringList::new(&names)));
        self.rate
            .set_selected(usual.and_then(|usual| usual.try_into().ok()).unwrap_or(0));
        self.channels.remove_all();
        let mut checks = Vec::new();
        for name in &device.channels {
            let check = check_button(name);
            check.set_active(true);
            let view = Rc::downgrade(self);
            check.connect_toggled(move |_| {
                if let Some(view) = view.upgrade() {
                    view.show_size();
                }
            });
            self.channels.append(&check);
            checks.push((name.clone(), check));
        }
        self.checks.replace(checks);
        // The longest one that fits.
        let most = device.most_samples(&[]).unwrap_or(u64::MAX);
        let rate = self
            .rates
            .borrow()
            .get(self.rate.selected() as usize)
            .copied();
        let fits = |time: &u64| rate.unwrap_or_default().saturating_mul(*time) / 1000 <= most;
        let longest = TIMES.iter().rposition(fits).unwrap_or_default();
        let time = u32::try_from(longest.min(USUAL_TIME)).unwrap_or_default();
        self.time.set_selected(time);
        self.device.replace(device);
        self.show_size();
    }

    fn request(&self) -> LogicCaptureRequest {
        let place = |row: &adw::ComboRow| usize::try_from(row.selected()).unwrap_or(usize::MAX);
        let rate_hz = self.rates.borrow().get(place(&self.rate)).copied();
        let rate_hz = rate_hz.unwrap_or_default();
        let time = TIMES.get(place(&self.time)).copied().unwrap_or_default();
        let checks = self.checks.borrow();
        let wanted = checks.iter().filter(|(_, check)| check.is_active());
        LogicCaptureRequest {
            channels: wanted.map(|(name, _)| name.clone()).collect(),
            rate_hz,
            samples: rate_hz.saturating_mul(time) / 1000,
            trigger: self.trigger.levels(),
            before_percent: BEFORE
                .get(place(&self.trigger.before))
                .copied()
                .unwrap_or_default(),
            wait_seconds: WAITS
                .get(place(&self.trigger.wait))
                .copied()
                .unwrap_or_default(),
        }
    }

    fn show_size(&self) {
        let request = self.request();
        let samples = request.samples;
        let mut text = fill(
            &gettext("Samples of each channel: {n}"),
            &[("n", &samples.to_string())],
        );
        let unit = self.checks.borrow().len().div_ceil(8).max(1) as u64;
        if samples.saturating_mul(unit) > MOST_BYTES as u64 {
            text += "\n";
            text += &gettext("Glossa only shows the start of such a long capture.");
        }
        let most = self.device.borrow().most_samples(&request.channels);
        let too_many = most.filter(|most| samples > *most);
        if let Some(most) = too_many {
            text += "\n";
            text += &fill(
                &gettext(
                    "They do not fit in the analyzer. With these channels, at most {most}: choose \
                     less time or a lower rate.",
                ),
                &[("most", &most.to_string())],
            );
        }
        self.start.set_sensitive(too_many.is_none());
        self.size.set_label(&text);
        self.size.set_visible(true);
    }

    async fn capture(self: &Rc<Self>) {
        let Some(page) = self.page.upgrade() else {
            return;
        };
        self.result.set_visible(false);
        self.result.remove_css_class("error");
        let request = self.request();
        if request.channels.is_empty() {
            self.result
                .set_label(&gettext("Choose at least one channel."));
            self.result.set_visible(true);
            return;
        }
        if self.trigger.is_wanted() && request.trigger.is_empty() {
            self.result
                .set_label(&gettext("Choose the level of at least one channel."));
            self.result.set_visible(true);
            return;
        }
        let ready = async {
            page.lease().take().await?;
            page.ensure_voltage().await
        };
        if page.report(ready.await) != Some(true) {
            return;
        }
        // They must not keep the page: if it is closed, the daemon ends the capture.
        let daemon = page.lease().daemon().clone();
        let bus = page.lease().bus().to_owned();
        drop(page);
        self.bar.set_fraction(0.0);
        self.stage.set_visible(false);
        self.working.set_visible(true);
        self.stop.set_sensitive(true);
        focus_new(&self.stop);
        let polling = {
            let (view, daemon, bus) = (Rc::downgrade(self), daemon.clone(), bus.clone());
            glib::spawn_future_local(async move {
                let start = Instant::now();
                loop {
                    glib::timeout_future(POLL).await;
                    let bus = bus.clone();
                    let asked =
                        daemon.call(|client| async move { client.logic_progress(&bus).await });
                    let Ok(progress) = asked.await else { continue };
                    let Some(view) = view.upgrade() else { return };
                    if progress.requested > 0 && progress.captured == 0 {
                        // Not a percentage: nobody knows how much is left.
                        view.bar.pulse();
                        let text = gettext("Nothing arrived yet, after {n} s");
                        let seconds = start.elapsed().as_secs().to_string();
                        view.stage.set_label(&fill(&text, &[("n", &seconds)]));
                        view.stage.set_visible(true);
                    } else if progress.requested > 0 {
                        let part = progress.captured as f64 / progress.requested as f64;
                        view.bar.set_fraction(part);
                        let text = gettext("Captured: {done} of {all} samples");
                        let values = [
                            ("done", &*progress.captured.to_string()),
                            ("all", &*progress.requested.to_string()),
                        ];
                        view.stage.set_label(&fill(&text, &values));
                        view.stage.set_visible(true);
                    }
                }
            })
        };
        let done = daemon
            .call(|client| async move {
                let capture = client.logic_capture(&bus, &request).await?;
                if capture.file.is_empty() {
                    return Ok((capture, None));
                }
                let file = client.open_capture(&capture.session, &capture.file).await?;
                Ok((capture, Some(File::from(file))))
            })
            .await;
        polling.abort();
        self.stop.set_sensitive(false);
        let done = self.page.upgrade().and_then(|page| page.report(done));
        let Some((capture, file)) = done else { return };
        let place = fill(
            &gettext("{file} of the session {session}. Export it in Sessions."),
            &[("file", &capture.file), ("session", &capture.session)],
        );
        let mut text = Vec::new();
        if let Some(problem) = incomplete(&capture) {
            self.result.add_css_class("error");
            text.push(problem);
        }
        if let Some(file) = file {
            text.push(place);
            match self.load(file).await {
                Ok(true) => {}
                Ok(false) => text.push(gettext(
                    "It is too long for the memory, so only its start is shown. The file has all \
                     of it.",
                )),
                Err(error) => {
                    self.report_file(&error);
                    return;
                }
            }
        }
        self.result.set_label(&text.join("\n"));
        self.result.set_visible(true);
        focus_new(&self.wave);
    }

    fn report_file(&self, error: &io::Error) {
        if let Some(page) = self.page.upgrade() {
            let action = "The file stays in the session. Try with another program.";
            let message = format!("The capture cannot be shown: {error}");
            page.report::<()>(Err(ApiError::new(ErrorCode::Internal, message, action)));
        }
    }

    /// Reads a capture in another thread, and shows what there is meanwhile. Returns
    /// whether all of it fits.
    async fn load(self: &Rc<Self>, file: File) -> io::Result<bool> {
        self.stage.set_label(&gettext("Preparing the picture…"));
        self.stage.set_visible(true);
        let own = file.try_clone()?;
        let capture = gio::spawn_blocking(move || Capture::open(own)).await;
        let mut capture = capture.map_err(|_| io::Error::other("the reader failed"))??;
        let description = capture.description().clone();
        let mut summary = Summary::new(description.unit);
        summary.reserve(usize::try_from(capture.samples()).unwrap_or(usize::MAX));
        let shared: Shared = Arc::new(RwLock::new(summary));
        self.show_signals(&shared, &description);
        self.open.replace(Some(Open {
            file: Rc::new(file),
            description,
        }));
        let growing = {
            let view = Rc::downgrade(self);
            glib::spawn_future_local(async move {
                loop {
                    glib::timeout_future(POLL).await;
                    let Some(view) = view.upgrade() else { return };
                    view.wave.fit();
                }
            })
        };
        let writer = Arc::clone(&shared);
        let read = gio::spawn_blocking(move || {
            let mut fits = true;
            capture
                .read(|piece| {
                    let mut summary = writer.write().unwrap_or_else(PoisonError::into_inner);
                    fits = summary.push(piece);
                    fits
                })
                .map(|()| fits)
        })
        .await;
        growing.abort();
        self.wave.fit();
        read.map_err(|_| io::Error::other("the reader failed"))?
    }

    fn show_signals(self: &Rc<Self>, shared: &Shared, description: &Description) {
        self.wave.show(
            Arc::clone(shared),
            description.rate_hz,
            description.channels.clone(),
        );
        let names: Vec<_> = description.channels.iter().map(|c| c.1.as_str()).collect();
        let none = gettext("None");
        for (place, row) in self.lines.iter().enumerate() {
            // MOSI, MISO and CS can be missing.
            let optional = (3..=5).contains(&place);
            let mut choices = names.clone();
            if optional {
                choices.insert(0, &none);
            }
            row.set_model(Some(&gtk::StringList::new(&choices)));
            // The usual order: D0 is the first one of each protocol.
            let usual = [0, 1, 0, 2, 3, 4, 0][place];
            let last = u32::try_from(choices.len().saturating_sub(1)).unwrap_or_default();
            row.set_selected(usual.min(last));
        }
        self.show_problems(Vec::new());
        self.found.set_visible(false);
        self.signals.set_visible(true);
    }

    fn show_protocol(&self) {
        let protocol = self.protocol.selected();
        for (place, row) in self.lines.iter().enumerate() {
            row.set_visible(match protocol {
                0 => place < 2,
                1 => (2..6).contains(&place),
                _ => place == 6,
            });
        }
        self.mode.set_visible(protocol == 1);
        self.port.group.set_visible(protocol == 2);
    }

    /// What the form says, or why it cannot be done.
    fn decoding(&self) -> Result<Settings, String> {
        let line = |place: usize| chosen(&self.lines[place]).unwrap_or_default();
        let optional = |place: usize| (self.lines[place].selected() > 0).then(|| line(place));
        match self.protocol.selected() {
            0 => Ok(Settings::I2c {
                scl: line(0),
                sda: line(1),
            }),
            1 => Ok(Settings::Spi {
                clock: line(2),
                mosi: optional(3),
                miso: optional(4),
                cs: optional(5),
                cs_high: false,
                mode: u8::try_from(self.mode.selected()).unwrap_or_default(),
                bits: 8,
                lowest_first: false,
            }),
            _ => {
                let port = self.port.settings();
                let port = port.ok_or_else(|| gettext("Write the speed in baud."))?;
                Ok(Settings::Uart {
                    line: line(6),
                    baud: port.baud,
                    bits: port.data_bits,
                    parity: match port.parity {
                        UartParity::None => "none",
                        UartParity::Even => "even",
                        UartParity::Odd => "odd",
                    },
                    stop_bits: port.stop_bits,
                    inverted: false,
                })
            }
        }
    }

    async fn decode(self: &Rc<Self>) {
        self.found.remove_css_class("error");
        self.show_problems(Vec::new());
        self.wave.annotate(Vec::new());
        let say = |text: &str| {
            self.found.set_label(text);
            self.found.set_visible(true);
        };
        let file = self
            .open
            .borrow()
            .as_ref()
            .map(|open| Rc::clone(&open.file));
        let Some(file) = file else { return };
        let settings = match self.decoding() {
            Ok(settings) => settings,
            Err(text) => return say(&text),
        };
        say(&gettext("Decoding…"));
        let done = match file.try_clone() {
            Ok(file) => gio::spawn_blocking(move || decode(&mut Capture::open(file)?, &settings))
                .await
                .unwrap_or_else(|_| Err(io::Error::other("the decoder failed"))),
            Err(error) => Err(error),
        };
        let mut decoded = match done {
            Ok(decoded) => decoded,
            Err(error) => {
                self.found.add_css_class("error");
                let text = gettext("It cannot be decoded: {reason}");
                return say(&fill(&text, &[("reason", &error.to_string())]));
            }
        };
        let mut text = warnings(&decoded, decoded.shortest_cycle);
        if !text.is_empty() {
            self.found.add_css_class("error");
        }
        let wrong: Vec<_> = decoded
            .annotations
            .iter()
            .filter(|own| own.problem.is_some())
            .cloned()
            .collect();
        text.push(format!(
            "{} · {}",
            ngettext("{n} result", "{n} results", decoded.annotations.len()),
            ngettext("{n} problem", "{n} problems", wrong.len())
        ));
        text.push(match self.protocol.selected() {
            0 => gettext(
                "S start, Sr repeated start, P stop, W write, R read, A acknowledged, N not \
                 acknowledged. The last byte of a read always has N.",
            ),
            1 => gettext("Each pair is MOSI/MISO, in hexadecimal."),
            _ => gettext("Each byte is in hexadecimal."),
        });
        if decoded.annotations.iter().any(|own| own.doubtful) {
            text.push(gettext(
                "Those with ? are doubtful: the capture may have started in the middle of a \
                 message.",
            ));
        }
        self.wave.annotate(std::mem::take(&mut decoded.annotations));
        say(&text.join("\n"));
        self.show_problems(wrong);
    }

    fn show_problems(self: &Rc<Self>, wrong: Vec<Annotation>) {
        self.problems.remove_all();
        self.current.set(None);
        let rate = self.open.borrow().as_ref().map(|o| o.description.rate_hz);
        for (place, annotation) in wrong.iter().enumerate().take(MOST_ROWS) {
            let row = adw::ActionRow::builder()
                .use_markup(false)
                .title(problem_text(annotation))
                .subtitle(time_text(annotation.start as f64, rate.unwrap_or(1)))
                .activatable(true)
                .build();
            let symbol = gtk::Image::from_icon_name("dialog-warning-symbolic");
            symbol.set_accessible_role(gtk::AccessibleRole::Presentation);
            row.add_prefix(&symbol);
            let view = Rc::downgrade(self);
            row.connect_activated(move |_| {
                if let Some(view) = view.upgrade() {
                    view.go_to(place);
                }
            });
            self.problems.append(&row);
        }
        self.problems.set_visible(!wrong.is_empty());
        self.moves.set_visible(!wrong.is_empty());
        self.wrong.replace(wrong);
    }

    /// Shows a problem in the middle of the signals.
    fn go_to(&self, place: usize) {
        let interval = self
            .wrong
            .borrow()
            .get(place)
            .map(|own| (own.start, own.end));
        if let Some((start, end)) = interval {
            self.current.set(Some(place));
            self.wave.center(start, end);
            focus_new(&self.wave);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_possible_rates_are_offered() {
        let list = LogicDevice {
            rates_hz: vec![20_000, 24_000_000],
            ..LogicDevice::default()
        };
        assert_eq!(rates(&list), [20_000, 24_000_000]);
        let range = LogicDevice {
            lowest_hz: 1,
            highest_hz: 1_000_000,
            step_hz: 1,
            ..LogicDevice::default()
        };
        assert_eq!(rates(&range), [20_000, 50_000, 100_000, 500_000, 1_000_000]);
    }
}
