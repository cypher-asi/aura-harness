//! The processor's tree rounds ([`crate::tree`]): claim what the forest
//! holds and room for a new group on each leaf, run one round, record how
//! it went, then run on its own each entry narrowed down to itself.
//!
//! ## Invariants
//!
//! - Every claimed entry ends the step finished, or back in its place
//!   uncharged ([`QueueState::release`]) with what it waits for: only an
//!   entry run on its own is charged or failed.
//! - A round that runs past [`Limits::entry_timeout`] judges nothing: its
//!   entries go back, and one that landed after all is found on the
//!   target when its chain is next built, and runs on its own.
//! - Every claimed entry says where the forest has it
//!   ([`crate::tree::place`]): while the round runs, and again once it
//!   is put back. The places are for views; nothing here reads them.
//!
//! [`QueueState::release`]: crate::QueueState::release
//! [`Limits::entry_timeout`]: super::Limits::entry_timeout

use super::stop::Recording;
use super::{Processor, QueueEvent};
use crate::entry::{EntryId, MergeEntry};
use crate::error::QueueError;
use crate::runs::{attribute, RunKind};
use crate::tree::forest::{Applied, Forest};
use crate::tree::{PlaceAt, Round, RoundOutcome, TreePlace};
use chrono::Utc;

impl Processor {
    /// Run one round of a tree of `leaves` leaves with groups of up to
    /// `group`. Returns the entries that finished; `None` when nothing
    /// waits.
    ///
    /// # Errors
    /// The queue can't be saved.
    pub(super) async fn tree_step(
        &self,
        leaves: usize,
        group: usize,
    ) -> Result<Option<Vec<MergeEntry>>, QueueError> {
        let wanted = self.forest().wanted(leaves, group);
        let claimed = self.claim(wanted).await?;
        if claimed.is_empty() {
            return Ok(None);
        }
        let mut planned = self.forest().plan(&claimed, leaves, group);
        if planned.round.is_empty() && planned.alone.is_empty() {
            return self.run_oldest(claimed).await.map(Some);
        }
        let places = planned.places(&self.forest());
        self.place(places).await?;
        let (outcome, recording) = if planned.round.is_empty() {
            (RoundOutcome::untested(&planned.round), None)
        } else {
            let (outcome, recording) = self.run_round(&planned.round).await;
            (outcome, Some(recording))
        };
        let applied = self.forest().apply(&planned, &outcome);
        let alone = std::mem::take(&mut planned.alone);
        if let Some(hold) = outcome.held {
            let ids = planned
                .round
                .entries()
                .map(|entry| entry.id.clone())
                .collect();
            let mut back = planned.idle;
            back.extend(
                alone
                    .iter()
                    .map(|entry| (entry.id.clone(), "queued again".to_string())),
            );
            self.put_back_noted(back).await?;
            return self.batch_held(ids, hold).await.map(Some);
        }
        let mut finished = self.round_ended(applied, planned.idle).await?;
        // The round's end is saved; each entry alone is a run of its own.
        drop(recording);
        for entry in alone {
            finished.extend(self.run_one(entry).await?);
        }
        Ok(Some(finished))
    }

    fn forest(&self) -> std::sync::MutexGuard<'_, Forest> {
        self.forest
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Run `round`, cut off at [`super::Limits::entry_timeout`], and
    /// record it. Returns how it ended, and the guard that keeps a stop
    /// waiting until the caller has saved that ([`super::stop::Recording`]).
    async fn run_round(&self, round: &Round) -> (RoundOutcome, Recording<'_>) {
        self.queue.announce(QueueEvent::Changed);
        let ids: Vec<&str> = round.entries().map(|entry| entry.id.as_str()).collect();
        tracing::info!(entries = %ids.join(", "), groups = round.root.len(), leaves = round.leaves.len(), "Running a round of the tree");
        let entries: Vec<MergeEntry> = round.entries().cloned().collect();
        let run = self.begin_run(RunKind::Tree, &entries);
        let limit = self.queue.inner.limits.entry_timeout;
        let integrating = self.queue.inner.integrator.integrate_round(round);
        let (outcome, timed_out) = match tokio::time::timeout(limit, integrating).await {
            Ok(outcome) => (outcome, false),
            Err(_) => {
                tracing::warn!(minutes = limit.as_secs() / 60, "A round ran past its limit");
                (RoundOutcome::untested(round), true)
            }
        };
        let recording = self.queue.recording();
        let verdict = attribute::round(&outcome, timed_out);
        let steps = self.steps_of(entries.iter().map(|entry| &entry.id));
        self.end_run(run, verdict, self.facts(), steps).await;
        (outcome, recording)
    }

