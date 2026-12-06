//! The processor's batches: claim several waiting entries, land them as
//! one tested merge ([`Integrator::integrate_batch`]), and narrow down
//! when the combination fails ([`Planner`]).
//!
//! ## Invariants
//!
//! - What lands is only what the integrator says landed, each entry as
//!   its own [`RunOutcome`]; every other entry of the batch goes back to
//!   its place uncharged ([`QueueState::release`]), so a batch never
//!   costs an entry one of its attempts.
//! - Only an entry run on its own is failed. A failed batch is narrowed
//!   down until its culprit runs alone and fails with its own report.
//! - A batch that runs past [`Limits::entry_timeout`] lands nothing more:
//!   its entries go back and the next runs on its own, whose own run
//!   finds it on the target if the batch landed after all.
//!
//! [`Integrator::integrate_batch`]: crate::Integrator::integrate_batch
//! [`QueueState::release`]: crate::QueueState::release
//! [`Limits::entry_timeout`]: super::Limits::entry_timeout

use super::{Processor, QueueEvent};
use crate::batch::{BatchOutcome, Planner};
use crate::entry::{EntryId, MergeEntry, MergeStatus};
use crate::error::QueueError;
use crate::runs::{attribute, RunCause, RunKind};
use crate::state::RunOutcome;
use chrono::Utc;

/// Why a claim found a run still marked running: its end was never saved.
const UNSAVED: &str = "a run's end was never saved; the next claim put its entries back";

impl Processor {
    /// Run what the queue should run next: a batch of the oldest waiting
    /// entries, or the oldest alone when batches are off or narrowing
    /// down a failure. Returns the entries that finished (or were held);
    /// `None` when nothing waits.
    ///
    /// # Errors
    /// The queue can't be saved.
    pub async fn process_step(&self) -> Result<Option<Vec<MergeEntry>>, QueueError> {
        let integrator = &self.queue.inner.integrator;
        let limit = integrator.batch_limit().await;
        let leaves = integrator.tree_limit().await;
        if leaves > 1 {
            return self.tree_step(leaves, limit).await;
        }
        let (size, pipelines) = {
            let planner = self.planner();
            (planner.next(limit), planner.pipelines())
        };
        let depth = if pipelines {
            integrator.pipeline_limit().await.max(1)
        } else {
            1
        };
        let claimed = self.claim(size * depth).await?;
        match claimed.len() {
            0 => Ok(None),
            1 => self.step_one(claimed).await.map(Some),
            _ => self.run_batch(claimed, size).await.map(Some),
        }
    }

    /// Claim the next run: the `size` oldest waiting entries as a batch,
    /// or the oldest alone when `size` is 1 or less. An entry still marked
    /// running from an earlier step, whose end was never saved, is
    /// recovered first, in the same change: this processor runs one step
    /// at a time, so nothing runs it. Announces the entries that failed.
    ///
    /// # Errors
    /// The queue can't be saved.
    pub(super) async fn claim(&self, size: usize) -> Result<Vec<MergeEntry>, QueueError> {
        let max = self.queue.inner.limits.max_attempts;
        let (failed, claimed, cut) = self
            .queue
            .change(move |state| {
                let now = Utc::now();
                let cut = super::runs::cut_off(state);
                let failed = state.recover(now, max);
                let claimed = if size <= 1 {
                    state.claim_next(now).into_iter().collect()
                } else {
                    state.claim_batch(size, now)
                };
                (failed, claimed, cut)
            })
            .await?;
        self.record_cut_off(&cut, RunCause::Other, UNSAVED).await;
        self.queue.announce_finished(failed);
        Ok(claimed)
    }

