// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The levels of each frequency, and below them the last sweeps.

use std::cell::{Cell, RefCell};

use adw::{prelude::*, subclass::prelude::*};
use gtk::{gdk, glib, graphene, gsk};
use interpres_client::SpectrumSweep;
use interpres_common::spectrum::megahertz;

use super::history::{History, columns};
use crate::{
    text::{fill, gettext},
    wave::measure::step,
};

/// Room for the levels of the scale.
const SCALE: f32 = 56.0;
/// Room above, for the marks.
const MARKS: f32 = 18.0;
const LEVELS: f32 = 190.0;
const RULER: f32 = 24.0;
const SWEEPS: f32 = 200.0;
/// Room for the name of a frequency.
const LABEL: f32 = 104.0;
/// The picture has room for at least these sweeps.
const LEAST_SWEEPS: usize = 40;

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct SpectrumChart {
        pub history: RefCell<History>,
        /// Position of the level that is read.
        pub cursor: Cell<Option<usize>>,
        /// The last sweeps for a width, until another one arrives.
        pub picture: RefCell<Option<(usize, gdk::MemoryTexture)>>,
        pub changed: RefCell<Option<Box<dyn Fn()>>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for SpectrumChart {
        const NAME: &'static str = "GlossaSpectrumChart";
        type Type = super::SpectrumChart;
        type ParentType = gtk::Widget;

        fn class_init(class: &mut Self::Class) {
            class.set_accessible_role(gtk::AccessibleRole::Img);
            class.set_css_name("spectrum");
        }
    }

    impl ObjectImpl for SpectrumChart {
        fn constructed(&self) {
            self.parent_constructed();
            let widget = self.obj();
            widget.set_focusable(true);
            widget.set_hexpand(true);
            widget.set_overflow(gtk::Overflow::Hidden);
            widget.connect_events();
        }
    }

    impl WidgetImpl for SpectrumChart {
        fn measure(&self, orientation: gtk::Orientation, _: i32) -> (i32, i32, i32, i32) {
            if orientation == gtk::Orientation::Horizontal {
                return (200, 600, -1, -1);
            }
            let height = (MARKS + LEVELS + RULER + SWEEPS) as i32;
            (height, height, -1, -1)
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            self.obj().draw(snapshot);
        }
    }
}

