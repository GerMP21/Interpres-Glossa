// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What a serial port receives, as text or as bytes. The text can have colours,
//! but nothing that arrives can make Glossa do anything.

use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    fmt::Write as _,
    rc::Rc,
    time::Duration,
};

use adw::prelude::*;
use gtk::{accessible::Property, glib};

use crate::{
    log::{Content, Inbox, LIMIT, Line, LogView, announce_note, clock},
    text::gettext,
};

/// Bytes in a row of the hexadecimal view, which must fit in a phone.
const ROW: usize = 8;
/// Longer lines are divided, because GTK becomes slow with them.
const LONGEST: usize = 2000;
/// A sequence that is not complete with this many bytes is only text.
const LONGEST_SEQUENCE: usize = 32;
const FRAME: Duration = Duration::from_millis(16);

/// The appearance that a device may choose.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Style {
    pub bold: bool,
    /// From 0, black, to 7, white, in the usual order.
    pub color: Option<u8>,
}

/// Turns bytes into text in which every one can be seen, except the colours that
/// were applied and the ends of line.
#[derive(Default)]
pub struct Decoder {
    /// The start of a character or a sequence.
    pending: Vec<u8>,
    after_cr: bool,
    style: Style,
    column: usize,
    /// Whether something of the current line arrived, even if it cannot be seen.
    begun: bool,
}

type Piece = (String, Style);

impl Decoder {
    pub fn add(&mut self, bytes: &[u8]) -> Vec<Piece> {
        let mut pending = std::mem::take(&mut self.pending);
        pending.extend(bytes);
        let mut rest = &pending[..];
        let mut pieces = Vec::new();
        while !rest.is_empty() {
            // The second half of an end of line is not of the next one.
            self.begun |= !(self.after_cr && rest[0] == b'\n');
            if rest[0] == 0x1b {
                match sequence(rest) {
                    Sequence::Partial => break,
                    Sequence::Colors(length) => {
                        let parameters = &rest[2..length - 1];
                        if let Some(style) = restyle(self.style, parameters) {
                            self.style = style;
                            rest = &rest[length..];
                            continue;
                        }
                    }
                    Sequence::Other => {}
                }
            }
            let start = &rest[..rest.len().min(4)];
            let valid = match std::str::from_utf8(start) {
                Ok(text) => text,
                Err(error) if error.valid_up_to() > 0 => {
                    std::str::from_utf8(&start[..error.valid_up_to()]).unwrap_or_default()
                }
                Err(error) if error.error_len().is_none() => break,
                Err(_) => "",
            };
            if let Some(character) = valid.chars().next() {
                self.put(character, &mut pieces);
                rest = &rest[character.len_utf8()..];
            } else {
                self.push(&format!("\\x{:02x}", rest[0]), &mut pieces);
                rest = &rest[1..];
            }
        }
        self.pending = rest.to_vec();
        pieces
    }

    /// What arrived and is not complete, which also has to be seen.
    #[must_use]
    pub fn unfinished(&self) -> String {
        self.pending.iter().fold(String::new(), |mut text, byte| {
            match byte {
                0x1b => text.push('␛'),
                0x20..0x7f => text.push(char::from(*byte)),
                // Writing to a `String` cannot fail.
                _ => drop(write!(text, "\\x{byte:02x}")),
            }
            text
        })
    }

    /// Something that Glossa says, in its own line.
    fn note(&mut self, note: &str) -> Vec<Piece> {
        let mut text = self.unfinished();
        self.pending.clear();
        if self.column > 0 || !text.is_empty() {
            text.push('\n');
        }
        self.after_cr = false;
        self.column = 0;
        self.begun = false;
        let bold = Style {
            bold: true,
            color: None,
        };
        vec![(text, self.style), (format!("⚠ {note}\n"), bold)]
    }

