// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What the nodes of a Meshtastic mesh measure, through a board in a serial port. Nothing
//! here can make the board transmit, but it can do it by itself, and that is always said.

use std::{rc::Rc, time::Duration};

use adw::prelude::*;
use gtk::glib;
use interpres_client::{
    LiveStream, LoraBoard, LoraCapture, LoraMessage, LoraReading, LoraRequest, LoraTransmission,
};
use interpres_common::lora::{node_text, radio_text};

use crate::{
    bus_page::BusPage,
    daemon::Daemon,
    heard::{self, Choose, Heard, List, Reading, Words, age, saved_text, values_text},
    sensors::time_name,
    text::{fill, gettext, ngettext},
    widgets::{action_button, announce_changes, column, focus_new, note, scrolled, when_pressed},
};

/// In seconds. A node speaks every 30 minutes, so nothing shorter is useful.
const TIMES: [u32; 4] = [3600, 3 * 3600, 6 * 3600, 24 * 3600];

/// How a message arrived.
fn signal(own: &LoraReading) -> String {
    if own.own {
        return gettext("Measured by the connected board");
    }
    let mut parts = Vec::new();
    let level = own.level_dbm.map(|level| format!("{level} dBm"));
    match own.hops {
        Some(0) => {
            parts.push(gettext("Heard directly"));
            parts.extend(level);
        }
        hops => {
            parts.push(match hops {
                Some(hops) => ngettext(
                    "Repeated by {n} node",
                    "Repeated by {n} nodes",
                    usize::try_from(hops).unwrap_or(usize::MAX),
                ),
                None => gettext("It is not known whether it was repeated"),
            });
            // It says nothing about the node itself.
            let last = gettext("signal of the last one: {level}");
            parts.extend(level.map(|level| fill(&last, &[("level", &level)])));
        }
    }
    if own.through_internet {
        parts.push(gettext("came through the Internet"));
    }
    parts.join(" · ")
}

impl Reading for LoraReading {
    type Key = String;

    fn key(&self) -> String {
        self.node.clone()
    }

    fn title(&self) -> String {
        node_text(&self.node, &self.name)
    }

    fn about(&self, since: Duration) -> String {
        [
            values_text(&self.values),
            age(since),
            signal(self),
            saved_text(self.saved),
        ]
        .join("\n")
    }

    fn is_saved(&self) -> bool {
        self.saved
    }

    fn set_saved(&mut self, saved: bool) {
        self.saved = saved;
    }
}

/// While nothing arrives.
fn waiting(since: Duration) -> String {
    let minutes = usize::try_from(since.as_secs() / 60).unwrap_or(usize::MAX);
    let time = match minutes {
        0 => gettext("Listening for less than a minute."),
        _ => ngettext(
            "Listening for {n} minute.",
            "Listening for {n} minutes.",
            minutes,
        ),
    };
    let usual = gettext(
        "No node said what it measures yet. They do it every 30 minutes, unless they are \
         configured otherwise.",
    );
    format!("{time} {usual}")
}

/// What the list says. Another computer only gives the ones that it saves.
#[must_use]
pub fn words(is_own: bool) -> Words {
    let description = if is_own {
        gettext(
            "Some can be of other people. Only the ones that you choose go to the session. \
             Neither the identifier nor the name proves which node it is.",
        )
    } else {
        gettext("Only the ones that the other computer saves are shown.")
    };
    Words {
        name: "heard-nodes",
        title: gettext("Nodes that were heard"),
        description,
        nothing: waiting,
        others: |count, _| {
            let text = gettext("Other traffic of the mesh, whose content is not shown: {n}.");
            fill(&text, &[("n", &count.to_string())])
        },
    }
}

/// What a message is for the list. The settings of the board are not for it.
fn read(message: LoraMessage) -> Heard<LoraReading> {
    match message.reading {
        Some(reading) => Heard::Reading(reading),
        None if message.board.is_some() => Heard::Nothing,
        None => Heard::Other(None),
    }
}

