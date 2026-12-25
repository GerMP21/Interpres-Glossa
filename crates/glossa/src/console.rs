// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! A form for operations over a bus, described by each protocol. Writing always
//! looks different from reading, with words and an icon.

use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    rc::Rc,
};

use adw::prelude::*;
use gtk::{accessible::Property, glib};

use crate::{
    log::{clock, now_ns, printable},
    text::{fill, gettext},
    widgets::{Caption, CommandLine},
};

/// Operations that the history keeps. The session has all of them.
const REMEMBERED: usize = 100;

/// What a field accepts.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    /// An I2C address of 7 bits.
    Address,
    /// The number of a register. With more than two digits it takes two bytes.
    Register,
    /// Bytes to send.
    Bytes,
    /// A decimal number from 1 to the limit.
    Count(u32),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Value {
    /// The field may be empty and it is.
    Nothing,
    Address(u8),
    Register {
        number: u16,
        bytes: u8,
    },
    Bytes(Vec<u8>),
    Count(u32),
}

pub struct Field {
    pub label: String,
    pub kind: Kind,
    pub optional: bool,
    pub initial: &'static str,
}

pub struct Operation {
    pub name: String,
    /// Text of the button that does it.
    pub button: String,
    /// Whether it changes something in the device.
    pub writes: bool,
    /// Positions of its fields, which operations can share.
    pub fields: Vec<usize>,
}

/// Understands the text of a field, or explains what it accepts.
///
/// # Errors
///
/// Fails if the text is not valid. An empty text is only valid if it is optional.
pub fn parse(text: &str, kind: Kind, optional: bool) -> Result<Value, String> {
    let digits: String = text.split_whitespace().collect();
    let digits = digits.strip_prefix("0x").unwrap_or(&digits);
    if digits.is_empty() && optional {
        return Ok(Value::Nothing);
    }
    match kind {
        Kind::Address => match u8::from_str_radix(digits, 16) {
            Ok(address @ 0x08..=0x77) if !digits.starts_with('+') => Ok(Value::Address(address)),
            _ => Err(gettext(
                "The address has 7 bits: from 08 to 77 in hexadecimal. If the datasheet gives \
                 two addresses, for writing and reading, use half of the first one.",
            )),
        },
        Kind::Register => {
            let number = u16::from_str_radix(digits, 16).ok();
            match number.filter(|_| digits.len() <= 4 && !digits.starts_with('+')) {
                Some(number) => Ok(Value::Register {
                    number,
                    bytes: if digits.len() > 2 { 2 } else { 1 },
                }),
                None => Err(gettext(
                    "The register is a hexadecimal number, such as F4. With three or four digits, \
                     such as 0010, it is sent as two bytes.",
                )),
            }
        }
        Kind::Bytes => bytes(digits)
            .map(Value::Bytes)
            .ok_or_else(|| gettext("Bytes are pairs of hexadecimal digits, such as 27 or 01 FF.")),
        Kind::Count(limit) => match digits.parse() {
            Ok(count) if (1..=limit).contains(&count) => Ok(Value::Count(count)),
            _ => Err(fill(
                &gettext("The count is a decimal number from 1 to {limit}."),
                &[("limit", &limit.to_string())],
            )),
        },
    }
}

/// Bytes from pairs of hexadecimal digits, at least one.
#[must_use]
pub fn bytes(digits: &str) -> Option<Vec<u8>> {
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let (pairs, rest) = digits.as_bytes().as_chunks::<2>();
    let pair = |pair: &[u8; 2]| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok();
    pairs
        .iter()
        .map(pair)
        .collect::<Option<_>>()
        .filter(|_| rest.is_empty())
}

/// An operation in words, and as a command of the terminal.
pub struct Described {
    pub text: String,
    pub command: String,
}

/// Describes an operation with its values, before it is done.
type Preview = Box<dyn Fn(usize, &[Value]) -> Described>;
/// What was read, or why it failed. Nothing if the user decided not to do it.
pub type Done = Option<Result<String, String>>;
/// Does it. The form cannot be used until it ends.
type Run = Box<dyn Fn(usize, Vec<Value>) -> glib::JoinHandle<Done>>;

/// An operation that was done, with what was written in its fields.
struct Past {
    operation: usize,
    texts: Vec<(usize, glib::GString)>,
    row: adw::ActionRow,
}

