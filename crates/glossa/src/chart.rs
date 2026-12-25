// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! A value over time, with one unit. Where there is no value there is no line.

use std::{cell::RefCell, collections::VecDeque, rc::Rc};

use adw::prelude::*;

/// Points that are kept.
pub const LIMIT: usize = 300;

/// A value, and whether it is too old to describe this moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub value: f64,
    pub old: bool,
}

pub struct Chart {
    pub root: gtk::Box,
    area: gtk::DrawingArea,
    points: Rc<RefCell<VecDeque<Option<Point>>>>,
}

impl Chart {
    /// `name` says what it is, and the range has the same unit as the values.
    #[must_use]
    pub fn new(name: &str, unit: &str, (lowest, highest): (f64, f64)) -> Self {
        let root = gtk::Box::new(gtk::Orientation::Vertical, 3);
        let title = gtk::Label::builder()
            .label(name)
            .xalign(0.0)
            .wrap(true)
            .css_classes(["heading"])
            .build();
        root.append(&title);
        let points = Rc::new(RefCell::new(VecDeque::new()));
        let area = gtk::DrawingArea::builder()
            .content_height(110)
            .hexpand(true)
            .accessible_role(gtk::AccessibleRole::Img)
            .build();
        area.update_property(&[gtk::accessible::Property::Label(name)]);
        let own = Rc::clone(&points);
        area.set_draw_func(move |area, context, width, height| {
            let size = (f64::from(width), f64::from(height));
            let color = area.color();
            let accent = adw::StyleManager::default().accent_color_rgba();
            // A drawing that fails is only a chart without a part.
            let _ = draw(
                context,
                size,
                (lowest, highest),
                &own.borrow(),
                &color,
                &accent,
            );
        });
        let limits = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .build();
        for (value, align) in [(highest, gtk::Align::Start), (lowest, gtk::Align::End)] {
            let label = gtk::Label::builder()
                .label(format!("{value} {unit}"))
                .xalign(1.0)
                .valign(align)
                .vexpand(true)
                .css_classes(["caption", "numeric"])
                .build();
            limits.append(&label);
        }
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        line.append(&limits);
        line.append(&area);
        root.append(&line);
        Self { root, area, points }
    }

    /// Adds the next value, or its absence.
    pub fn push(&self, point: Option<Point>) {
        let mut points = self.points.borrow_mut();
        points.push_back(point);
        if points.len() > LIMIT {
            points.pop_front();
        }
        drop(points);
        self.area.queue_draw();
    }

    #[must_use]
    pub fn points(&self) -> Vec<Option<Point>> {
        self.points.borrow().iter().copied().collect()
    }
}

fn draw(
    context: &gtk::cairo::Context,
    (width, height): (f64, f64),
    (lowest, highest): (f64, f64),
    points: &VecDeque<Option<Point>>,
    color: &gtk::gdk::RGBA,
    accent: &gtk::gdk::RGBA,
) -> Result<(), gtk::cairo::Error> {
    let paint = |color: &gtk::gdk::RGBA, alpha: f64| {
        let [red, green, blue] = [color.red(), color.green(), color.blue()].map(f64::from);
        context.set_source_rgba(red, green, blue, alpha);
    };
    paint(color, 0.3);
    context.set_line_width(1.0);
    for part in 0..=4 {
        let y = (height * f64::from(part) / 4.0)
            .clamp(0.5, height - 0.5)
            .round()
            - 0.5;
        context.move_to(0.0, y.max(0.5));
        context.line_to(width, y.max(0.5));
    }
    context.stroke()?;

    // The newest is at the right, and there is room for at least a minute.
    let room = points.len().max(60);
    #[allow(clippy::cast_precision_loss, reason = "there are 300 points at most")]
    let x = |index: usize| width * (index + 1 + room - points.len()) as f64 / room as f64;
    let y = |value: f64| {
        let part = (value - lowest) / (highest - lowest);
        height - 2.0 - part.clamp(0.0, 1.0) * (height - 4.0)
    };
    context.set_line_width(2.0);
    let mut before: Option<(f64, f64)> = None;
    for (index, point) in points.iter().enumerate() {
        let Some(point) = point else {
            before = None;
            continue;
        };
        let here = (x(index), y(point.value));
        paint(accent, if point.old { 0.35 } else { 1.0 });
        let from = before.unwrap_or((here.0 - 1.5, here.1));
        context.move_to(from.0, from.1);
        context.line_to(here.0, here.1);
        context.stroke()?;
        before = Some(here);
    }
    Ok(())
}