/// The nodes that another computer saves.
#[must_use]
pub fn of_another(daemon: &Daemon, stream: LiveStream) -> gtk::Widget {
    heard::of_another(daemon, stream, words(false), |data| {
        LoraMessage::decode(data).map(read)
    })
}

/// What to know before using a board, and whether it is a warning.
fn notice(board: &LoraBoard) -> (String, bool) {
    if board.region.is_empty() {
        let text = gettext(
            "The board has no region, so it does not transmit. Choose the one of your country \
             with the application of Meshtastic. Interpres changes nothing in the board.",
        );
        return (text, true);
    }
    match board.transmission {
        LoraTransmission::On => (
            gettext(
                "THIS BOARD TRANSMITS BY ITSELF, as part of its mesh. Interpres does not ask it \
                 to. Never leave it without its antenna. To turn it off, use the LoRa settings \
                 of the application of Meshtastic.",
            ),
            true,
        ),
        LoraTransmission::Off => (
            gettext("The board does not transmit, by its settings."),
            false,
        ),
        LoraTransmission::Unknown => (
            gettext("The board did not say whether it transmits by itself."),
            true,
        ),
    }
}

struct View {
    page: glib::WeakRef<BusPage>,
    /// Firmware, region, radio and role.
    state: [adw::ActionRow; 4],
    known: gtk::Box,
    notice: gtk::Label,
    look: gtk::Button,
    time: adw::ComboRow,
    start: gtk::Button,
    stop: gtk::Button,
    result: gtk::Label,
    list: Rc<List<LoraReading>>,
}

/// Fills the page of a bus.
#[must_use]
pub fn view(page: &BusPage) -> gtk::Widget {
    let content = column();
    let view = Rc::new_cyclic(|weak: &std::rc::Weak<View>| {
        let weak = weak.clone();
        let choose: Choose<_> = Rc::new(move |node, saved| {
            if let Some(view) = weak.upgrade() {
                glib::spawn_future_local(async move { view.choose(node, saved).await });
            }
        });
        View::new(page, &content, List::new(words(true), Some(choose)))
    });
    view.connect();
    page.keep(view);
    scrolled(&content).upcast()
}

/// How a reception ended, in the words of the user.
fn ending(capture: &LoraCapture) -> String {
    let saved = ngettext(
        "{n} message saved",
        "{n} messages saved",
        usize::try_from(capture.saved).unwrap_or(usize::MAX),
    );
    let mut lines = Vec::new();
    if capture.complete {
        lines.push(fill(&gettext("Complete: {saved}."), &[("saved", &saved)]));
    } else {
        lines.push(fill(&gettext("INCOMPLETE: {saved}."), &[("saved", &saved)]));
        let problem = capture.problem.trim_end_matches('.');
        lines.push(format!("{problem}. {}", capture.action));
    }
    let is_silent = |node: &&String| capture.nodes.iter().all(|own| own.node != **node);
    let silent: Vec<_> = capture.request.saved.iter().filter(is_silent).collect();
    if capture.saved + capture.not_chosen == 0 || !silent.is_empty() {
        lines.push(gettext(
            "A node that was not heard can be working: they usually send every 30 minutes.",
        ));
    }
    for node in silent {
        let text = gettext("{node} was not heard since you chose it.");
        lines.push(fill(&text, &[("node", node)]));
    }
    for (count, text) in [
        (
            capture.not_chosen,
            gettext("Messages of nodes that you did not choose: {n}."),
        ),
        (
            capture.damaged,
            gettext("Messages that were damaged and were discarded: {n}."),
        ),
        (
            capture.not_stored,
            gettext("Messages that did not reach the disk: {n}."),
        ),
    ] {
        if count > 0 {
            lines.push(fill(&text, &[("n", &count.to_string())]));
        }
    }
    if !capture.file.is_empty() {
        lines.push(fill(
            &gettext("{file} of the session {session}. Export it in Sessions."),
            &[("file", &capture.file), ("session", &capture.session)],
        ));
    }
    lines.join("\n")
}

