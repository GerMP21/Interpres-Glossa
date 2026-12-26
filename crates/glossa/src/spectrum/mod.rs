// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! How strong the radio is at each frequency. Nothing here can transmit.

pub mod chart;
pub mod history;

use std::{cell::RefCell, rc::Rc};

use adw::prelude::*;
use gtk::glib;
use interpres_client::{
    LiveStream, RadioReceiver, SpectrumCapture, SpectrumPeak, SpectrumRequest, SpectrumSweep,
    StreamRecord,
};
use interpres_common::spectrum::{MAX_PEAKS, megahertz, usual_step};
use tokio::sync::mpsc;

use crate::{
    bus_page::BusPage,
    daemon::Daemon,
    log::Reception,
    text::{fill, gettext, ngettext},
    widgets::{
        action_button, announce_changes, announce_event, column, focus_new, note, scrolled,
        when_pressed,
    },
};
use chart::SpectrumChart;

const MHZ: u64 = 1_000_000;
/// In seconds.
const TIMES: [u32; 6] = [10, 30, 60, 300, 900, 3600];
const USUAL_TIME: u32 = 2;
/// The one of most remote controls in Europe and the south of America.
const USUAL_RANGE: usize = 2;
/// Records that wait for the interface.
const WAITING: usize = 64;

/// A range that needs no numbers. The one of 315 MHz is not centered there, where the
/// receiver produces a false signal.
fn ready_ranges() -> [(String, u64, u64); 4] {
    [
        (gettext("FM radio"), 88 * MHZ, 108 * MHZ),
        (
            gettext("Remote controls of 315 MHz"),
            314_500_000,
            316_500_000,
        ),
        (
            gettext("Remote controls and sensors of 433 MHz"),
            433 * MHZ,
            435 * MHZ,
        ),
        (gettext("Sensors and LoRa of 915 MHz"), 902 * MHZ, 928 * MHZ),
    ]
}

fn doubt() -> String {
    gettext(
        "The receiver itself can have produced it. Capture again with a range that starts a \
         little higher: a real signal stays at its frequency.",
    )
}

fn row() -> adw::ActionRow {
    adw::ActionRow::builder().use_markup(false).build()
}

/// The chart with everything that says what it means. It also shows what another
/// computer measures.
pub struct Display {
    pub root: gtk::Box,
    pub chart: SpectrumChart,
    count: gtk::Label,
    lost: gtk::Label,
    reading: gtk::Label,
    peaks: gtk::ListBox,
    rows: Vec<(adw::ActionRow, Rc<RefCell<u64>>)>,
    nothing: gtk::Label,
    remote: bool,
}

impl Display {
    fn new(remote: bool) -> Rc<Self> {
        let root = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(12)
            .build();
        let title = adw::PreferencesGroup::builder()
            .title(gettext("Spectrum"))
            .description(gettext(
                "The thick line is the last sweep, and the thin one the highest level of each \
                 frequency. Below, each line is a sweep with the newest at the top, and lighter \
                 is stronger. Tap to read a frequency, or use the arrows.",
            ))
            .build();
        let limits = note(&gettext(
            "The levels are relative and not calibrated. A mark with ? is where the receiver \
             itself can have produced the signal. A short or weak signal can be missed.",
        ));
        let chart = SpectrumChart::default();
        chart.update_property(&[gtk::accessible::Property::Label(&gettext(
            "Level of each frequency",
        ))]);
        let count = note("");
        let lost = note("");
        lost.add_css_class("error");
        let reading = note("");
        reading.set_selectable(true);
        let strongest = adw::PreferencesGroup::builder()
            .title(gettext("Frequencies that stood out"))
            .build();
        let peaks = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .css_classes(["boxed-list"])
            .visible(false)
            .build();
        peaks.update_property(&[gtk::accessible::Property::Label(&gettext(
            "Frequencies that stood out",
        ))]);
        // They stay, so that the focus does not leave them with each sweep.
        let rows: Vec<_> = (0..MAX_PEAKS)
            .map(|_| {
                let row = row();
                row.set_activatable(true);
                row.set_visible(false);
                let hz = Rc::new(RefCell::new(0));
                let own = Rc::clone(&hz);
                row.connect_activated(glib::clone!(
                    #[weak]
                    chart,
                    move |_| {
                        let hz = *own.borrow();
                        chart.place_at(hz);
                        focus_new(&chart);
                    }
                ));
                peaks.append(&row);
                (row, hz)
            })
            .collect();
        let nothing = note(&gettext(
            "No signal was observed yet. A short or weak one can be missed.",
        ));
        for widget in [
            title.upcast_ref::<gtk::Widget>(),
            limits.upcast_ref(),
            chart.upcast_ref(),
            reading.upcast_ref(),
            count.upcast_ref(),
            lost.upcast_ref(),
            strongest.upcast_ref(),
            nothing.upcast_ref(),
            peaks.upcast_ref(),
        ] {
            root.append(widget);
        }
        let display = Rc::new(Self {
            root,
            chart,
            count,
            lost,
            reading,
            peaks,
            rows,
            nothing,
            remote,
        });
        let weak = Rc::downgrade(&display);
        display.chart.connect_changed(move || {
            if let Some(display) = weak.upgrade() {
                let text = display.chart.reading();
                display.reading.set_visible(!text.is_empty());
                display.reading.set_label(&text);
            }
        });
        display
    }

