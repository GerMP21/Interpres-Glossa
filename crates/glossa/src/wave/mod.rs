// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The signals of a capture, with what was decoded in them and two cursors to measure.

pub mod measure;
pub mod summary;

use std::{
    cell::{Cell, RefCell},
    sync::{Arc, PoisonError, RwLock, RwLockReadGuard},
};

use adw::{prelude::*, subclass::prelude::*};
use gtk::{gdk, glib, graphene, gsk};
use interpres_decoders::logic::{Annotation, What};

use crate::text::{fill, gettext};
use measure::{frequencies, frequency_text, step, time_text};
use summary::{Shape, Summary, Window};

/// Room for the names of the channels.
const NAMES: f32 = 56.0;
const RULER: f32 = 24.0;
const LANE: f32 = 40.0;
/// Above and below a signal.
const MARGIN: f32 = 8.0;
/// A pixel never has less than this part of a sample.
const CLOSEST: f64 = 0.02;
/// A tap moves less than this.
const TAP: f64 = 8.0;
/// A cursor goes to a change of the signal that is this near.
const REACH: f64 = 12.0;

/// A capture that is being read by another thread.
pub type Shared = Arc<RwLock<Summary>>;

fn read(shared: &Shared) -> RwLockReadGuard<'_, Summary> {
    shared.read().unwrap_or_else(PoisonError::into_inner)
}

/// What is drawn over an annotation, the same in every language.
#[must_use]
pub fn mark(what: What) -> String {
    match what {
        What::Start => "S".into(),
        What::Restart => "Sr".into(),
        What::Stop => "P".into(),
        What::Address { address, read, .. } => {
            format!("{address:02X} {}", if read { "R" } else { "W" })
        }
        What::AddressHigh { read } => format!("10b {}", if read { "R" } else { "W" }),
        What::Data { value } => format!("{value:02X}"),
        What::Ack => "A".into(),
        What::Nack => "N".into(),
        What::Transfer { mosi, miso } => {
            let word = |value: Option<u32>| value.map_or("–".into(), |v| format!("{v:02X}"));
            format!("{}/{}", word(mosi), word(miso))
        }
        What::Break => "BRK".into(),
        What::Glitch => "!".into(),
        What::Piece { .. } => "…".into(),
    }
}

mod imp {
    use super::*;

    pub struct Waveform {
        pub shared: RefCell<Option<Shared>>,
        pub rate_hz: Cell<u64>,
        /// Bit of each channel, and its name.
        pub channels: RefCell<Vec<(usize, String)>>,
        pub annotations: RefCell<Vec<Annotation>>,
        /// Positions of those that have a problem.
        pub problems: RefCell<Vec<usize>>,
        pub window: Cell<Window>,
        /// Samples where the cursors are.
        pub cursors: Cell<[Option<u64>; 2]>,
        /// The one that a tap moves.
        pub active: Cell<usize>,
        pub pointer: Cell<f64>,
        /// Where a drag or a tap started.
        pub pressed: Cell<(f64, f64)>,
        pub changed: RefCell<Option<Box<dyn Fn()>>>,
    }

    impl Default for Waveform {
        fn default() -> Self {
            Self {
                shared: RefCell::default(),
                rate_hz: Cell::new(1),
                channels: RefCell::default(),
                annotations: RefCell::default(),
                problems: RefCell::default(),
                window: Cell::new(Window {
                    start: 0.0,
                    per_pixel: 1.0,
                }),
                cursors: Cell::default(),
                active: Cell::default(),
                pointer: Cell::default(),
                pressed: Cell::default(),
                changed: RefCell::default(),
            }
        }
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Waveform {
        const NAME: &'static str = "GlossaWaveform";
        type Type = super::Waveform;
        type ParentType = gtk::Widget;

        fn class_init(class: &mut Self::Class) {
            class.set_accessible_role(gtk::AccessibleRole::Img);
            class.set_css_name("waveform");
        }
    }