impl View {
    fn new(page: &BusPage, root: &gtk::Box, list: Rc<List<LoraReading>>) -> Self {
        let group = adw::PreferencesGroup::builder()
            .title(gettext("Board"))
            .description(gettext(
                "Connect its antenna before its USB cable: transmitting without it can damage \
                 the board. Looking at the board sends a few bytes through this port, so check \
                 that the port is the one of the board.",
            ))
            .build();
        root.append(&group);
        let look = action_button("system-search-symbolic", &gettext("Look at the board"));
        root.append(&look);
        let known = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(12)
            .visible(false)
            .build();
        let notice = note("");
        notice.remove_css_class("caption");
        announce_changes(&notice);
        known.append(&notice);
        let about = adw::PreferencesGroup::new();
        let names = [
            gettext("Firmware"),
            gettext("Region"),
            gettext("Radio settings"),
            gettext("Role in the mesh"),
        ];
        let state = names.map(|name| {
            let row = adw::ActionRow::builder()
                .use_markup(false)
                .title(name)
                .css_classes(["property"])
                .build();
            about.add(&row);
            row
        });
        known.append(&about);
        let how = adw::PreferencesGroup::new();
        let names = TIMES.map(time_name);
        let names: Vec<_> = names.iter().map(String::as_str).collect();
        let time = adw::ComboRow::builder()
            .title(gettext("Time"))
            .model(&gtk::StringList::new(&names))
            .build();
        how.add(&time);
        known.append(&how);
        let start = action_button("media-record-symbolic", &gettext("Start"));
        known.append(&start);
        root.append(&known);
        let stop = action_button("process-stop-symbolic", &gettext("Stop"));
        stop.set_visible(false);
        root.append(&stop);
        let result = note("");
        result.set_selectable(true);
        announce_changes(&result);
        root.append(&result);
        list.root.set_visible(false);
        root.append(&list.root);
        Self {
            page: page.downgrade(),
            state,
            known,
            notice,
            look,
            time,
            start,
            stop,
            result,
            list,
        }
    }

    fn connect(self: &Rc<Self>) {
        when_pressed(&self.look, self, async |view| {
            view.start.set_sensitive(false);
            view.describe().await;
            view.start.set_sensitive(true);
        });
        when_pressed(&self.start, self, async |view| {
            view.look.set_sensitive(false);
            view.time.set_sensitive(false);
            view.receive().await;
            view.stop.set_visible(false);
            view.list.set_open(false);
            view.time.set_sensitive(true);
            view.look.set_sensitive(true);
        });
        when_pressed(&self.stop, self, async |view| {
            let Some(page) = view.page.upgrade() else {
                return;
            };
            let bus = page.lease().bus().to_owned();
            let daemon = page.lease().daemon();
            let stopped = daemon.call(|client| async move { client.lora_stop(&bus).await });
            page.report(stopped.await);
        });
    }

    /// Says that it waits for the board, which can take some seconds.
    fn show_asking(&self, asking: bool) {
        self.result.remove_css_class("error");
        let text = gettext("Waiting for the board, up to 20 seconds…");
        self.result.set_label(if asking { &text } else { "" });
        self.result.set_visible(asking);
    }

    async fn describe(&self) {
        let Some(page) = self.page.upgrade() else {
            return;
        };
        self.show_asking(true);
        let bus = page.lease().bus().to_owned();
        let done = async {
            page.lease().take().await?;
            let daemon = page.lease().daemon();
            daemon
                .call(|client| async move { client.lora_describe(&bus).await })
                .await
        };
        let done = done.await;
        self.show_asking(false);
        let board = page.report(done);
        self.known.set_visible(board.is_some());
        if let Some(board) = board {
            self.show_board(&board);
        }
    }

    fn show_board(&self, board: &LoraBoard) {
        let (text, is_warning) = notice(board);
        if is_warning {
            self.notice.add_css_class("warning");
        } else {
            self.notice.remove_css_class("warning");
        }
        self.notice.set_label(&text);
        self.notice.set_visible(true);
        let values = [
            &board.firmware,
            &board.region,
            &radio_text(board),
            &board.role,
        ];
        for (row, value) in self.state.iter().zip(values) {
            let unknown = gettext("Not known");
            row.set_subtitle(if value.is_empty() { &unknown } else { value });
        }
        if board.region.is_empty() {
            self.state[1].set_subtitle(&gettext("Not chosen"));
        }
    }