    fn clear(&self) {
        self.chart.clear();
        self.count.set_visible(false);
        self.lost.set_visible(false);
        self.show_peaks(&[]);
    }

    fn show_peaks(&self, peaks: &[SpectrumPeak]) {
        for (place, (row, hz)) in self.rows.iter().enumerate() {
            let peak = peaks.get(place);
            row.set_visible(peak.is_some());
            let Some(peak) = peak else { continue };
            hz.replace(peak.hz);
            row.set_title(&format!("{} · {:.1} dB", megahertz(peak.hz), peak.level_db));
            let about = if peak.doubtful {
                format!("? {}", doubt())
            } else {
                String::new()
            };
            row.set_subtitle(&about);
        }
        self.peaks.set_visible(!peaks.is_empty());
        self.nothing.set_visible(peaks.is_empty());
    }

    fn add(&self, sweep: &SpectrumSweep) {
        self.chart.add(sweep);
        let (number, peaks) = self.chart.with_history(|own| (own.number(), own.peaks()));
        let text = fill(&gettext("Sweeps: {n}"), &[("n", &number.to_string())]);
        self.count.set_label(&text);
        self.count.set_visible(true);
        self.show_peaks(&peaks);
    }

    fn show_lost(&self, lost: u64) {
        let text = if self.remote {
            gettext(
                "Sweeps that did not reach this computer: {n}. The session of the other one has \
                 them.",
            )
        } else {
            gettext("Sweeps that are not in this chart: {n}. The file has them.")
        };
        let text = fill(&text, &[("n", &lost.to_string())]);
        self.lost.set_label(&text);
        self.lost.set_visible(true);
        announce_event(&self.lost, &text);
    }

    /// Shows everything that arrives, and returns why it ended.
    async fn receive(self: &Rc<Self>, daemon: &Daemon, stream: LiveStream) -> String {
        let (sender, mut records) = mpsc::channel(WAITING);
        let (missed, mut news) = mpsc::unbounded_channel();
        let _reception = Reception::start(daemon, stream, move |record| {
            // Nothing waits for the interface.
            if let Err(mpsc::error::TrySendError::Full(record)) = sender.try_send(record) {
                let _ = missed.send(record);
            }
        });
        let (mut late, mut before, mut shown) = (0, 0, 0);
        let mut reason = String::new();
        let display = Rc::downgrade(self);
        loop {
            let record = records.recv().await;
            let Some(display) = display.upgrade() else {
                return reason;
            };
            // Only the end and the losses matter of what found no room.
            let mut others = Vec::new();
            while let Ok(record) = news.try_recv() {
                others.push(record);
            }
            let ended = record.is_none();
            for (record, on_time) in record
                .into_iter()
                .map(|own| (own, true))
                .chain(others.into_iter().map(|own| (own, false)))
            {
                match record {
                    StreamRecord::Data { data, .. } if on_time => {
                        match SpectrumSweep::decode(&data) {
                            Ok(sweep) => display.add(&sweep),
                            Err(_) => late += 1,
                        }
                    }
                    StreamRecord::Data { .. } => late += 1,
                    StreamRecord::Loss(losses) => before = losses.client,
                    StreamRecord::End { reason: own } => reason = own,
                    StreamRecord::Hello { .. } | StreamRecord::Errors(_) => {}
                }
            }
            if late + before != shown {
                shown = late + before;
                display.show_lost(shown);
            }
            if ended {
                return reason;
            }
        }
    }
}

