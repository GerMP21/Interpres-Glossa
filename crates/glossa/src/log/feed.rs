// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! From the live data of the daemon to the interface, without ever waiting for it.

use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, PoisonError},
    time::SystemTime,
};

use interpres_client::{LiveStream, Losses, ReceptionErrors, StreamRecord};
use tokio::{sync::Notify, task::AbortHandle};

use super::model::{Content, Line};
use crate::{
    daemon::Daemon,
    text::{self, fill, gettext},
};

/// Rows that arrived and the interface did not take yet.
#[derive(Clone)]
pub struct Inbox(Arc<Shared>);

struct Shared {
    limit: usize,
    waiting: Mutex<(VecDeque<Line>, u64)>,
    arrived: Notify,
}

impl Inbox {
    #[must_use]
    pub fn new(limit: usize) -> Self {
        Self(Arc::new(Shared {
            limit,
            waiting: Mutex::default(),
            arrived: Notify::new(),
        }))
    }

    pub fn push(&self, line: Line) {
        {
            let mut waiting = self
                .0
                .waiting
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            waiting.0.push_back(line);
            // The interface would discard it anyway.
            if waiting.0.len() > self.0.limit {
                waiting.0.pop_front();
                waiting.1 += 1;
            }
        }
        self.0.arrived.notify_one();
    }

    /// Adds an event that happens now.
    pub fn note(&self, text: impl Into<String>) {
        self.push(Line {
            time_ns: now_ns(),
            content: Content::Note(text.into()),
        });
    }

    /// Adds something that this program did now.
    pub fn event(&self, text: impl Into<String>) {
        self.push(Line {
            time_ns: now_ns(),
            content: Content::Event {
                text: text.into(),
                data: Vec::new(),
            },
        });
    }

    /// The rows, and how many before them were discarded.
    #[must_use]
    pub fn take(&self) -> (VecDeque<Line>, u64) {
        let mut waiting = self
            .0
            .waiting
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        std::mem::take(&mut *waiting)
    }

    pub async fn arrived(&self) {
        self.0.arrived.notified().await;
    }
}

/// Nanoseconds since 1970.
#[must_use]
pub fn now_ns() -> u64 {
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    now.map_or(0, |now| u64::try_from(now.as_nanos()).unwrap_or(u64::MAX))
}

/// Receives live data until it is dropped.
pub struct Reception(AbortHandle);

impl Drop for Reception {
    fn drop(&mut self) {
        self.0.abort();
    }
}

impl Reception {
    /// Whether nothing else will arrive.
    #[must_use]
    pub fn is_over(&self) -> bool {
        self.0.is_finished()
    }

    /// Gives each record to `sink`, in the thread of the daemon.
    pub fn start(
        daemon: &Daemon,
        mut stream: LiveStream,
        mut sink: impl FnMut(StreamRecord) + Send + 'static,
    ) -> Self {
        Self(daemon.spawn(async move {
            loop {
                match stream.next().await {
                    Ok(Some(record)) => sink(record),
                    Ok(None) => return,
                    Err(error) => {
                        let reason = text::error(error.code).0;
                        sink(StreamRecord::End { reason });
                        return;
                    }
                }
            }
        }))
    }
}

/// Turns records into rows, with a mark where something is missing.
#[derive(Default)]
pub struct Marks {
    /// Whether the records come from another computer.
    remote: bool,
    losses: Losses,
    errors: ReceptionErrors,
}

impl Marks {
    /// For what another computer sends. What an interruption hides is also a loss.
    #[must_use]
    pub fn of_another() -> Self {
        Self {
            remote: true,
            ..Self::default()
        }
    }

    /// The rows of a record, which has totals instead of differences.
    pub fn lines(&mut self, record: StreamRecord) -> Vec<Content> {
        match record {
            StreamRecord::Hello { .. } => Vec::new(),
            StreamRecord::Data { data, .. } => vec![Content::Data(data)],
            StreamRecord::Loss(losses) => {
                let before = std::mem::replace(&mut self.losses, losses);
                loss_notes(before, losses, self.remote)
            }
            StreamRecord::Errors(errors) => {
                let before = std::mem::replace(&mut self.errors, errors);
                error_notes(before, errors)
            }
            StreamRecord::End { reason } => {
                let text = gettext("Reception ended: {reason}");
                vec![Content::Note(fill(&text, &[("reason", &reason)]))]
            }
        }
    }