    fn put(&mut self, character: char, pieces: &mut Vec<Piece>) {
        let new_line = character == '\n';
        // A carriage return alone also starts a line.
        if std::mem::replace(&mut self.after_cr, character == '\r') && !new_line {
            self.end_line(pieces);
            self.begun = true;
        }
        match character {
            '\r' => {}
            '\n' => self.end_line(pieces),
            '\t' => self.push("\t", pieces),
            '\0'..='\u{1f}' => {
                let symbol = char::from_u32(0x2400 + u32::from(character));
                self.push(
                    symbol.unwrap_or('\u{fffd}').encode_utf8(&mut [0; 4]),
                    pieces,
                );
            }
            '\u{7f}' => self.push("␡", pieces),
            // The other controls, and those that reorder or hide text.
            '\u{80}'..='\u{9f}'
            | '\u{200b}'..='\u{200f}'
            | '\u{2028}'..='\u{202e}'
            | '\u{2060}'..='\u{2069}'
            | '\u{feff}' => {
                self.push(&format!("\\u{{{:x}}}", u32::from(character)), pieces);
            }
            _ => self.push(character.encode_utf8(&mut [0; 4]), pieces),
        }
    }

    fn end_line(&mut self, pieces: &mut Vec<Piece>) {
        self.append("\n", pieces);
        self.column = 0;
        self.begun = false;
    }

    fn push(&mut self, text: &str, pieces: &mut Vec<Piece>) {
        if self.column >= LONGEST {
            self.append("\n↪", pieces);
            self.column = 0;
        }
        self.append(text, pieces);
        self.column += 1;
    }

    fn append(&self, text: &str, pieces: &mut Vec<Piece>) {
        match pieces.last_mut() {
            Some((last, style)) if *style == self.style => last.push_str(text),
            _ => pieces.push((text.to_owned(), self.style)),
        }
    }
}

enum Sequence {
    Partial,
    /// Colours, with this length.
    Colors(usize),
    Other,
}

/// What an escape character starts.
fn sequence(bytes: &[u8]) -> Sequence {
    match bytes.get(1) {
        None => return Sequence::Partial,
        Some(b'[') => {}
        Some(_) => return Sequence::Other,
    }
    let is_parameter = |byte: &u8| byte.is_ascii_digit() || *byte == b';';
    let parameters = bytes[2..].iter().take_while(|b| is_parameter(b)).count();
    match bytes.get(2 + parameters) {
        Some(b'm') => Sequence::Colors(parameters + 3),
        None if bytes.len() < LONGEST_SEQUENCE => Sequence::Partial,
        _ => Sequence::Other,
    }
}

/// The new style, or nothing if it asks for something else, which is then shown.
fn restyle(mut style: Style, parameters: &[u8]) -> Option<Style> {
    for parameter in std::str::from_utf8(parameters).ok()?.split(';') {
        let code: u8 = if parameter.is_empty() {
            0
        } else {
            parameter.parse().ok()?
        };
        match code {
            0 => style = Style::default(),
            1 => style.bold = true,
            22 => style.bold = false,
            30..=37 => style.color = Some(code - 30),
            39 => style.color = None,
            90..=97 => style.color = Some(code - 90),
            _ => return None,
        }
    }
    Some(style)
}

/// Colours that can be read over each background.
const LIGHT: [&str; 8] = [
    "#5e5c64", "#a51d2d", "#1b6b3a", "#7a5200", "#1a5fb4", "#813d9c", "#0b6b72", "#5e5c64",
];
const DARK: [&str; 8] = [
    "#b0afac", "#ff9a9a", "#8ff0a4", "#f9f06b", "#99c1f1", "#e5a5f0", "#8be9e0", "#f6f5f4",
];

/// Everything that arrived, up to a limit that both views share.
#[derive(Default)]
struct Store {
    lines: VecDeque<Line>,
    /// How many rows it takes in the hexadecimal view.
    rows: usize,
}

fn rows(line: &Line) -> usize {
    match &line.content {
        Content::Data(data) => data.len().div_ceil(ROW),
        Content::Event { .. } | Content::Note(_) => 1,
    }
}

/// Divides what arrived together into rows.
fn divide(line: &Line) -> Vec<Line> {
    match &line.content {
        Content::Data(data) => data
            .chunks(ROW)
            .map(|part| Line {
                time_ns: line.time_ns,
                content: Content::Data(part.into()),
            })
            .collect(),
        Content::Event { .. } | Content::Note(_) => vec![line.clone()],
    }
}