/// The spectrum that another computer measures.
#[must_use]
pub fn of_another(daemon: &Daemon, stream: LiveStream) -> gtk::Widget {
    let display = Display::new(true);
    let content = column();
    let ended = note("");
    announce_changes(&ended);
    content.append(&ended);
    content.append(&display.root);
    let root = scrolled(&content);
    let own = Rc::clone(&display);
    let daemon = daemon.clone();
    let task = glib::spawn_future_local(async move {
        let reason = own.receive(&daemon, stream).await;
        let text = fill(
            &gettext("Reception ended: {reason}"),
            &[("reason", &reason)],
        );
        ended.set_label(&text);
        ended.set_visible(true);
    });
    root.connect_destroy(move |_| task.abort());
    root.upcast()
}

struct View {
    page: glib::WeakRef<BusPage>,
    group: adw::PreferencesGroup,
    prepare: gtk::Button,
    settings: gtk::Box,
    /// The ready ranges and the one that is written.
    ranges: Vec<(adw::ActionRow, gtk::CheckButton)>,
    written: [adw::EntryRow; 2],
    gain: adw::ComboRow,
    time: adw::ComboRow,
    receiver: RefCell<Option<RadioReceiver>>,
    start: gtk::Button,
    stop: gtk::Button,
    result: gtk::Label,
    display: Rc<Display>,
}

/// Fills the page of a bus.
#[must_use]
pub fn view(page: &BusPage) -> gtk::Widget {
    let content = column();
    let view = Rc::new(View::new(page, &content));
    view.connect();
    page.keep(view);
    scrolled(&content).upcast()
}

fn time_name(seconds: u32) -> String {
    match seconds {
        60.. => ngettext("{n} minute", "{n} minutes", seconds as usize / 60),
        _ => ngettext("{n} second", "{n} seconds", seconds as usize),
    }
}

/// Reads a frequency in MHz, with a point or a comma.
#[must_use]
pub fn hertz(text: &str) -> Option<u64> {
    let megahertz: f64 = text.trim().replace(',', ".").parse().ok()?;
    // Enough for any receiver, and it fits.
    (0.0..1e5)
        .contains(&megahertz)
        .then(|| (megahertz * 1e6).round() as u64)
}

/// How a capture ended, in the words of the user.
fn ending(capture: &SpectrumCapture) -> String {
    let sweeps = ngettext("{n} sweep", "{n} sweeps", capture.sweeps as usize);
    let mut text = if capture.complete {
        fill(&gettext("Complete: {sweeps}."), &[("sweeps", &sweeps)])
    } else {
        let problem = capture.problem.trim_end_matches('.');
        let start = fill(&gettext("INCOMPLETE: {sweeps}."), &[("sweeps", &sweeps)]);
        format!("{start}\n{problem}. {}", capture.action)
    };
    if capture.cut > 0 {
        text += "\n";
        text += &fill(
            &gettext("Sweeps that were cut and are not in the file: {n}."),
            &[("n", &capture.cut.to_string())],
        );
    }
    if capture.not_stored > 0 {
        text += "\n";
        text += &fill(
            &gettext("Sweeps that did not reach the disk: {n}."),
            &[("n", &capture.not_stored.to_string())],
        );
    }
    if capture.request.automatic_gain {
        text += "\n";
        text += &gettext(
            "The gain was automatic, so its levels cannot be compared with those of another \
             capture.",
        );
    }
    if !capture.receiver.is_range_known() {
        text += "\n";
        text += &gettext("It is not known whether this tuner reaches these frequencies.");
    }
    if !capture.file.is_empty() {
        text += "\n";
        text += &fill(
            &gettext("{file} of the session {session}. Export it in Sessions."),
            &[("file", &capture.file), ("session", &capture.session)],
        );
    }
    text
}