pub struct Console {
    pub root: gtk::Box,
    /// What was done, from the newest.
    pub history: gtk::Box,
    list: gtk::ListBox,
    past: RefCell<VecDeque<Rc<Past>>>,
    fields: Vec<(Field, adw::EntryRow)>,
    operations: Vec<(Operation, gtk::ToggleButton)>,
    chosen: Cell<usize>,
    /// The field that the keypad writes in.
    target: Cell<usize>,
    help: gtk::Label,
    preview: gtk::Label,
    command: CommandLine,
    button: gtk::Button,
    caption: Caption,
    describe: Preview,
    run: Run,
    busy: Cell<bool>,
    values: RefCell<Option<Vec<Value>>>,
}

impl Console {
    #[must_use]
    pub fn new(
        fields: Vec<Field>,
        operations: Vec<Operation>,
        describe: Preview,
        run: Run,
    ) -> Rc<Self> {
        let root = gtk::Box::new(gtk::Orientation::Vertical, 12);
        let chooser = gtk::Box::builder()
            .homogeneous(true)
            .css_classes(["linked"])
            .build();
        root.append(&chooser);
        let mut toggles: Vec<(Operation, gtk::ToggleButton)> = Vec::new();
        for operation in operations {
            let caption = Caption::new(icon(operation.writes), &operation.name);
            let toggle = gtk::ToggleButton::builder().child(&caption.root).build();
            toggle.set_group(toggles.first().map(|(_, first)| first));
            chooser.append(&toggle);
            toggles.push((operation, toggle));
        }
        chooser.set_visible(toggles.len() > 1);
        let group = adw::PreferencesGroup::new();
        let rows: Vec<_> = fields
            .into_iter()
            .map(|field| {
                let row = adw::EntryRow::builder()
                    .title(&field.label)
                    .text(field.initial)
                    // The form has its own keypad.
                    .input_hints(gtk::InputHints::INHIBIT_OSK | gtk::InputHints::NO_SPELLCHECK)
                    .css_classes(["monospace"])
                    .build();
                group.add(&row);
                (field, row)
            })
            .collect();
        root.append(&group);
        let wrapped = |class: &str| {
            let label = gtk::Label::builder()
                .wrap(true)
                .wrap_mode(gtk::pango::WrapMode::WordChar)
                .xalign(0.0)
                .build();
            label.add_css_class(class);
            root.append(&label);
            label
        };
        let (help, preview) = (wrapped("caption"), wrapped("monospace"));
        let keypad = gtk::Grid::builder()
            .column_homogeneous(true)
            .row_spacing(4)
            .column_spacing(4)
            .build();
        root.append(&keypad);
        let caption = Caption::new("", "");
        let button = gtk::Button::builder()
            .child(&caption.root)
            .css_classes(["pill"])
            .build();
        root.append(&button);
        let command = CommandLine::new();
        root.append(&command.root);

        let history = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .visible(false)
            .build();
        let title = adw::PreferencesGroup::builder()
            .title(gettext("History"))
            .description(gettext(
                "Choose an operation to fill the form with it. Nothing is sent.",
            ))
            .build();
        let list = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .css_classes(["boxed-list"])
            .build();
        list.update_property(&[Property::Label(&gettext("History"))]);
        title.add(&list);
        history.append(&title);

        let console = Rc::new(Self {
            root,
            history,
            list,
            past: RefCell::default(),
            fields: rows,
            operations: toggles,
            chosen: Cell::new(0),
            target: Cell::new(0),
            help,
            preview,
            command,
            button,
            caption,
            describe,
            run,
            busy: Cell::new(false),
            values: RefCell::default(),
        });
        console.connect(&keypad);
        console.operations[0].1.set_active(true);
        console.choose(0);
        console
    }

