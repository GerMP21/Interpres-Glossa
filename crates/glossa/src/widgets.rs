// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Small pieces that several screens share.

use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

use adw::prelude::*;
use gtk::glib;

use crate::text::gettext;

/// The usual column of a screen.
#[must_use]
pub fn column() -> gtk::Box {
    gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(12)
        .margin_top(12)
        .margin_bottom(18)
        .margin_start(12)
        .margin_end(12)
        .build()
}

/// Content that scrolls and does not become too wide.
#[must_use]
pub fn scrolled(content: &impl IsA<gtk::Widget>) -> gtk::ScrolledWindow {
    let clamp = adw::Clamp::builder()
        .maximum_size(720)
        .child(content)
        .build();
    gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .child(&clamp)
        .build()
}

/// Text that explains something. It is hidden while empty.
#[must_use]
pub fn note(text: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .visible(!text.is_empty())
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        .xalign(0.0)
        .css_classes(["caption"])
        .build()
}

/// A place for some lines of text, with a name for screen readers.
#[must_use]
pub fn text_box(name: &str) -> gtk::TextView {
    let view = gtk::TextView::builder()
        .wrap_mode(gtk::WrapMode::WordChar)
        .accepts_tab(false)
        .top_margin(9)
        .bottom_margin(9)
        .left_margin(9)
        .right_margin(9)
        .height_request(96)
        .css_classes(["card"])
        .build();
    view.update_property(&[gtk::accessible::Property::Label(name)]);
    view
}

/// An icon and a text inside a button. Large text uses several lines, so that no
/// part of it is hidden.
#[derive(Clone)]
pub struct Caption {
    pub root: gtk::Box,
    pub icon: gtk::Image,
    pub label: gtk::Label,
}

impl Caption {
    #[must_use]
    pub fn new(icon: &str, text: &str) -> Self {
        let root = gtk::Box::builder()
            .spacing(6)
            .halign(gtk::Align::Center)
            .build();
        let icon = gtk::Image::from_icon_name(icon);
        icon.set_accessible_role(gtk::AccessibleRole::Presentation);
        let label = gtk::Label::builder()
            .label(text)
            .wrap(true)
            .wrap_mode(gtk::pango::WrapMode::WordChar)
            .justify(gtk::Justification::Center)
            .css_classes(["heading"])
            .build();
        root.append(&icon);
        root.append(&label);
        Self { root, icon, label }
    }
}

#[must_use]
pub fn action_button(icon: &str, text: &str) -> gtk::Button {
    let caption = Caption::new(icon, text);
    gtk::Button::builder().child(&caption.root).build()
}

/// Gives a field the name that its placeholder only shows while it is empty.
pub fn name_field(field: &(impl IsA<gtk::Accessible> + IsA<gtk::Widget>), name: &str) {
    field.update_property(&[gtk::accessible::Property::Label(name)]);
}

/// A box to mark whose text uses several lines if it has to.
#[must_use]
pub fn check_button(text: &str) -> gtk::CheckButton {
    let label = gtk::Label::builder()
        .label(text)
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        .xalign(0.0)
        .build();
    gtk::CheckButton::builder().child(&label).build()
}

/// The direction of what normally is in one line.
#[must_use]
pub fn line_direction() -> gtk::Orientation {
    if has_large_text() {
        gtk::Orientation::Vertical
    } else {
        gtk::Orientation::Horizontal
    }
}

/// Whether the person chose a text so large that less fits in a line.
#[must_use]
pub fn has_large_text() -> bool {
    /// The units of the setting for text at 100 percent.
    const NORMAL: i32 = 96 * 1024;
    gtk::Settings::default().is_some_and(|own| own.gtk_xft_dpi() > NORMAL / 10 * 13)
}