impl View {
    fn new(page: &BusPage, root: &gtk::Box) -> Self {
        let group = adw::PreferencesGroup::builder()
            .title(gettext("Receiver"))
            .description(gettext(
                "It only receives. Connect an antenna, and never the output of a transmitter, \
                 which destroys it.",
            ))
            .build();
        root.append(&group);
        let prepare = action_button("system-search-symbolic", &gettext("Prepare the receiver"));
        root.append(&prepare);
        let settings = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(12)
            .visible(false)
            .build();
        let where_ = adw::PreferencesGroup::builder()
            .title(gettext("What to look at"))
            .build();
        let mut ranges: Vec<(adw::ActionRow, gtk::CheckButton)> = Vec::new();
        let names = ready_ranges().map(|(name, _, _)| name);
        for name in names.into_iter().chain([gettext("Another range")]) {
            let check = gtk::CheckButton::builder()
                .valign(gtk::Align::Center)
                .build();
            check.update_property(&[gtk::accessible::Property::Label(&name)]);
            check.set_group(ranges.first().map(|(_, first)| first));
            let row = row();
            row.set_title(&name);
            row.add_prefix(&check);
            row.set_activatable_widget(Some(&check));
            where_.add(&row);
            ranges.push((row, check));
        }
        let written = [gettext("From, in MHz"), gettext("To, in MHz")].map(|title| {
            let field = adw::EntryRow::builder()
                .title(title)
                .input_purpose(gtk::InputPurpose::Number)
                .visible(false)
                .build();
            where_.add(&field);
            field
        });
        settings.append(&where_);
        let how = adw::PreferencesGroup::builder()
            .description(gettext(
                "Lower the gain if a strong transmitter is near. Only levels with the same gain \
                 can be compared.",
            ))
            .build();
        let gain = adw::ComboRow::builder().title(gettext("Gain")).build();
        let names = TIMES.map(time_name);
        let names: Vec<_> = names.iter().map(String::as_str).collect();
        let time = adw::ComboRow::builder()
            .title(gettext("Time"))
            .model(&gtk::StringList::new(&names))
            .selected(USUAL_TIME)
            .build();
        how.add(&gain);
        how.add(&time);
        settings.append(&how);
        let start = action_button("media-record-symbolic", &gettext("Start"));
        settings.append(&start);
        root.append(&settings);
        let stop = action_button("process-stop-symbolic", &gettext("Stop"));
        stop.set_visible(false);
        root.append(&stop);
        let result = note("");
        result.set_selectable(true);
        announce_changes(&result);
        root.append(&result);
        let display = Display::new(false);
        display.root.set_visible(false);
        root.append(&display.root);
        Self {
            page: page.downgrade(),
            group,
            prepare,
            settings,
            ranges,
            written,
            gain,
            time,
            receiver: RefCell::default(),
            start,
            stop,
            result,
            display,
        }
    }

    fn connect(self: &Rc<Self>) {
        when_pressed(&self.prepare, self, async |view| view.describe().await);
        when_pressed(&self.start, self, async |view| {
            view.prepare.set_sensitive(false);
            view.settings.set_sensitive(false);
            view.capture().await;
            view.stop.set_visible(false);
            view.settings.set_sensitive(true);
            view.prepare.set_sensitive(true);
        });
        when_pressed(&self.stop, self, async |view| {
            let Some(page) = view.page.upgrade() else {
                return;
            };
            let bus = page.lease().bus().to_owned();
            let daemon = page.lease().daemon();
            let stopped = daemon.call(|client| async move { client.radio_stop(&bus).await });
            page.report(stopped.await);
        });
        if let Some((_, other)) = self.ranges.last() {
            let view = Rc::downgrade(self);
            other.connect_toggled(move |other| {
                if let Some(view) = view.upgrade() {
                    for field in &view.written {
                        field.set_visible(other.is_active());
                    }
                }
            });
        }
    }

    async fn describe(&self) {
        let Some(page) = self.page.upgrade() else {
            return;
        };
        let bus = page.lease().bus().to_owned();
        let done = async {
            page.lease().take().await?;
            let daemon = page.lease().daemon();
            daemon
                .call(|client| async move { client.radio_describe(&bus).await })
                .await
        };
        let receiver = page.report(done.await);
        self.settings.set_visible(receiver.is_some());
        if let Some(receiver) = receiver {
            self.show_receiver(receiver);
        }
    }