    impl ObjectImpl for Waveform {
        fn constructed(&self) {
            self.parent_constructed();
            let widget = self.obj();
            widget.set_focusable(true);
            widget.set_hexpand(true);
            widget.set_overflow(gtk::Overflow::Hidden);
            widget.connect_events();
        }
    }

    impl WidgetImpl for Waveform {
        fn measure(&self, orientation: gtk::Orientation, _: i32) -> (i32, i32, i32, i32) {
            if orientation == gtk::Orientation::Horizontal {
                return (200, 600, -1, -1);
            }
            let lanes = self.channels.borrow().len() + 1;
            let height = (RULER + LANE * lanes as f32) as i32;
            (height, height, -1, -1)
        }

        fn size_allocate(&self, width: i32, height: i32, baseline: i32) {
            self.parent_size_allocate(width, height, baseline);
            // The same part, inside the new limits.
            self.obj().set_view(self.window.get());
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            self.obj().draw(snapshot);
        }
    }
}

glib::wrapper! {
    pub struct Waveform(ObjectSubclass<imp::Waveform>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Default for Waveform {
    fn default() -> Self {
        glib::Object::new()
    }
}

impl Waveform {
    /// Runs `action` when the cursors change. Never while GTK places the widgets, so it
    /// can change others.
    pub fn connect_changed(&self, action: impl Fn() + 'static) {
        self.imp().changed.replace(Some(Box::new(action)));
    }

    /// Shows another capture, which can still be growing.
    pub fn show(&self, shared: Shared, rate_hz: u64, channels: Vec<(usize, String)>) {
        let own = self.imp();
        own.shared.replace(Some(shared));
        own.rate_hz.set(rate_hz.max(1));
        own.channels.replace(channels);
        own.cursors.set([None, None]);
        self.annotate(Vec::new());
        self.queue_resize();
        self.fit();
        self.notify_change();
    }

    /// Shows what was decoded, which must be in order.
    pub fn annotate(&self, annotations: Vec<Annotation>) {
        let own = self.imp();
        let all = annotations.iter().enumerate();
        let problems = all.filter(|(_, own)| own.problem.is_some());
        own.problems
            .replace(problems.map(|(place, _)| place).collect());
        own.annotations.replace(annotations);
        self.queue_draw();
    }

    #[must_use]
    pub fn window(&self) -> Window {
        self.imp().window.get()
    }

    /// Samples that can be shown now.
    #[must_use]
    pub fn samples(&self) -> usize {
        let shared = self.imp().shared.borrow();
        shared.as_ref().map_or(0, |shared| read(shared).len())
    }

    fn signal_width(&self) -> f64 {
        f64::from((self.width() as f32 - NAMES).max(1.0))
    }

    /// Shows a part, as near to it as the capture allows.
    pub fn set_view(&self, window: Window) {
        let samples = self.samples().max(1) as f64;
        let width = self.signal_width();
        // The whole capture is the farthest.
        let per_pixel = window.per_pixel.min(samples / width).max(CLOSEST);
        let last = (samples - per_pixel * width).max(0.0);
        let window = Window {
            start: window.start.clamp(0.0, last),
            per_pixel,
        };
        self.imp().window.set(window);
        self.queue_draw();
    }

    fn notify_change(&self) {
        if let Some(changed) = &*self.imp().changed.borrow() {
            changed();
        }
    }

    /// Shows the whole capture.
    pub fn fit(&self) {
        self.set_view(Window {
            start: 0.0,
            per_pixel: f64::MAX,
        });
    }

    /// Makes everything this many times larger, around a pixel of the signals.
    pub fn zoom(&self, times: f64, around: Option<f64>) {
        let window = self.window();
        let around = around.unwrap_or(self.signal_width() / 2.0);
        let sample = window.sample_at(around);
        let farthest = self.samples().max(1) as f64 / self.signal_width();
        let per_pixel = (window.per_pixel / times).clamp(CLOSEST.min(farthest), farthest);
        self.set_view(Window {
            start: sample - around * per_pixel,
            per_pixel,
        });
    }

    /// Moves the view some pixels.
    pub fn pan(&self, pixels: f64) {
        let window = self.window();
        self.set_view(Window {
            start: window.sample_at(pixels),
            ..window
        });
    }

    /// Puts some samples in the middle, with something around them.
    pub fn center(&self, start: u64, end: u64) {
        let width = self.signal_width();
        let length = (end.saturating_sub(start) + 1) as f64;
        // A bit is seen with its byte, but never farther than now.
        let per_pixel = (length * 20.0 / width)
            .min(self.window().per_pixel)
            .max(CLOSEST);
        self.set_view(Window {
            start: (start + end + 1) as f64 / 2.0 - per_pixel * width / 2.0,
            per_pixel,
        });
    }

    #[must_use]
    pub fn cursors(&self) -> [Option<u64>; 2] {
        self.imp().cursors.get()
    }

    /// Chooses the cursor that a tap moves: 0 or 1.
    pub fn choose_cursor(&self, cursor: usize) {
        self.imp().active.set(cursor.min(1));
    }

    /// Puts a cursor at the start of a sample.
    pub fn place(&self, cursor: usize, sample: u64) {
        let own = self.imp();
        let mut cursors = own.cursors.get();
        let last = self.samples().saturating_sub(1) as u64;
        cursors[cursor.min(1)] = Some(sample.min(last));
        own.cursors.set(cursors);
        self.queue_draw();
        self.notify_change();
    }

    /// Puts the active cursor where the user tapped, or in the change of the signal
    /// that is next to it.
    pub fn tap(&self, x: f64, y: f64) {
        let own = self.imp();
        let x = x - f64::from(NAMES);
        if x < 0.0 || self.samples() == 0 {
            return;
        }
        let window = self.window();
        let mut sample = window.sample_at(x).max(0.0) as usize;
        let lane = ((y as f32 - RULER) / LANE).floor();
        let channel = (lane >= 0.0)
            .then(|| own.channels.borrow().get(lane as usize).map(|own| own.0))
            .flatten();
        let reach = REACH * window.per_pixel;
        // If there are more samples, a change cannot be seen anyway.
        if let (Some(channel), true, Some(shared)) =
            (channel, reach < 10_000.0, &*own.shared.borrow())
        {
            let near = read(shared).change_near(channel, sample, reach.ceil() as usize);
            sample = near.unwrap_or(sample);
        }
        self.place(own.active.get(), sample as u64);
    }

    /// Moves the active cursor, and shows it.
    fn nudge(&self, direction: f64) {
        let own = self.imp();
        let window = self.window();
        let step = window.per_pixel.max(1.0).round();
        let middle = window.sample_at(self.signal_width() / 2.0);
        let now = own.cursors.get()[own.active.get()].map_or(middle, |own| own as f64);
        self.place(own.active.get(), (now + direction * step).max(0.0) as u64);
        let place = own.cursors.get()[own.active.get()].unwrap_or_default() as f64;
        let pixel = window.pixel_of(place);
        if !(0.0..self.signal_width()).contains(&pixel) {
            self.set_view(Window {
                start: place - self.signal_width() / 2.0 * window.per_pixel,
                ..window
            });
        }
    }

    /// What the cursors measure, or how to use them.
    #[must_use]
    pub fn measurement(&self) -> String {
        let rate = self.imp().rate_hz.get();
        let time = |sample: u64| time_text(sample as f64, rate);
        let [Some(a), Some(b)] = self.cursors() else {
            return match self.cursors() {
                [Some(one), _] => format!("A: {}", time(one)),
                [_, Some(one)] => format!("B: {}", time(one)),
                _ => String::new(),
            };
        };
        let apart = a.abs_diff(b);
        let mut text = format!("A: {} · B: {}\n", time(a), time(b));
        text += &fill(
            &gettext("Difference: {time}, with a resolution of {step}"),
            &[("time", &time(apart)), ("step", &time(1))],
        );
        if let Some((low, high)) = frequencies(apart, rate) {
            text += "\n";
            text += &fill(
                &gettext("As a period: {frequency}, between {low} and {high}"),
                &[
                    ("frequency", &frequency_text(rate as f64 / apart as f64)),
                    ("low", &frequency_text(low)),
                    ("high", &frequency_text(high)),
                ],
            );
        }
        text
    }

    fn connect_events(&self) {
        let drag = gtk::GestureDrag::new();
        drag.connect_drag_begin(glib::clone!(
            #[weak(rename_to = wave)]
            self,
            move |_, x, y| {
                wave.grab_focus();
                wave.imp().pressed.set((x, y));
            }
        ));
        let done = std::rc::Rc::new(Cell::new(0.0));
        let past = done.clone();
        drag.connect_drag_update(glib::clone!(
            #[weak(rename_to = wave)]
            self,
            move |drag, x, y| {
                // Up and down is to scroll the page.
                if x.abs() > TAP && x.abs() > y.abs() {
                    drag.set_state(gtk::EventSequenceState::Claimed);
                }
                if x.abs() > TAP || past.get() != 0.0 {
                    wave.pan(past.get() - x);
                    past.set(x);
                }
            }
        ));
        drag.connect_drag_end(glib::clone!(
            #[weak(rename_to = wave)]
            self,
            move |_, x, y| {
                // A drag that came back is not a tap.
                if done.replace(0.0) == 0.0 && x.hypot(y) < TAP {
                    let (left, top) = wave.imp().pressed.get();
                    wave.tap(left, top);
                }
            }
        ));
        self.add_controller(drag);

        let pinch = gtk::GestureZoom::new();
        let last = std::rc::Rc::new(Cell::new(1.0));
        let own = last.clone();
        pinch.connect_begin(move |_, _| own.set(1.0));
        pinch.connect_scale_changed(glib::clone!(
            #[weak(rename_to = wave)]
            self,
            move |pinch, scale| {
                pinch.set_state(gtk::EventSequenceState::Claimed);
                let middle = pinch.bounding_box_center();
                let around = middle.map(|(x, _)| x - f64::from(NAMES));
                wave.zoom(scale / last.replace(scale), around);
            }
        ));
        self.add_controller(pinch);

        let motion = gtk::EventControllerMotion::new();
        motion.connect_motion(glib::clone!(
            #[weak(rename_to = wave)]
            self,
            move |_, x, _| wave.imp().pointer.set(x - f64::from(NAMES))
        ));
        self.add_controller(motion);

        let wheel = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::BOTH_AXES);
        wheel.connect_scroll(glib::clone!(
            #[weak(rename_to = wave)]
            self,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |wheel, x, y| {
                let keys = wheel.current_event_state();
                if keys.contains(gdk::ModifierType::CONTROL_MASK) {
                    wave.zoom(1.25_f64.powf(-y), Some(wave.imp().pointer.get()));
                } else if keys.contains(gdk::ModifierType::SHIFT_MASK) && x == 0.0 {
                    wave.pan(y * 60.0);
                } else if x != 0.0 {
                    wave.pan(x * 60.0);
                } else {
                    // The page scrolls.
                    return glib::Propagation::Proceed;
                }
                glib::Propagation::Stop
            }
        ));
        self.add_controller(wheel);

        let keys = gtk::EventControllerKey::new();
        keys.connect_key_pressed(glib::clone!(
            #[weak(rename_to = wave)]
            self,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, _, state| {
                if wave.press_key(key, state.contains(gdk::ModifierType::SHIFT_MASK)) {
                    glib::Propagation::Stop
                } else {
                    glib::Propagation::Proceed
                }
            }
        ));
        self.add_controller(keys);
    }

    /// Does what a key means. Returns whether it means something.
    pub fn press_key(&self, key: gdk::Key, shift: bool) -> bool {
        let part = self.signal_width() / 10.0;
        match key {
            gdk::Key::Left if shift => self.nudge(-1.0),
            gdk::Key::Right if shift => self.nudge(1.0),
            gdk::Key::Left => self.pan(-part),
            gdk::Key::Right => self.pan(part),
            gdk::Key::Home => self.pan(f64::MIN / 4.0),
            gdk::Key::End => self.set_view(Window {
                start: f64::MAX,
                ..self.window()
            }),
            gdk::Key::plus | gdk::Key::equal | gdk::Key::KP_Add => self.zoom(2.0, None),
            gdk::Key::minus | gdk::Key::KP_Subtract => self.zoom(0.5, None),
            gdk::Key::_0 | gdk::Key::KP_0 => self.fit(),
            _ => return false,
        }
        true
    }

    fn write(&self, snapshot: &gtk::Snapshot, text: &str, place: [f32; 3], color: &gdk::RGBA) {
        let [x, y, width] = place;
        let layout = self.create_pango_layout(Some(text));
        layout.set_ellipsize(gtk::pango::EllipsizeMode::End);
        layout.set_width((width * gtk::pango::SCALE as f32) as i32);
        layout.set_height(0);
        snapshot.save();
        snapshot.translate(&graphene::Point::new(x, y));
        snapshot.append_layout(&layout, color);
        snapshot.restore();
    }

    /// Describes what is visible, which GTK paints later.
    pub fn draw(&self, snapshot: &gtk::Snapshot) {
        let own = self.imp();
        let Some(shared) = &*own.shared.borrow() else {
            return;
        };
        let summary = read(shared);
        let (color, window) = (self.color(), self.window());
        let faint = color.with_alpha(0.15);
        let (width, height) = (self.width() as f32, self.height() as f32);
        let channels = own.channels.borrow();
        for (lane, (_, name)) in channels.iter().enumerate() {
            let top = RULER + LANE * lane as f32;
            self.write(snapshot, name, [0.0, top + 10.0, NAMES - 8.0], &color);
        }
        let area = graphene::Rect::new(NAMES, 0.0, width - NAMES, height);
        snapshot.push_clip(&area);
        snapshot.save();
        snapshot.translate(&graphene::Point::new(NAMES, 0.0));
        let width = self.signal_width();
        let bits: Vec<_> = channels.iter().map(|own| own.0).collect();
        let runs = summary.runs(&bits, window, width.ceil() as u32);
        drop(summary);
        self.draw_ruler(snapshot, window, &color, &faint);
        for (lane, runs) in runs.iter().enumerate() {
            let top = RULER + LANE * lane as f32;
            let line = graphene::Rect::new(0.0, top + LANE - 1.0, width as f32, 1.0);
            snapshot.append_color(&faint, &line);
            draw_signal(snapshot, runs, top, &color);
        }
        let top = RULER + LANE * channels.len() as f32;
        self.draw_annotations(snapshot, window, top, &color);
        for (place, cursor) in own.cursors.get().into_iter().enumerate() {
            let Some(sample) = cursor else { continue };
            let x = window.pixel_of(sample as f64) as f32;
            let line = graphene::Rect::new(x - 0.75, 0.0, 1.5, height);
            snapshot.append_color(&adw::StyleManager::default().accent_color_rgba(), &line);
            self.write(snapshot, ["A", "B"][place], [x + 3.0, 0.0, 20.0], &color);
        }
        snapshot.restore();
        snapshot.pop();
    }

    fn draw_ruler(
        &self,
        snapshot: &gtk::Snapshot,
        window: Window,
        color: &gdk::RGBA,
        faint: &gdk::RGBA,
    ) {
        let rate = self.imp().rate_hz.get();
        let width = self.signal_width();
        // Whole samples, so that no mark is between two.
        let step = step(110.0 * window.per_pixel).max(1.0);
        let mut mark = (window.start / step).ceil() * step;
        while window.pixel_of(mark) < width {
            let x = window.pixel_of(mark) as f32;
            let line = graphene::Rect::new(x, 0.0, 1.0, self.height() as f32);
            snapshot.append_color(faint, &line);
            let text = time_text(mark, rate);
            self.write(snapshot, &text, [x + 4.0, 2.0, 104.0], color);
            mark += step;
        }
    }

    fn draw_annotations(
        &self,
        snapshot: &gtk::Snapshot,
        window: Window,
        top: f32,
        color: &gdk::RGBA,
    ) {
        let own = self.imp();
        let annotations = own.annotations.borrow();
        let problems = own.problems.borrow();
        let bad = if adw::StyleManager::default().is_dark() {
            gdk::RGBA::new(1.0, 0.48, 0.39, 1.0)
        } else {
            gdk::RGBA::new(0.75, 0.0, 0.08, 1.0)
        };
        // The second time, only the problems: those are never hidden by others.
        for (only_problems, color) in [(false, color), (true, &bad)] {
            let get = |place: usize| {
                if only_problems {
                    problems[place]
                } else {
                    place
                }
            };
            let count = if only_problems {
                problems.len()
            } else {
                annotations.len()
            };
            let mut place = first_from(count, |place| {
                annotations[get(place)].end as f64 >= window.start
            });
            while place < count {
                let annotation = &annotations[get(place)];
                let left = window.pixel_of(annotation.start as f64);
                if left > self.signal_width() {
                    break;
                }
                let right = window.pixel_of((annotation.end + 1) as f64);
                let (from, to) = (left.max(-2.0) as f32, right.min(self.signal_width() + 2.0));
                let size = (to as f32 - from).max(1.0);
                let area = graphene::Rect::new(from, top + 4.0, size, LANE - 8.0);
                if size < 12.0 {
                    snapshot.append_color(&color.with_alpha(0.5), &area);
                } else {
                    let round = gsk::RoundedRect::from_rect(area, 4.0);
                    snapshot.append_border(&round, &[1.5; 4], &[*color; 4]);
                    let mut text = mark(annotation.what);
                    if annotation.problem.is_some() {
                        text.insert_str(0, "! ");
                    }
                    if annotation.doubtful {
                        text.push('?');
                    }
                    // Part of a number would be another number.
                    let layout = self.create_pango_layout(Some(&text));
                    if layout.pixel_size().0 as f32 <= size - 6.0 {
                        self.write(snapshot, &text, [from + 4.0, top + 11.0, size - 6.0], color);
                    }
                }
                place += 1;
                if size < 2.0 {
                    // The rest of this pixel would be drawn in the same place.
                    let next = window.sample_at(left.floor() + 1.0);
                    let skipped = first_from(count - place, |more| {
                        annotations[get(place + more)].end as f64 >= next
                    });
                    place += skipped;
                }
            }
        }
    }
}

/// The first position for which something is true, if it is also true for the rest.
fn first_from(count: usize, is_true: impl Fn(usize) -> bool) -> usize {
    let (mut low, mut high) = (0, count);
    while low < high {
        let middle = low + (high - low) / 2;
        if is_true(middle) {
            high = middle;
        } else {
            low = middle + 1;
        }
    }
    low
}

fn draw_signal(snapshot: &gtk::Snapshot, runs: &[summary::Run], top: f32, color: &gdk::RGBA) {
    let (up, down) = (top + MARGIN, top + LANE - MARGIN);
    let height = |shape| if shape == Shape::High { up } else { down };
    let line = gsk::PathBuilder::new();
    let mut last: Option<summary::Run> = None;
    for run in runs {
        if run.shape == Shape::Busy {
            let area = graphene::Rect::new(run.from, up, (run.to - run.from).max(1.0), down - up);
            snapshot.append_color(&color.with_alpha(0.55), &area);
        } else {
            let y = height(run.shape);
            match last.filter(|last| last.shape != Shape::Busy) {
                Some(_) => line.line_to(run.from, y),
                None => line.move_to(run.from, y),
            }
            line.line_to(run.to, y);
        }
        last = Some(*run);
    }
    snapshot.append_stroke(&line.to_path(), &gsk::Stroke::new(1.5), color);
}

#[cfg(test)]
mod tests {
    use super::first_from;

    #[test]
    fn the_first_one_is_found() {
        for first in 0..10 {
            assert_eq!(first_from(9, |place| place >= first), first.min(9));
        }
    }
}