pub struct Terminal {
    pub root: gtk::Stack,
    inbox: Inbox,
    store: RefCell<Store>,
    decoder: RefCell<Decoder>,
    /// Characters at the end that the next bytes may replace.
    unfinished: Cell<i32>,
    text: gtk::TextView,
    hex: LogView,
    /// Whether every line starts with its time.
    times: Cell<bool>,
    /// When the line that is arriving started, until its time is written.
    started: Cell<Option<u64>>,
    /// Whether the next text is the first of a line.
    at_start: Cell<bool>,
    /// Whether the text shows what arrives.
    follows: Cell<bool>,
}

impl Terminal {
    #[must_use]
    pub fn new() -> Rc<Self> {
        let text = gtk::TextView::builder()
            .editable(false)
            .cursor_visible(false)
            .monospace(true)
            .wrap_mode(gtk::WrapMode::Char)
            .left_margin(12)
            .right_margin(12)
            .top_margin(6)
            .bottom_margin(6)
            .build();
        text.update_property(&[Property::Label(&gettext("Received text"))]);
        let scrolled = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .child(&text)
            .build();
        let hex = LogView::default();
        hex.show_times(false);
        let root = gtk::Stack::new();
        root.add_named(&scrolled, Some("text"));
        root.add_named(&hex, Some("hex"));
        create_tags(&text.buffer());
        let terminal = Rc::new(Self {
            root,
            inbox: Inbox::new(LIMIT),
            store: RefCell::default(),
            decoder: RefCell::default(),
            unfinished: Cell::default(),
            text,
            hex,
            times: Cell::default(),
            started: Cell::default(),
            at_start: Cell::new(true),
            follows: Cell::new(true),
        });
        let position = scrolled.vadjustment();
        let weak = Rc::downgrade(&terminal);
        position.connect_value_changed(move |position| {
            if let Some(terminal) = weak.upgrade() {
                let left = position.upper() - position.page_size() - position.value();
                terminal.follows.set(left < 40.0);
            }
        });
        // The keyboard of a phone takes half of the screen.
        let weak = Rc::downgrade(&terminal);
        position.connect_page_size_notify(move |_| {
            if let Some(terminal) = weak.upgrade().filter(|t| t.follows.get()) {
                terminal.go_to_end();
            }
        });
        let (weak, inbox) = (Rc::downgrade(&terminal), terminal.inbox.clone());
        glib::spawn_future_local(async move {
            loop {
                inbox.arrived().await;
                match weak.upgrade() {
                    Some(terminal) => terminal.receive(),
                    None => return,
                }
                glib::timeout_future(FRAME).await;
            }
        });
        terminal
    }

    /// Where to leave what arrives, from any thread.
    #[must_use]
    pub fn inbox(&self) -> Inbox {
        self.inbox.clone()
    }

    pub fn clear(&self) {
        let _ = self.inbox.take();
        self.store.take();
        self.follows.set(true);
        self.show_again();
    }

    /// Changes the view. Both show the same bytes.
    pub fn show_hex(&self, hex: bool) {
        self.root
            .set_visible_child_name(if hex { "hex" } else { "text" });
        self.follows.set(true);
        self.show_again();
    }

    /// Shows or hides when each line started to arrive. The bytes are the same.
    pub fn show_times(&self, show: bool) {
        self.times.set(show);
        self.hex.show_times(show);
        self.show_again();
    }

    fn is_hex(&self) -> bool {
        self.root
            .visible_child_name()
            .is_some_and(|name| name == "hex")
    }

    fn receive(&self) {
        let (lines, _) = self.inbox.take();
        announce_note(&self.root, &lines);
        let excess = {
            let mut store = self.store.borrow_mut();
            for line in &lines {
                store.rows += rows(line);
            }
            store.lines.extend(lines.iter().cloned());
            // The oldest leave in groups, and later if someone is reading them.
            let most = if self.follows.get() || self.is_hex() {
                LIMIT + LIMIT / 10
            } else {
                LIMIT * 2
            };
            let excess = store.rows > most;
            while excess && store.rows > LIMIT {
                let Some(old) = store.lines.pop_front() else {
                    break;
                };
                store.rows -= rows(&old);
            }
            excess
        };
        if self.is_hex() {
            let inbox = self.hex.inbox();
            lines
                .iter()
                .flat_map(divide)
                .for_each(|row| inbox.push(row));
        } else if excess {
            self.show_again();
        } else {
            self.write(lines.iter());
        }
    }