    /// A sink that only fills an inbox.
    pub fn into_sink(mut self, inbox: Inbox) -> impl FnMut(StreamRecord) + Send + 'static {
        move |record| {
            let time_ns = match record {
                StreamRecord::Data { time_ns, .. } => time_ns,
                _ => now_ns(),
            };
            for content in self.lines(record) {
                inbox.push(Line { time_ns, content });
            }
        }
    }
}

fn counted(text: &str, count: u64) -> Content {
    Content::Note(fill(text, &[("n", &count.to_string())]))
}

fn loss_notes(before: Losses, now: Losses, remote: bool) -> Vec<Content> {
    let mut notes = Vec::new();
    let client = now.client.saturating_sub(before.client);
    if client > 0 {
        let text = if remote {
            gettext(
                "Lost records: {n}. They did not reach this computer; the session of the other \
                 one has them.",
            )
        } else {
            gettext("Lost records: {n}. Glossa was too slow; the session has them.")
        };
        notes.push(counted(&text, client));
    }
    let source = now.source.saturating_sub(before.source);
    if source > 0 {
        let text =
            gettext("Lost records: {n}. They were lost before Interpres, so nobody has them.");
        notes.push(counted(&text, source));
    }
    if now.source_unknown && !before.source_unknown {
        notes.push(Content::Note(gettext(
            "Some records were lost before Interpres. How many is unknown.",
        )));
    }
    notes
}

fn error_notes(before: ReceptionErrors, now: ReceptionErrors) -> Vec<Content> {
    [
        (
            before.framing,
            now.framing,
            gettext("Framing errors near here: {n}"),
        ),
        (
            before.parity,
            now.parity,
            gettext("Parity errors near here: {n}"),
        ),
        (before.breaks, now.breaks, gettext("Breaks near here: {n}")),
        (
            before.overrun,
            now.overrun,
            gettext("Overruns near here, with lost bytes: {n}"),
        ),
    ]
    .into_iter()
    .filter(|(before, now, _)| now > before)
    .map(|(before, now, text)| counted(&text, now - before))
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loss(client: u64, source: u64) -> StreamRecord {
        StreamRecord::Loss(Losses {
            client,
            source,
            source_unknown: false,
        })
    }

    #[test]
    fn losses_are_marked_where_they_happened() {
        let inbox = Inbox::new(10);
        let mut sink = Marks::default().into_sink(inbox.clone());
        let data = |sequence| StreamRecord::Data {
            sequence,
            time_ns: 7,
            data: vec![1],
        };
        for record in [data(0), loss(40, 0), data(41), loss(45, 2), data(48)] {
            sink(record);
        }
        let shown: Vec<_> = inbox
            .take()
            .0
            .into_iter()
            .map(|line| line.content)
            .collect();
        let starts = [
            "",
            "Lost records: 40.",
            "",
            "Lost records: 5.",
            "Lost records: 2.",
            "",
        ];
        assert_eq!(shown.len(), starts.len());
        for (content, start) in shown.iter().zip(starts) {
            match content {
                Content::Data(data) => assert_eq!((start, &data[..]), ("", &[1][..])),
                Content::Note(note) => assert!(note.starts_with(start) && !start.is_empty()),
                Content::Event { .. } => panic!("nothing was interpreted"),
            }
        }
    }

    #[test]
    fn an_inbox_that_nobody_reads_is_bounded() {
        let inbox = Inbox::new(3);
        (0..10).for_each(|n| inbox.note(n.to_string()));
        let (lines, skipped) = inbox.take();
        assert_eq!((lines.len(), skipped), (3, 7));
        assert_eq!(inbox.take(), (VecDeque::new(), 0));
    }
}
