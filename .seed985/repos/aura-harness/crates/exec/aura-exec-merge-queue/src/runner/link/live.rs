//! Following the runner's live feed into the hub's
//! (`docs/merge-queue-runner.md`, "Live feed and progress"): each event
//! the runner sends goes into the hub's queue's feed under the hub's id
//! for its entry (the runner's, once a mirror named it), which the QUEUE
//! tab streams; a step that begins or a
//! run that ends wakes the hub's poll at once ([`RunnerLink::poll_now`]),
//! so the tab's state follows within a moment, not a poll later.
//!
//! The socket comes and goes: it is opened again after [`RETRY_FIRST`],
//! doubling to [`RETRY_MOST`] while it fails, and the polls go on either
//! way; the steps marked on the runner's page keep the bars right. A
//! socket opened again starts with what the runner's feed sent so far;
//! what the hub has put in already is skipped ([`Seen`]), so no line
//! shows twice.

use super::RunnerLink;
use crate::entry::EntryId;
use crate::live::{LiveEvent, LiveKind};
use std::collections::HashMap;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

/// The first wait before the feed is opened again.
pub const RETRY_FIRST: Duration = Duration::from_secs(2);
/// The longest wait before the feed is opened again.
pub const RETRY_MOST: Duration = Duration::from_secs(60);

impl RunnerLink {
    /// Woken when the runner's feed says a step began or a run ended:
    /// poll now ([`RunnerLink::poll`]).
    #[must_use]
    pub fn poll_now(&self) -> &tokio::sync::Notify {
        &self.poll_now
    }

    /// Follow the runner's live feed into the hub's until `cancel`, or
    /// the link is stopped, opening it again whenever it drops.
    pub async fn follow_live(&self, cancel: &CancellationToken) {
        let mut wait = RETRY_FIRST;
        let mut seen = Seen::default();
        let mut failing = false;
        while !cancel.is_cancelled() && !self.is_stopped() {
            match self.api.live().await {
                Ok(events) => {
                    tracing::debug!("Following the merge queue runner's live feed");
                    failing = false;
                    if self.follow(events, &mut seen, cancel).await {
                        wait = RETRY_FIRST;
                    }
                }
                // Without its feed, runs read as silent: said once a
                // streak, so a dark feed shows in the log.
                Err(error) if !failing => {
                    failing = true;
                    tracing::warn!(%error, "The runner's live feed can't be opened; runs show no progress until it is");
                }
                Err(error) => {
                    tracing::debug!(%error, "The runner's live feed can't be opened");
                }
            }
            tokio::select! {
                () = cancel.cancelled() => return,
                () = tokio::time::sleep(wait) => {}
            }
            wait = (wait * 2).min(RETRY_MOST);
        }
    }

    /// Put `events` into the hub's feed until they end or `cancel`,
    /// skipping those `seen` already; whether any came.
    async fn follow(
        &self,
        mut events: tokio::sync::mpsc::Receiver<LiveEvent>,
        seen: &mut Seen,
        cancel: &CancellationToken,
    ) -> bool {
        let mut ids = HubIds::default();
        let mut any = false;
        loop {
            let event = tokio::select! {
                () = cancel.cancelled() => return any,
                event = events.recv() => event,
            };
            let Some(mut event) = event else {
                return any;
            };
            any = true;
            if !seen.is_new(&event) {
                continue;
            }
            event.id = ids.of(self, &event).await;
            let wakes = matches!(event.kind, LiveKind::Stage { .. } | LiveKind::Ended { .. });
            self.local.feed().send(event);
            if wakes {
                self.poll_now.notify_one();
            }
        }
    }
}

/// The newest event the hub put in for each entry (by branch and head),
/// kept across sockets: a socket opened again replays the runner's
/// backlog, which is older, or the same event again.
#[derive(Default)]
struct Seen {
    newest: HashMap<(String, String), LiveEvent>,
}

impl Seen {
    /// Whether `event` is newer than every event of its entry put in so
    /// far; remembers it when it is.
    fn is_new(&mut self, event: &LiveEvent) -> bool {
        let key = (event.branch.clone(), event.head.clone());
        let replayed = self
            .newest
            .get(&key)
            .is_some_and(|newest| event.at < newest.at || event == newest);
        if !replayed {
            self.newest.insert(key, event.clone());
        }
        !replayed
    }
}

/// The hub's id of each entry by branch and head, read again when one
/// isn't known.
#[derive(Default)]
struct HubIds {
    known: HashMap<(String, String), EntryId>,
}

impl HubIds {
    /// The hub's id of `event`'s entry; the runner's when the hub had
    /// none when it was first heard of.
    async fn of(&mut self, link: &RunnerLink, event: &LiveEvent) -> EntryId {
        let key = (event.branch.clone(), event.head.clone());
        if !self.known.contains_key(&key) {
            self.known = link
                .local
                .entries()
                .await
                .into_iter()
                .map(|entry| ((entry.branch, entry.head), entry.id))
                .collect();
            // Read once per entry: one the hub lacks keeps the runner's.
            self.known
                .entry(key.clone())
                .or_insert_with(|| event.id.clone());
        }
        self.known
            .get(&key)
            .cloned()
            .unwrap_or_else(|| event.id.clone())
    }
}