    /// Writes the current view from the beginning of what is kept.
    fn show_again(&self) {
        let store = self.store.borrow();
        self.hex.clear();
        self.decoder.take();
        self.unfinished.set(0);
        self.started.set(None);
        self.at_start.set(true);
        let follows = self.follows.get();
        self.text.buffer().set_text("");
        self.follows.set(follows);
        if self.is_hex() {
            let inbox = self.hex.inbox();
            store
                .lines
                .iter()
                .flat_map(divide)
                .for_each(|row| inbox.push(row));
        } else {
            self.write(store.lines.iter());
        }
    }

    fn write<'a>(&self, lines: impl Iterator<Item = &'a Line>) {
        let follows = self.follows.get();
        let buffer = self.text.buffer();
        let mut end = buffer.end_iter();
        if self.unfinished.get() > 0 {
            let mut start = end;
            start.backward_chars(self.unfinished.get());
            buffer.delete(&mut start, &mut end);
        }
        let mut decoder = self.decoder.borrow_mut();
        for line in lines {
            let pieces = match &line.content {
                Content::Data(data) => decoder.add(data),
                Content::Event { text: note, .. } | Content::Note(note) => decoder.note(note),
            };
            for (text, style) in pieces {
                if self.times.get() {
                    self.insert_timed(&buffer, &text, style, line.time_ns);
                } else {
                    insert(&buffer, &text, style);
                }
            }
            if self.at_start.get() && decoder.begun && self.started.get().is_none() {
                self.started.set(Some(line.time_ns));
            }
        }
        let unfinished = decoder.unfinished();
        let time = self
            .started
            .get()
            .filter(|_| self.times.get() && self.at_start.get() && !unfinished.is_empty())
            .map(mark);
        if let Some(time) = &time {
            insert_mark(&buffer, time);
        }
        insert(&buffer, &unfinished, Style::default());
        let count = [time.as_deref().unwrap_or_default(), &unfinished]
            .map(|text| text.chars().count())
            .iter()
            .sum::<usize>();
        let count = i32::try_from(count).unwrap_or(0);
        self.unfinished.set(count);
        if follows {
            self.go_to_end();
        }
    }

    /// Writes the time of each line before it.
    fn insert_timed(&self, buffer: &gtk::TextBuffer, text: &str, style: Style, now: u64) {
        for part in text.split_inclusive('\n') {
            if self.at_start.replace(part.ends_with('\n')) {
                insert_mark(buffer, &mark(self.started.take().unwrap_or(now)));
            }
            insert(buffer, part, style);
        }
    }

    fn go_to_end(&self) {
        let buffer = self.text.buffer();
        let mark = buffer
            .mark("end")
            .unwrap_or_else(|| buffer.create_mark(Some("end"), &buffer.end_iter(), false));
        self.text.scroll_to_mark(&mark, 0.0, false, 0.0, 1.0);
        self.follows.set(true);
    }
}

/// How the time of a line is written.
fn mark(time_ns: u64) -> String {
    // A millisecond is already less than what the block of a USB bridge takes.
    let time = clock(time_ns);
    format!("{}  ", &time[..time.len().saturating_sub(3)])
}

fn insert_mark(buffer: &gtk::TextBuffer, text: &str) {
    buffer.insert_with_tags_by_name(&mut buffer.end_iter(), text, &["exact", "time"]);
}

fn insert(buffer: &gtk::TextBuffer, text: &str, style: Style) {
    let mut end = buffer.end_iter();
    let color = style.color.map(|color| format!("color{color}"));
    let mut names = vec!["exact"];
    names.extend(color.as_deref());
    if style.bold {
        names.push("bold");
    }
    buffer.insert_with_tags_by_name(&mut end, text, &names);
}