    fn show_receiver(&self, receiver: RadioReceiver) {
        let ranges = receiver.ranges_hz.iter();
        let ranges =
            ranges.map(|(low, high)| format!("{} – {}", megahertz(*low), megahertz(*high)));
        let ranges = ranges.collect::<Vec<_>>().join(", ");
        let reach = if receiver.is_range_known() {
            fill(
                &gettext("This tuner usually reaches {ranges}."),
                &[("ranges", &ranges)],
            )
        } else {
            gettext("It is not known which frequencies this tuner reaches.")
        };
        let text = format!("{}\n{reach}", receiver.tuner);
        self.group.set_description(Some(&text));
        for ((row, check), (_, low, high)) in self.ranges.iter().zip(ready_ranges()) {
            let good = receiver.reaches(low, high);
            row.set_sensitive(good);
            let limits = format!("{} – {}", megahertz(low), megahertz(high));
            row.set_subtitle(&if good {
                limits
            } else {
                format!("{limits}\n{}", gettext("This tuner does not reach it."))
            });
            if !good {
                check.set_active(false);
            }
        }
        if !self.ranges.iter().any(|(_, check)| check.is_active()) {
            let usual = self
                .ranges
                .get(USUAL_RANGE)
                .filter(|own| own.0.is_sensitive());
            let usable = self.ranges.iter().find(|own| own.0.is_sensitive());
            if let Some((_, check)) = usual.or(usable) {
                check.set_active(true);
            }
        }
        // From the highest, which is the usual one.
        let gains = receiver.gains_tenths.iter().rev();
        let mut names: Vec<_> = gains
            .map(|gain| format!("{:.1} dB", f64::from(*gain) / 10.0))
            .collect();
        names.push(gettext("Automatic, which cannot be compared"));
        let names: Vec<_> = names.iter().map(String::as_str).collect();
        self.gain.set_model(Some(&gtk::StringList::new(&names)));
        self.receiver.replace(Some(receiver));
    }

    /// What the form says, or why it cannot be done.
    fn request(&self) -> Result<SpectrumRequest, String> {
        let chosen = self.ranges.iter().position(|own| own.1.is_active());
        let ready = ready_ranges();
        let (low_hz, high_hz) = match chosen.and_then(|place| ready.get(place)) {
            Some((_, low, high)) => (*low, *high),
            None => {
                let [low, high] = self.written.each_ref().map(|field| hertz(&field.text()));
                let limits = low.zip(high).filter(|(low, high)| low < high);
                limits.ok_or_else(|| {
                    gettext("Write where the range starts and ends, in MHz, such as 868 and 870.")
                })?
            }
        };
        let receiver = self.receiver.borrow();
        let gains = receiver.as_ref().map(|own| own.gains_tenths.as_slice());
        let place = usize::try_from(self.gain.selected()).unwrap_or(usize::MAX);
        let gain = gains.unwrap_or_default().iter().rev().nth(place);
        let time = usize::try_from(self.time.selected()).unwrap_or(usize::MAX);
        Ok(SpectrumRequest {
            low_hz,
            high_hz,
            step_hz: usual_step(low_hz, high_hz),
            automatic_gain: gain.is_none(),
            gain_tenths: gain.copied().unwrap_or_default(),
            seconds: TIMES.get(time).copied().unwrap_or(TIMES[0]),
        })
    }

    async fn capture(self: &Rc<Self>) {
        let Some(page) = self.page.upgrade() else {
            return;
        };
        self.result.set_visible(false);
        self.result.set_label("");
        self.result.remove_css_class("error");
        let request = match self.request() {
            Ok(request) => request,
            Err(text) => {
                self.result.set_label(&text);
                self.result.set_visible(true);
                return;
            }
        };
        // They must not keep the page: if it is closed, the daemon ends the capture.
        let daemon = page.lease().daemon().clone();
        let bus = page.lease().bus().to_owned();
        let started = async {
            page.lease().take().await?;
            let bus = bus.clone();
            daemon
                .call(|client| async move { client.radio_capture(&bus, request).await })
                .await
        };
        let Some((_, stream)) = page.report(started.await) else {
            return;
        };
        drop(page);
        self.display.clear();
        self.display.root.set_visible(true);
        self.stop.set_visible(true);
        focus_new(&self.stop);
        self.display.receive(&daemon, stream).await;
        self.stop.set_visible(false);
        let done = daemon
            .call(|client| async move { client.radio_result(&bus).await })
            .await;
        let done = self.page.upgrade().and_then(|page| page.report(done));
        let Some(capture) = done else { return };
        if !capture.complete {
            self.result.add_css_class("error");
        }
        self.display.show_peaks(&capture.peaks);
        self.result.set_label(&ending(&capture));
        self.result.set_visible(true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_written_frequency_is_understood() {
        assert_eq!(hertz("433.92"), Some(433_920_000));
        assert_eq!(hertz(" 868,3 "), Some(868_300_000));
        for text in ["", "-1", "nan", "inf", "x", "1e9"] {
            assert_eq!(hertz(text), None, "{text}");
        }
    }
}