    fn connect(self: &Rc<Self>, keypad: &gtk::Grid) {
        for (index, (_, toggle)) in self.operations.iter().enumerate() {
            let console = Rc::downgrade(self);
            toggle.connect_toggled(move |toggle| {
                if let Some(console) = console.upgrade().filter(|_| toggle.is_active()) {
                    console.choose(index);
                }
            });
        }
        for (index, (_, row)) in self.fields.iter().enumerate() {
            let console = Rc::downgrade(self);
            row.connect_changed(move |_| {
                if let Some(console) = console.upgrade() {
                    console.check();
                }
            });
            let console = Rc::downgrade(self);
            let focus = gtk::EventControllerFocus::new();
            focus.connect_enter(move |_| {
                if let Some(console) = console.upgrade() {
                    console.target.set(index);
                }
            });
            row.add_controller(focus);
        }
        for (position, digit) in "0123456789ABCDEF".chars().enumerate() {
            let console = Rc::downgrade(self);
            let key = key(&digit.to_string(), &digit.to_string());
            key.connect_clicked(move |_| {
                if let Some(console) = console.upgrade() {
                    let row = &console.fields[console.target.get()].1;
                    row.delete_selection();
                    let mut place = row.position();
                    row.insert_text(&digit.to_string(), &mut place);
                    row.set_position(place);
                }
            });
            let position = i32::try_from(position).expect("it is small");
            keypad.attach(&key, position % 6, position / 6, 1, 1);
        }
        let console = Rc::downgrade(self);
        let erase = key("⌫", &gettext("Delete"));
        erase.connect_clicked(move |_| {
            if let Some(console) = console.upgrade() {
                let row = &console.fields[console.target.get()].1;
                let place = row.position();
                if row.selection_bounds().is_some() {
                    row.delete_selection();
                } else if place > 0 {
                    row.delete_text(place - 1, place);
                }
            }
        });
        keypad.attach(&erase, 4, 2, 1, 1);
        let console = Rc::downgrade(self);
        let next = key("⇥", &gettext("Next field"));
        next.connect_clicked(move |_| {
            if let Some(console) = console.upgrade() {
                console.next_field();
            }
        });
        keypad.attach(&next, 5, 2, 1, 1);
        let console = Rc::downgrade(self);
        self.button.connect_clicked(move |_| {
            if let Some(console) = console.upgrade() {
                console.start();
            }
        });
    }

    fn operation(&self) -> &Operation {
        &self.operations[self.chosen.get()].0
    }

    fn choose(&self, index: usize) {
        self.chosen.set(index);
        let operation = self.operation();
        for (position, (_, row)) in self.fields.iter().enumerate() {
            row.set_visible(operation.fields.contains(&position));
        }
        if !operation.fields.contains(&self.target.get()) {
            self.target.set(operation.fields[0]);
        }
        self.caption
            .icon
            .set_icon_name(Some(icon(operation.writes)));
        self.caption.label.set_label(&operation.button);
        self.button
            .update_property(&[Property::Label(&operation.button)]);
        let (class, other) = if operation.writes {
            ("destructive-action", "suggested-action")
        } else {
            ("suggested-action", "destructive-action")
        };
        self.button.add_css_class(class);
        self.button.remove_css_class(other);
        self.check();
    }

    /// Checks the fields and shows what would be done.
    pub fn check(&self) {
        let (mut values, mut problem) = (Vec::new(), None);
        for position in &self.operation().fields {
            let (field, row) = &self.fields[*position];
            let text = row.text();
            let value = parse(&text, field.kind, field.optional);
            // An empty field is only missing, not wrong.
            let wrong = value.is_err() && !text.is_empty();
            if wrong {
                row.add_css_class("error");
            } else {
                row.remove_css_class("error");
            }
            match value {
                Ok(value) => values.push(value),
                Err(_) if problem.is_some() => {}
                Err(help) => problem = Some(help),
            }
        }
        self.help.set_visible(problem.is_some());
        self.preview.set_visible(problem.is_none());
        self.button
            .set_sensitive(problem.is_none() && !self.busy.get());
        if let Some(problem) = problem {
            self.help.set_label(&problem);
            self.command.show("");
            self.values.replace(None);
        } else {
            let described = (self.describe)(self.chosen.get(), &values);
            self.preview.set_label(&described.text);
            self.command.show(&described.command);
            self.values.replace(Some(values));
        }
    }

    fn start(self: &Rc<Self>) {
        let Some(values) = self.values.borrow().clone() else {
            return;
        };
        self.busy.set(true);
        self.button.set_sensitive(false);
        let operation = self.chosen.get();
        let text = self.preview.label();
        let texts = self.operations[operation].0.fields.iter();
        let texts: Vec<_> = texts
            .map(|field| (*field, self.fields[*field].1.text()))
            .collect();
        let time = clock(now_ns());
        let work = (self.run)(operation, values);
        let console = Rc::clone(self);
        glib::spawn_future_local(async move {
            if let Ok(Some(done)) = work.await {
                console.remember(operation, texts, &text, &time, &done);
            }
            console.busy.set(false);
            console.check();
        });
    }