/// Buttons that choose what a stack shows, in equal parts.
#[must_use]
pub fn switcher(stack: &gtk::Stack, pages: &[(&'static str, String)]) -> gtk::Box {
    let root = gtk::Box::builder()
        .homogeneous(true)
        .orientation(line_direction())
        .css_classes(["linked", "switcher"])
        .build();
    let mut first: Option<gtk::ToggleButton> = None;
    for (page, title) in pages {
        let label = gtk::Label::builder()
            .label(title)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .build();
        let button = gtk::ToggleButton::builder().child(&label).build();
        button.set_group(first.as_ref());
        button.connect_toggled(glib::clone!(
            #[weak]
            stack,
            #[strong]
            page,
            move |button| if button.is_active() {
                stack.set_visible_child_name(page);
            }
        ));
        root.append(&button);
        first.get_or_insert(button);
    }
    if let Some(first) = first {
        first.set_active(true);
    }
    root
}

/// The same operation in a terminal, with a button to copy it.
pub struct CommandLine {
    pub root: gtk::Box,
    label: gtk::Label,
}

impl Default for CommandLine {
    fn default() -> Self {
        Self::new()
    }
}

impl CommandLine {
    #[must_use]
    pub fn new() -> Self {
        let root = gtk::Box::builder().spacing(6).visible(false).build();
        let texts = gtk::Box::new(gtk::Orientation::Vertical, 2);
        texts.set_hexpand(true);
        let title = note(&gettext("The same in a terminal"));
        let label = note("");
        label.set_selectable(true);
        label.add_css_class("monospace");
        // A name or a path can be longer than the screen.
        label.set_wrap_mode(gtk::pango::WrapMode::Char);
        // A hyphen at the end of a line would look like part of the command.
        let attributes = gtk::pango::AttrList::new();
        attributes.insert(gtk::pango::AttrInt::new_insert_hyphens(false));
        label.set_attributes(Some(&attributes));
        texts.append(&title);
        texts.append(&label);
        let copy = gtk::Button::builder()
            .icon_name("edit-copy-symbolic")
            .tooltip_text(gettext("Copy the command"))
            .valign(gtk::Align::Center)
            .css_classes(["flat"])
            .build();
        copy.connect_clicked(glib::clone!(
            #[weak]
            label,
            move |copy| copy.clipboard().set_text(&label.text())
        ));
        root.append(&texts);
        root.append(&copy);
        Self { root, label }
    }

    /// Shows a command, or hides everything if there is none.
    pub fn show(&self, command: &str) {
        self.label.set_label(command);
        self.label.set_visible(true);
        self.root.set_visible(!command.is_empty());
    }
}

/// Runs `action` when the button is pressed. The button is off until it ends.
pub fn when_pressed<T: 'static>(
    button: &gtk::Button,
    owner: &Rc<T>,
    action: impl AsyncFn(Rc<T>) + 'static,
) {
    let (owner, action) = (Rc::downgrade(owner), Rc::new(action));
    button.connect_clicked(move |button| {
        let Some(owner) = owner.upgrade() else { return };
        let (button, action) = (button.clone(), Rc::clone(&action));
        button.set_sensitive(false);
        glib::spawn_future_local(async move {
            action(owner).await;
            button.set_sensitive(true);
        });
    });
}

/// Moves the focus to something that has just appeared, which also scrolls to it.
pub fn focus_new(widget: &impl IsA<gtk::Widget>) {
    // It has no place until the next time that the window is drawn.
    widget.add_tick_callback(|widget, _| {
        if widget.height() == 0 {
            return glib::ControlFlow::Continue;
        }
        widget.grab_focus();
        glib::ControlFlow::Break
    });
}

/// Lets the answers of a dialog use several lines, instead of hiding a part of them.
pub fn wrap_answers(dialog: &adw::AlertDialog) {
    // Before that the dialog has no buttons.
    dialog.connect_map(wrap_buttons);
}

fn wrap_buttons(dialog: &adw::AlertDialog) {
    let mut pending: Vec<gtk::Widget> = vec![dialog.clone().upcast()];
    while let Some(widget) = pending.pop() {
        let label = widget.downcast_ref::<gtk::Label>();
        if let Some(label) = label.filter(|l| l.ancestor(gtk::Button::static_type()).is_some()) {
            label.set_ellipsize(gtk::pango::EllipsizeMode::None);
            label.set_wrap(true);
            label.set_justify(gtk::Justification::Center);
        }
        let mut child = widget.first_child();
        while let Some(widget) = child {
            child = widget.next_sibling();
            pending.push(widget);
        }
    }
}

/// Asks before something that cannot be undone. Only the button accepts.
pub async fn ask(parent: &impl IsA<gtk::Widget>, title: &str, text: &str, accept: &str) -> bool {
    let dialog = adw::AlertDialog::builder()
        .heading(title)
        .body(text)
        .close_response("cancel")
        .default_response("cancel")
        .build();
    dialog.add_responses(&[("cancel", &gettext("Cancel")), ("accept", accept)]);
    dialog.set_response_appearance("accept", adw::ResponseAppearance::Destructive);
    wrap_answers(&dialog);
    dialog.choose_future(Some(parent)).await == "accept"
}

/// Time between two announcements about live data.
const QUIET: Duration = Duration::from_secs(10);

type Listener = Box<dyn Fn(&str)>;

#[derive(Default)]
struct Announcer {
    last: Option<(Instant, String)>,
    waiting: Option<String>,
    listener: Option<Listener>,
}

thread_local! {
    static ANNOUNCER: RefCell<Announcer> = RefCell::default();
}

/// Tells the tests what a screen reader is asked to say.
pub fn on_announcement(listener: impl Fn(&str) + 'static) {
    ANNOUNCER.with_borrow_mut(|own| own.listener = Some(Box::new(listener)));
}

/// Asks the screen reader to say something now.
pub fn announce(
    widget: &impl IsA<gtk::Accessible>,
    text: &str,
    priority: gtk::AccessibleAnnouncementPriority,
) {
    widget.announce(text, priority);
    ANNOUNCER.with_borrow(|own| own.listener.iter().for_each(|listener| listener(text)));
}

/// Announces every new text of a label that says a state. It is not for counters.
pub fn announce_changes(label: &gtk::Label) {
    let last = RefCell::new(label.label());
    label.connect_label_notify(move |label| {
        let text = label.label();
        if text != last.replace(text.clone()) && !text.is_empty() {
            announce(label, &text, gtk::AccessibleAnnouncementPriority::Medium);
        }
    });
}

/// Runs `action` when a page is not in the window any more. A change of size also takes
/// it out for a moment, and that does not count.
pub fn when_left(page: &adw::NavigationPage, action: impl Fn() + 'static) {
    let action = std::rc::Rc::new(action);
    page.connect_unmap(move |page| {
        let (page, action) = (page.downgrade(), std::rc::Rc::clone(&action));
        glib::timeout_add_local_once(Duration::from_millis(300), move || {
            if page.upgrade().is_none_or(|page| !page.is_mapped()) {
                action();
            }
        });
    });
}

/// Announces a loss or another event of live data. If there are many, only the
/// newest one is said, and not more often than every ten seconds.
pub fn announce_event(widget: &impl IsA<gtk::Widget>, text: &str) {
    let now = Instant::now();
    let wait = ANNOUNCER.with_borrow_mut(|own| {
        let ready = own.last.as_ref().map(|(at, _)| *at + QUIET);
        match ready.filter(|ready| *ready > now) {
            None => {
                own.last = Some((now, text.to_owned()));
                None
            }
            // Two views can show the same event.
            Some(_) if own.last.as_ref().is_some_and(|(_, last)| last == text) => {
                Some(Duration::ZERO)
            }
            Some(ready) => {
                let first = own.waiting.replace(text.to_owned()).is_none();
                Some(if first { ready - now } else { Duration::ZERO })
            }
        }
    });
    let Some(wait) = wait else {
        announce(
            widget.as_ref(),
            text,
            gtk::AccessibleAnnouncementPriority::Medium,
        );
        return;
    };
    if wait.is_zero() {
        return;
    }
    let widget = widget.as_ref().downgrade();
    glib::timeout_add_local_once(wait, move || {
        let waiting = ANNOUNCER.with_borrow_mut(|own| own.waiting.take());
        if let (Some(widget), Some(text)) = (widget.upgrade(), waiting) {
            announce_event(&widget, &text);
        }
    });
}