    pub(super) fn planner(&self) -> std::sync::MutexGuard<'_, Planner> {
        self.plan
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Run the one claimed entry on its own, and tell the planner.
    async fn step_one(&self, claimed: Vec<MergeEntry>) -> Result<Vec<MergeEntry>, QueueError> {
        let Some(entry) = claimed.into_iter().next() else {
            return Ok(Vec::new());
        };
        let finished = self.run_one(entry).await?;
        match finished.as_ref().map(|entry| entry.status) {
            Some(MergeStatus::Merged) => self.planner().landed(1),
            Some(MergeStatus::Failed) => self.planner().single_failed(),
            _ => {}
        }
        Ok(finished.into_iter().collect())
    }

    /// Run the claimed `entries` as one batch, or as a pipeline of
    /// batches of `segment` when there are more, and record how it ended.
    async fn run_batch(
        &self,
        entries: Vec<MergeEntry>,
        segment: usize,
    ) -> Result<Vec<MergeEntry>, QueueError> {
        self.queue.announce(QueueEvent::Changed);
        let ids: Vec<&str> = entries.iter().map(|entry| entry.id.as_str()).collect();
        tracing::info!(entries = %ids.join(", "), segment, "Merging a batch");
        let kind = if entries.len() > segment {
            RunKind::Pipeline
        } else {
            RunKind::Batch
        };
        let run = self.begin_run(kind, &entries);
        let (outcome, timed_out) = self.integrate_batch(&entries, segment).await;
        // Its end is known: a stop from here on waits until it is saved.
        let _recording = self.queue.recording();
        let ids: Vec<EntryId> = entries.iter().map(|entry| entry.id.clone()).collect();
        let verdict = attribute::batch(&outcome, timed_out);
        let steps = self.steps_of(ids.iter());
        self.end_run(run, verdict, self.facts(), steps).await;
        match outcome {
            BatchOutcome::Landed(outcomes) => self.batch_landed(ids, outcomes).await,
            BatchOutcome::Partly {
                landed,
                tried,
                failure,
            } => {
                let finished = self.batch_landed(ids, landed).await?;
                tracing::info!(tried, reason = %failure.reason.lines().next().unwrap_or_default(), "A pipeline's later batch failed; testing fewer together");
                self.planner().failed(tried);
                Ok(finished)
            }
            BatchOutcome::Failed { tried, failure } => {
                let why = failed_batch_note(tried, &failure);
                tracing::info!(tried, reason = %failure.reason.lines().next().unwrap_or_default(), tests = %failure.tests.join(", "), "A batch failed; testing fewer together");
                self.planner().failed(tried);
                self.put_back(ids, why).await
            }
            BatchOutcome::Held(hold) => self.batch_held(ids, hold).await,
            BatchOutcome::Settled(settled) => self.batch_settled(ids, settled).await,
            BatchOutcome::Moved => self.batch_moved(ids).await,
            BatchOutcome::Single => {
                self.planner().run_single();
                self.put_back(ids, "queued again; the next runs on its own".to_string())
                    .await
            }
        }
    }

    /// Land `entries` as one batch, or as a pipeline of batches of
    /// `segment` when there are more, cut off at
    /// [`super::Limits::entry_timeout`]; how it ended, and whether it was
    /// cut off.
    async fn integrate_batch(
        &self,
        entries: &[MergeEntry],
        segment: usize,
    ) -> (BatchOutcome, bool) {
        let limit = self.queue.inner.limits.entry_timeout;
        let integrator = &self.queue.inner.integrator;
        let integrating = async {
            if entries.len() > segment {
                integrator.integrate_pipeline(entries, segment).await
            } else {
                integrator.integrate_batch(entries).await
            }
        };
        match tokio::time::timeout(limit, integrating).await {
            Ok(outcome) => (outcome, false),
            Err(_) => {
                tracing::warn!(minutes = limit.as_secs() / 60, "A batch ran past its limit");
                (BatchOutcome::Single, true)
            }
        }
    }