    fn remember(
        self: &Rc<Self>,
        operation: usize,
        texts: Vec<(usize, glib::GString)>,
        text: &str,
        time: &str,
        done: &Result<String, String>,
    ) {
        let (Ok(result) | Err(result)) = done;
        let row = adw::ActionRow::builder()
            .use_markup(false)
            .title(text)
            .subtitle(format!("{time}\n{}", printable(result)))
            .activatable(true)
            .build();
        let symbol = match done {
            Ok(_) => icon(self.operations[operation].0.writes),
            Err(_) => "dialog-warning-symbolic",
        };
        let symbol = gtk::Image::from_icon_name(symbol);
        symbol.set_accessible_role(gtk::AccessibleRole::Presentation);
        row.add_prefix(&symbol);
        let past = Rc::new(Past {
            operation,
            texts,
            row: row.clone(),
        });
        let console = Rc::downgrade(self);
        let own = Rc::downgrade(&past);
        row.connect_activated(move |_| {
            if let (Some(console), Some(past)) = (console.upgrade(), own.upgrade()) {
                console.recall(&past);
            }
        });
        self.list.prepend(&row);
        let mut all = self.past.borrow_mut();
        all.push_front(past);
        while all.len() > REMEMBERED {
            if let Some(oldest) = all.pop_back() {
                self.list.remove(&oldest.row);
            }
        }
        self.history.set_visible(true);
    }

    /// Fills the form with an earlier operation, and only that.
    fn recall(&self, past: &Past) {
        self.operations[past.operation].1.set_active(true);
        for (field, text) in &past.texts {
            self.fields[*field].1.set_text(text);
        }
        self.button.grab_focus();
    }

    fn next_field(&self) {
        let fields = &self.operation().fields;
        let place = fields.iter().position(|field| *field == self.target.get());
        let next = fields[(place.unwrap_or(0) + 1) % fields.len()];
        self.target.set(next);
        self.fields[next].1.grab_focus();
    }

    /// Fills a field from another part of the screen.
    pub fn fill(&self, field: usize, text: &str) {
        self.fields[field].1.set_text(text);
    }

    /// The current value of a field, if it is valid.
    #[must_use]
    pub fn value(&self, field: usize) -> Option<Value> {
        let (field, row) = &self.fields[field];
        parse(&row.text(), field.kind, field.optional).ok()
    }
}

fn icon(writes: bool) -> &'static str {
    if writes {
        "document-edit-symbolic"
    } else {
        "folder-download-symbolic"
    }
}

fn key(text: &str, name: &str) -> gtk::Button {
    let key = gtk::Button::builder()
        .label(text)
        .height_request(44)
        .focus_on_click(false)
        .css_classes(["monospace"])
        .build();
    key.update_property(&[Property::Label(name)]);
    key
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_seven_bit_addresses_are_accepted() {
        for text in ["76", "0x76", " 7 6 "] {
            assert_eq!(parse(text, Kind::Address, false), Ok(Value::Address(0x76)));
        }
        for text in ["A0", "0xA0", "78", "07", "", "+8", "G1", "176"] {
            let help = parse(text, Kind::Address, false).unwrap_err();
            assert!(help.contains("7 bits"), "{text}");
        }
    }

    #[test]
    fn the_digits_choose_the_size_of_a_register() {
        let register = |text| parse(text, Kind::Register, true);
        let value = |number, bytes| Ok(Value::Register { number, bytes });
        assert_eq!(register("F4"), value(0xf4, 1));
        assert_eq!(register("0010"), value(0x10, 2));
        assert_eq!(register(""), Ok(Value::Nothing));
        assert!(register("10000").is_err() && register("xyz").is_err());
        assert!(parse("", Kind::Register, false).is_err());
    }

    #[test]
    fn bytes_are_exact() {
        let bytes = |text| parse(text, Kind::Bytes, false);
        assert_eq!(bytes("01 ff"), Ok(Value::Bytes(vec![1, 255])));
        assert_eq!(bytes("01FF0"), bytes("1"));
        for text in ["", "1", "0g", "+1", "é"] {
            assert!(bytes(text).is_err(), "{text}");
        }
    }

    #[test]
    fn counts_are_decimal() {
        let count = |text| parse(text, Kind::Count(64), false);
        assert_eq!(count("10"), Ok(Value::Count(10)));
        for text in ["0", "65", "A", ""] {
            assert!(count(text).is_err());
        }
    }
}