    /// The forest planned nothing for `claimed`: run the oldest on its
    /// own, so the queue never stalls, and put the rest back.
    async fn run_oldest(&self, claimed: Vec<MergeEntry>) -> Result<Vec<MergeEntry>, QueueError> {
        let mut claimed = claimed.into_iter();
        let oldest = claimed.next();
        let rest = claimed
            .map(|entry| (entry.id, "queued again".to_string()))
            .collect();
        self.put_back_noted(rest).await?;
        match oldest {
            Some(entry) => {
                let alone = TreePlace::off(PlaceAt::Alone);
                self.place(vec![(entry.id.clone(), alone)]).await?;
                Ok(self.run_one(entry).await?.into_iter().collect())
            }
            None => Ok(Vec::new()),
        }
    }

    /// Record where each entry of `places` is in the tree.
    async fn place(&self, places: Vec<(EntryId, TreePlace)>) -> Result<(), QueueError> {
        if places.is_empty() {
            return Ok(());
        }
        self.queue
            .change(move |state| {
                for (id, place) in &places {
                    state.set_place(id, Some(*place));
                }
            })
            .await
    }

    /// `back` with where the forest has each of its entries now.
    fn placed(&self, back: Vec<(EntryId, String)>) -> Vec<(EntryId, String, TreePlace)> {
        let forest = self.forest();
        back.into_iter()
            .map(|(id, why)| {
                let place = forest.place_of(&id);
                (id, why, place)
            })
            .collect()
    }

    /// Record `applied`: finish what landed, and put every other entry of
    /// the round and `idle` back, each saying what it waits for.
    async fn round_ended(
        &self,
        applied: Applied,
        idle: Vec<(EntryId, String)>,
    ) -> Result<Vec<MergeEntry>, QueueError> {
        let feed = self.queue.feed();
        let landed = applied.landed;
        let stages: Vec<_> = landed.iter().map(|(id, _)| feed.take_marks(id)).collect();
        let back = self.placed(applied.notes.into_iter().chain(idle).collect());
        for (id, ..) in &back {
            feed.take_marks(id);
        }
        let finished = self
            .queue
            .change(move |state| {
                let now = Utc::now();
                let mut finished = Vec::new();
                for ((id, outcome), stages) in landed.into_iter().zip(stages) {
                    state.set_stages(&id, stages);
                    finished.extend(state.finish(&id, outcome, now));
                }
                for (id, why, place) in &back {
                    state.release(std::slice::from_ref(id), why, now);
                    state.set_place(id, Some(*place));
                }
                finished
            })
            .await?;
        if !finished.is_empty() {
            tracing::info!(landed = finished.len(), "A round of the tree landed");
            self.queue.announce_finished(finished.clone());
        }
        self.queue.announce(QueueEvent::Changed);
        Ok(finished)
    }

    /// Put the running entries of `back` back, uncharged, each saying why.
    async fn put_back_noted(&self, back: Vec<(EntryId, String)>) -> Result<(), QueueError> {
        if back.is_empty() {
            return Ok(());
        }
        let back = self.placed(back);
        for (id, ..) in &back {
            self.queue.feed().take_marks(id);
        }
        self.queue
            .change(move |state| {
                let now = Utc::now();
                for (id, why, place) in &back {
                    state.release(std::slice::from_ref(id), why, now);
                    state.set_place(id, Some(*place));
                }
            })
            .await?;
        self.queue.announce(QueueEvent::Changed);
        Ok(())
    }
}