glib::wrapper! {
    pub struct SpectrumChart(ObjectSubclass<imp::SpectrumChart>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Default for SpectrumChart {
    fn default() -> Self {
        glib::Object::new()
    }
}

impl SpectrumChart {
    /// Runs `action` when what the cursor reads changes.
    pub fn connect_changed(&self, action: impl Fn() + 'static) {
        self.imp().changed.replace(Some(Box::new(action)));
    }

    pub fn clear(&self) {
        self.imp().history.take();
        self.imp().cursor.set(None);
        self.renew();
    }

    pub fn add(&self, sweep: &SpectrumSweep) {
        let own = self.imp();
        own.history.borrow_mut().add(sweep);
        let levels = own.history.borrow().len();
        own.cursor.set(own.cursor.get().filter(|at| *at < levels));
        self.renew();
    }

    /// Runs `action` with what is shown.
    pub fn with_history<T>(&self, action: impl FnOnce(&History) -> T) -> T {
        action(&self.imp().history.borrow())
    }

    fn renew(&self) {
        self.imp().picture.take();
        self.queue_draw();
        self.notify_change();
    }

    fn notify_change(&self) {
        if let Some(changed) = &*self.imp().changed.borrow() {
            changed();
        }
    }

    fn levels_width(&self) -> f32 {
        (self.width() as f32 - SCALE).max(1.0)
    }

    /// Position of the level under a point of the widget.
    fn level_at(&self, x: f64) -> Option<usize> {
        let count = self.imp().history.borrow().len();
        let part = (x - f64::from(SCALE)) / f64::from(self.levels_width());
        (count > 0).then(|| ((part.max(0.0) * count as f64) as usize).min(count - 1))
    }

    /// Reads the level at a position.
    pub fn place(&self, index: usize) {
        let own = self.imp();
        let count = own.history.borrow().len();
        own.cursor
            .set(count.checked_sub(1).map(|last| index.min(last)));
        self.queue_draw();
        self.notify_change();
    }

    /// Reads the level of a frequency.
    pub fn place_at(&self, hz: u64) {
        let near = self.imp().history.borrow().nearest(hz);
        if let Some(index) = near {
            self.place(index);
        }
    }

    pub fn tap(&self, x: f64) {
        if let Some(index) = self.level_at(x) {
            self.place(index);
        }
    }

    /// Does what a key means. Returns whether it means something.
    pub fn press_key(&self, key: gdk::Key) -> bool {
        let own = self.imp();
        let count = own.history.borrow().len();
        if count == 0 {
            return false;
        }
        let now = own.cursor.get();
        let from = now.unwrap_or(count / 2);
        let far = (count / 20).max(1);
        self.place(match key {
            // The first time it only appears.
            gdk::Key::Left | gdk::Key::Right if now.is_none() => from,
            gdk::Key::Left => from.saturating_sub(1),
            gdk::Key::Right => from + 1,
            gdk::Key::Page_Up => from.saturating_sub(far),
            gdk::Key::Page_Down => from + far,
            gdk::Key::Home => 0,
            gdk::Key::End => count - 1,
            _ => return false,
        });
        true
    }

    /// What the cursor reads, or nothing.
    #[must_use]
    pub fn reading(&self) -> String {
        let history = self.imp().history.borrow();
        let Some(index) = self.imp().cursor.get() else {
            return String::new();
        };
        let (Some((hz, highest, doubtful)), Some(now)) =
            (history.highest().get(index), history.last().get(index))
        else {
            return String::new();
        };
        let mut text = fill(
            &gettext("{frequency}: now {now} dB, highest {highest} dB"),
            &[
                ("frequency", &megahertz(*hz)),
                ("now", &format!("{now:.1}")),
                ("highest", &format!("{highest:.1}")),
            ],
        );
        if *doubtful {
            text += "\n";
            text += &super::doubt();
        }
        text
    }

    fn connect_events(&self) {
        let drag = gtk::GestureDrag::new();
        drag.connect_drag_begin(glib::clone!(
            #[weak(rename_to = chart)]
            self,
            move |_, x, _| {
                chart.grab_focus();
                chart.tap(x);
            }
        ));
        drag.connect_drag_update(glib::clone!(
            #[weak(rename_to = chart)]
            self,
            move |drag, x, y| {
                // Up and down is to scroll the page.
                if x.abs() > 8.0 && x.abs() > y.abs() {
                    drag.set_state(gtk::EventSequenceState::Claimed);
                }
                if let Some((start, _)) = drag.start_point() {
                    chart.tap(start + x);
                }
            }
        ));
        self.add_controller(drag);
        let keys = gtk::EventControllerKey::new();
        keys.connect_key_pressed(glib::clone!(
            #[weak(rename_to = chart)]
            self,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, _, _| {
                if chart.press_key(key) {
                    let priority = gtk::AccessibleAnnouncementPriority::Medium;
                    crate::widgets::announce(&chart, &chart.reading(), priority);
                    glib::Propagation::Stop
                } else {
                    glib::Propagation::Proceed
                }
            }
        ));
        self.add_controller(keys);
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
        let history = own.history.borrow();
        let color = self.color();
        let faint = color.with_alpha(0.15);
        let accent = adw::StyleManager::default().accent_color_rgba();
        let width = self.levels_width();
        let (low, high) = history.scale();
        let height_of = |level: f32| {
            let part = ((level - low) / (high - low)).clamp(0.0, 1.0);
            MARKS + LEVELS * (1.0 - part)
        };
        let lines = ((high - low) / 10.0).round() as u16;
        // At most five names.
        let each = lines.div_ceil(5).max(1);
        for line in (0..=lines).step_by(each.into()) {
            let level = low + f32::from(line) * 10.0;
            let y = height_of(level);
            snapshot.append_color(&faint, &graphene::Rect::new(SCALE, y, width, 1.0));
            let text = format!("{level:.0} dB");
            let y = (y - 9.0).max(0.0);
            self.write(snapshot, &text, [0.0, y, SCALE - 6.0], &color);
        }
        if history.is_empty() {
            return;
        }
        let area = graphene::Rect::new(SCALE, 0.0, width, self.height() as f32);
        snapshot.push_clip(&area);
        snapshot.save();
        snapshot.translate(&graphene::Point::new(SCALE, 0.0));
        self.draw_ruler(snapshot, history.highest(), &color, &faint);
        self.draw_marks(snapshot, history.highest(), &color);
        let place = |index| (index as f32 + 0.5) * width / history.len() as f32;
        let cursor = own.cursor.get().map(place);
        if let Some(x) = cursor {
            // Under the levels, which it must not hide.
            let line = graphene::Rect::new(x - 1.5, MARKS, 3.0, LEVELS);
            snapshot.append_color(&color.with_alpha(0.3), &line);
        }
        let highest: Vec<_> = history.highest().iter().map(|own| own.1).collect();
        for (levels, thick, color) in [
            (&highest[..], 1.0, color.with_alpha(0.6)),
            (history.last(), 1.5, accent),
        ] {
            let points = columns(levels, width as usize);
            let line = gsk::PathBuilder::new();
            let count = points.len() as f32;
            for (index, level) in points.into_iter().enumerate() {
                let (x, y) = ((index as f32 + 0.5) * width / count, height_of(level));
                if index == 0 {
                    line.move_to(x, y);
                } else {
                    line.line_to(x, y);
                }
            }
            snapshot.append_stroke(&line.to_path(), &gsk::Stroke::new(thick), &color);
        }
        self.draw_sweeps(snapshot, &history, width);
        if let Some(x) = cursor {
            // At both sides, so that the signal stays visible.
            let top = MARKS + LEVELS + RULER;
            for x in [x - 5.0, x + 4.0] {
                let line = graphene::Rect::new(x, top, 1.0, SWEEPS);
                snapshot.append_color(&gdk::RGBA::WHITE, &line);
            }
        }
        snapshot.restore();
        snapshot.pop();
    }

    fn draw_ruler(
        &self,
        snapshot: &gtk::Snapshot,
        levels: &[(u64, f32, bool)],
        color: &gdk::RGBA,
        faint: &gdk::RGBA,
    ) {
        let (Some(first), Some(last)) = (levels.first(), levels.last()) else {
            return;
        };
        let width = f64::from(self.levels_width());
        let hertz = (last.0 - first.0).max(1) as f64 * (1.0 + 1.0 / levels.len() as f64);
        let step = step(f64::from(LABEL) * hertz / width).max(1.0);
        let mut mark = (first.0 as f64 / step).ceil() * step;
        while mark < first.0 as f64 + hertz {
            let x = ((mark - first.0 as f64) / hertz * width) as f32;
            let line = graphene::Rect::new(x, MARKS, 1.0, LEVELS + RULER);
            snapshot.append_color(faint, &line);
            // A part of a number would be another number.
            if x + LABEL <= width as f32 {
                let y = MARKS + LEVELS + 2.0;
                self.write(
                    snapshot,
                    &megahertz(mark as u64),
                    [x + 4.0, y, LABEL - 6.0],
                    color,
                );
            }
            mark += step;
        }
    }

    /// A mark over each group of levels that the receiver can have produced.
    fn draw_marks(&self, snapshot: &gtk::Snapshot, levels: &[(u64, f32, bool)], color: &gdk::RGBA) {
        let width = self.levels_width() / levels.len() as f32;
        let (mut from, mut free) = (0, 0.0);
        for group in levels.chunk_by(|a, b| a.2 == b.2) {
            let left = from as f32 * width;
            let size = group.len() as f32 * width;
            from += group.len();
            if !group[0].2 {
                continue;
            }
            let area = graphene::Rect::new(left, MARKS, size.max(1.0), LEVELS);
            snapshot.append_color(&color.with_alpha(0.12), &area);
            let middle = left + size / 2.0;
            let shape = gsk::PathBuilder::new();
            shape.move_to(middle - 3.5, MARKS - 5.0);
            shape.line_to(middle + 3.5, MARKS - 5.0);
            shape.line_to(middle, MARKS);
            shape.close();
            snapshot.append_fill(&shape.to_path(), gsk::FillRule::Winding, color);
            // Many of them would cover each other. The shape is always there.
            if middle + 5.0 >= free {
                self.write(snapshot, "?", [middle + 5.0, 0.0, 12.0], color);
                free = middle + 17.0;
            }
        }
    }

    fn draw_sweeps(&self, snapshot: &gtk::Snapshot, history: &History, width: f32) {
        let mut kept = self.imp().picture.borrow_mut();
        let wanted = width as usize;
        if kept.as_ref().is_none_or(|(own, _)| *own != wanted) {
            let (picture, wide, high) = history.picture(wanted, SWEEPS as usize);
            let texture = gdk::MemoryTexture::new(
                i32::try_from(wide).unwrap_or(1),
                i32::try_from(high).unwrap_or(1),
                gdk::MemoryFormat::R8g8b8,
                &glib::Bytes::from_owned(picture),
                wide * 3,
            );
            *kept = Some((wanted, texture));
        }
        if let Some((_, texture)) = &*kept {
            let top = MARKS + LEVELS + RULER;
            let rows = texture.height() as f32;
            let height = SWEEPS * rows / rows.max(LEAST_SWEEPS as f32);
            let area = graphene::Rect::new(0.0, top, width, height);
            snapshot.append_scaled_texture(texture, gsk::ScalingFilter::Nearest, &area);
        }
    }
}