    async fn choose(self: Rc<Self>, node: String, saved: bool) {
        let Some(page) = self.page.upgrade() else {
            return;
        };
        let bus = page.lease().bus().to_owned();
        let asked = node.clone();
        let daemon = page.lease().daemon();
        let done = daemon
            .call(|client| async move { client.lora_choose(&bus, &asked, saved).await })
            .await;
        let done = page.report(done).is_some();
        // What it says is what the daemon does.
        self.list.set_saved(&node, saved == done);
    }

    async fn receive(self: &Rc<Self>) {
        let Some(page) = self.page.upgrade() else {
            return;
        };
        self.show_asking(true);
        let time = usize::try_from(self.time.selected()).unwrap_or(usize::MAX);
        let request = LoraRequest {
            seconds: TIMES.get(time).copied().unwrap_or(TIMES[0]),
            // Each reception starts without any, as with the radio sensors.
            saved: Vec::new(),
        };
        // They must not keep the page: if it is closed, the daemon ends the reception.
        let daemon = page.lease().daemon().clone();
        let bus = page.lease().bus().to_owned();
        let started = async {
            page.lease().take().await?;
            let bus = bus.clone();
            daemon
                .call(|client| async move { client.lora_receive(&bus, request).await })
                .await
        };
        let started = started.await;
        self.show_asking(false);
        let Some((started, stream)) = page.report(started) else {
            return;
        };
        drop(page);
        self.show_board(&started.board);
        self.list.clear();
        self.list.root.set_visible(true);
        self.stop.set_visible(true);
        focus_new(&self.stop);
        let weak = Rc::downgrade(self);
        let read = move |data: &[u8]| {
            let message = LoraMessage::decode(data)?;
            if let (Some(view), Some(board)) = (weak.upgrade(), &message.board) {
                view.show_board(board);
            }
            Ok(read(message))
        };
        self.list.receive(&daemon, stream, read).await;
        self.stop.set_visible(false);
        let done = daemon
            .call(|client| async move { client.lora_result(&bus).await })
            .await;
        let done = self.page.upgrade().and_then(|page| page.report(done));
        let Some(capture) = done else { return };
        if !capture.complete {
            self.result.add_css_class("error");
        }
        self.result.set_label(&ending(&capture));
        self.result.set_visible(true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_signal_of_another_node_is_not_the_one_of_this() {
        let mut own = LoraReading {
            level_dbm: Some(-97),
            hops: Some(0),
            ..LoraReading::default()
        };
        assert_eq!(signal(&own), "Heard directly · -97 dBm");
        own.hops = Some(2);
        own.through_internet = true;
        assert_eq!(
            signal(&own),
            "Repeated by 2 nodes · signal of the last one: -97 dBm · came through the Internet"
        );
        own.hops = None;
        assert!(signal(&own).starts_with("It is not known whether"));
    }

    #[test]
    fn a_board_that_does_not_say_it_is_not_silent() {
        let mut board = LoraBoard {
            region: "ANZ".into(),
            ..LoraBoard::default()
        };
        assert!(notice(&board).0.contains("did not say whether"));
        board.transmission = LoraTransmission::On;
        assert!(notice(&board).0.contains("TRANSMITS BY ITSELF"));
        board.transmission = LoraTransmission::Off;
        assert!(!notice(&board).1);
        board.region.clear();
        assert!(notice(&board).0.contains("no region"));
    }

    #[test]
    fn a_silent_node_is_not_called_off() {
        let mut capture = LoraCapture {
            complete: true,
            ..LoraCapture::default()
        };
        capture.request.saved = vec!["!a1b2c3d4".into()];
        let text = ending(&capture);
        assert!(text.contains("can be working") && text.contains("!a1b2c3d4 was not heard"));
        assert!(waiting(Duration::from_secs(130)).starts_with("Listening for 2 minutes."));
    }
}