    /// The first `outcomes.len()` entries of `ids` landed: finish them and
    /// put the rest back.
    async fn batch_landed(
        &self,
        ids: Vec<EntryId>,
        outcomes: Vec<RunOutcome>,
    ) -> Result<Vec<MergeEntry>, QueueError> {
        let landed = outcomes.len();
        if landed == 0 {
            self.planner().run_single();
        } else {
            self.planner().landed(landed);
        }
        let feed = self.queue.feed();
        let stages: Vec<_> = ids.iter().map(|id| feed.take_marks(id)).collect();
        let finished = self
            .queue
            .change(move |state| {
                let now = Utc::now();
                for (id, stages) in ids.iter().zip(stages).take(landed) {
                    state.set_stages(id, stages);
                }
                let rest = ids.get(landed..).unwrap_or_default().to_vec();
                let finished: Vec<MergeEntry> = ids
                    .iter()
                    .zip(outcomes)
                    .filter_map(|(id, outcome)| state.finish(id, outcome, now))
                    .collect();
                state.release(&rest, "queued again; not in the batch that landed", now);
                finished
            })
            .await?;
        tracing::info!(landed = finished.len(), "Batch merged");
        self.queue.announce_finished(finished.clone());
        self.queue.announce(QueueEvent::Changed);
        Ok(finished)
    }

    /// The batch ran into `hold`: every entry of it waits, as one entry
    /// that ran into it would.
    pub(super) async fn batch_held(
        &self,
        ids: Vec<EntryId>,
        hold: crate::report::Hold,
    ) -> Result<Vec<MergeEntry>, QueueError> {
        let holding = hold.clone();
        let held = self
            .queue
            .change(move |state| {
                let now = Utc::now();
                ids.iter()
                    .filter_map(|id| state.finish(id, RunOutcome::Held(holding.clone()), now))
                    .collect::<Vec<_>>()
            })
            .await?;
        for entry in &held {
            self.announce_held(entry, hold.clone());
        }
        Ok(held)
    }

    /// Put the running entries `ids` back, uncharged, saying `why`; their
    /// steps so far are no run's.
    pub(super) async fn put_back(
        &self,
        ids: Vec<EntryId>,
        why: String,
    ) -> Result<Vec<MergeEntry>, QueueError> {
        for id in &ids {
            self.queue.feed().take_marks(id);
        }
        self.queue
            .change(move |state| state.release(&ids, &why, Utc::now()))
            .await?;
        self.queue.announce(QueueEvent::Changed);
        Ok(Vec::new())
    }
}

/// Most failing tests a failed batch's note names.
const NOTE_TESTS: usize = 5;

/// What the entries of a failed batch of `tried` say while they wait:
/// that it failed, and the tests that failed in it, so a test that
/// fails only under a batch's load is named where the entries show.
fn failed_batch_note(tried: usize, failure: &crate::report::Failure) -> String {
    let mut note = format!("its batch of {tried} failed; testing fewer together");
    if failure.tests.is_empty() {
        return note;
    }
    let named: Vec<&str> = failure
        .tests
        .iter()
        .take(NOTE_TESTS)
        .map(String::as_str)
        .collect();
    note.push_str(&format!("; failing tests: {}", named.join(", ")));
    let more = failure.tests.len().saturating_sub(NOTE_TESTS);
    if more > 0 {
        note.push_str(&format!(" and {more} more"));
    }
    note
}

#[cfg(test)]
mod note_tests {
    use super::*;
    use crate::report::{Failure, FailureKind};

    #[test]
    fn a_failed_batch_names_its_failing_tests_when_it_has_them() {
        let mut failure = Failure::new(FailureKind::Check, "tests failed");
        assert_eq!(
            failed_batch_note(4, &failure),
            "its batch of 4 failed; testing fewer together"
        );
        failure.tests = vec!["a::one".to_string(), "b::two".to_string()];
        assert_eq!(
            failed_batch_note(4, &failure),
            "its batch of 4 failed; testing fewer together; failing tests: a::one, b::two"
        );
        failure.tests = (1..=7).map(|n| format!("t{n}")).collect();
        assert!(failed_batch_note(2, &failure).ends_with("t1, t2, t3, t4, t5 and 2 more"));
    }
}