fn create_tags(buffer: &gtk::TextBuffer) {
    let table = buffer.tag_table();
    // A hyphen at the end of a row would look like something that arrived.
    let exact = gtk::TextTag::builder().name("exact").insert_hyphens(false);
    table.add(&exact.build());
    let bold = gtk::TextTag::builder().name("bold").weight(700);
    table.add(&bold.build());
    // It must never look like something that arrived.
    let time = gtk::TextTag::builder()
        .name("time")
        .scale(0.8)
        .style(gtk::pango::Style::Italic);
    table.add(&time.build());
    let tags: Vec<_> = (0..LIGHT.len())
        .map(|color| gtk::TextTag::new(Some(&format!("color{color}"))))
        .collect();
    tags.iter().for_each(|tag| {
        table.add(tag);
    });
    let paint = |tags: &[gtk::TextTag], dark: bool| {
        let colors = if dark { DARK } else { LIGHT };
        for (tag, color) in tags.iter().zip(colors) {
            tag.set_foreground(Some(color));
        }
    };
    let manager = adw::StyleManager::default();
    paint(&tags, manager.is_dark());
    let watcher = manager.connect_dark_notify(move |manager| paint(&tags, manager.is_dark()));
    // The manager lives as long as the program, and the text does not.
    let watcher = RefCell::new(Some(watcher));
    let _ = buffer.add_weak_ref_notify_local(move || {
        if let Some(watcher) = watcher.take() {
            manager.disconnect(watcher);
        }
    });
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    fn text(chunks: &[&[u8]]) -> String {
        let mut decoder = Decoder::default();
        let mut all: String = chunks
            .iter()
            .flat_map(|chunk| decoder.add(chunk))
            .map(|piece| piece.0)
            .collect();
        all += &decoder.unfinished();
        all
    }

    #[test]
    fn every_byte_can_be_told_apart() {
        let shown: BTreeSet<_> = (0..=u8::MAX)
            .filter(|byte| !b"\r\n".contains(byte))
            .map(|byte| {
                let shown = text(&[&[byte]]);
                let visible = shown.chars().all(|c| c == '\t' || !c.is_control());
                assert!(!shown.is_empty() && visible, "{byte:02x}");
                shown
            })
            .collect();
        assert_eq!(shown.len(), 254);
        let every: Vec<u8> = (0..=u8::MAX).collect();
        let whole = text(&[&every]);
        // However the kernel divides them, the result is the same.
        for size in [1, 2, 3, 7, 100] {
            let chunks: Vec<_> = every.chunks(size).collect();
            assert_eq!(text(&chunks), whole, "{size}");
        }
    }

    #[test]
    fn sequences_are_only_shown() {
        assert_eq!(text(&[b"\x1b]0;owned\x07"]), "␛]0;owned␇");
        assert_eq!(text(&[b"\x1b]52;c;aGk=\x07"]), "␛]52;c;aGk=␇");
        assert_eq!(text(&[b"\x1b[2J\x1b[1;1H"]), "␛[2J␛[1;1H");
        // Hidden text and backgrounds are not applied, so they are shown.
        assert_eq!(text(&[b"\x1b[8mx\x1b[37;47my"]), "␛[8mx␛[37;47my");
        assert_eq!(text(&["a\u{202e}b".as_bytes()]), "a\\u{202e}b");
        let endless = [b"\x1b[".to_vec(), vec![b'1'; 100]].concat();
        assert_eq!(text(&[&endless]).chars().count(), 102);
    }

    #[test]
    fn basic_colors_are_applied() {
        let mut decoder = Decoder::default();
        let mut pieces = decoder.add(b"a\x1b[1;3");
        assert_eq!(decoder.unfinished(), "␛[1;3");
        pieces.extend(decoder.add(b"2mok\x1b[mb"));
        let green = Style {
            bold: true,
            color: Some(2),
        };
        let expected = [
            ("a", Style::default()),
            ("ok", green),
            ("b", Style::default()),
        ];
        assert_eq!(
            pieces,
            expected.map(|(text, style)| (text.to_owned(), style))
        );
    }

    #[test]
    fn lines_end_in_any_way() {
        assert_eq!(text(&[b"a\r", b"\nb\rc\nd"]), "a\nb\nc\nd");
        assert_eq!(
            text(&["ñ".as_bytes().split_at(1).0, "ñ".as_bytes().split_at(1).1]),
            "ñ"
        );
        let long = text(&[&vec![b'x'; 4500]]);
        assert_eq!(long.matches("\n↪").count(), 2);
        assert_eq!(long.matches('x').count(), 4500);
    }
}
