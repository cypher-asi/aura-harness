//! The processor's run record ([`crate::runs`]): each run is begun when
//! its entries are claimed, and recorded once it ended, was put back or
//! was found cut off.
//!
//! ## Invariants
//!
//! - A run's record is written after its end is known and before its
//!   entries' step marks are taken from the feed, so it holds its steps.
//! - Recording never fails a run: a write that fails is logged
//!   ([`MergeQueue::record_run`]).
//! - A run cut off (a stop, a crash, a stall) is recorded once, by
//!   whoever puts its entries back: a planned stop, or the recovery that
//!   finds them still running.

use super::{blocking, MergeQueue, Processor};
use crate::entry::{MergeEntry, MergeStatus};
use crate::error::QueueError;
use crate::live::StageMark;
use crate::runs::{attribute, RunCause, RunFacts, RunKind, RunRecord, RunStore, Verdict};
use crate::state::QueueState;
use chrono::{DateTime, Utc};

/// Who ran a run, its number there and when it started.
pub(super) type RunKey = (Option<String>, u64, DateTime<Utc>);

/// Why a recovery at the processor's start found a run.
pub(super) const RESTARTED: &str =
    "the queue's process stopped mid-run (a restart, crash or panic); its entries went back";
/// Why a recovery after a stall found a run.
pub(super) const STALLED: &str = "a step stalled past its limit; the run was cut off";

impl MergeQueue {
    fn run_store(&self) -> RunStore {
        RunStore::new(&self.inner.repo.queue_dir())
    }

    /// Its newest `take` runs, newest first: its own, and those mirrored
    /// from its runner. None when the record can't be read (logged).
    pub async fn recent_runs(&self, take: usize) -> Vec<RunRecord> {
        let store = self.run_store();
        match blocking(move || store.newest(take)).await {
            Ok(runs) => runs,
            Err(error) => {
                tracing::warn!(%error, "Could not read the merge queue's run record");
                Vec::new()
            }
        }
    }

    /// [`Self::recent_runs`], each own run naming `owner` as who ran it:
    /// what a runner's page carries.
    pub async fn runs_by(&self, take: usize, owner: &str) -> Vec<RunRecord> {
        let mut runs = self.recent_runs(take).await;
        for run in runs.iter_mut().filter(|run| run.by.is_none()) {
            run.by = Some(owner.to_string());
        }
        runs
    }

    /// Keep a copy of each of `runs` (newest first, from the runner
    /// `owner`'s page) this queue's record lacks; returns how many it
    /// added. A page whose newest run was mirrored last costs no file IO.
    ///
    /// # Errors
    /// The run record can't be read or written.
    pub async fn mirror_runs(&self, runs: &[RunRecord], owner: &str) -> Result<usize, QueueError> {
        let Some(newest) = runs.first() else {
            return Ok(0);
        };
        let mut key = newest.key();
        key.0.get_or_insert_with(|| owner.to_string());
        if lock(&self.inner.mirrored_run).as_ref() == Some(&key) {
            return Ok(0);
        }
        let store = self.run_store();
        let (records, owner) = (runs.to_vec(), owner.to_string());
        let added = blocking(move || store.mirror(&records, &owner)).await?;
        *lock(&self.inner.mirrored_run) = Some(key);
        Ok(added)
    }

    /// Append `record` as an own run (logged); a write that fails is
    /// logged and nothing else.
    pub(super) async fn record_run(&self, record: RunRecord) {
        let store = self.run_store();
        match blocking(move || store.append(record)).await {
            Ok(record) => tracing::info!(
                run = record.seq,
                kind = record.kind.label(),
                round = record.round,
                entries = record.entries.len(),
                outcome = record.outcome.label(),
                cause = record.cause.label(),
                took_ms = record.took_ms,
                "Recorded a merge queue run"
            ),
            Err(error) => tracing::warn!(%error, "Could not record a merge queue run"),
        }
    }
}

impl Processor {
    /// A run of `kind` of `entries` starts now, in its round when a
    /// failed batch is narrowed down. What the integrator saw before is
    /// no part of it.
    pub(super) fn begin_run(&self, kind: RunKind, entries: &[MergeEntry]) -> RunRecord {
        let _earlier = self.facts();
        let round = self.planner().start_run();
        RunRecord::begin(kind, round, entries, Utc::now())
    }

    /// What the integrator saw since it was last asked.
    pub(super) fn facts(&self) -> RunFacts {
        self.queue.inner.integrator.take_facts()
    }

    /// The steps of the run of `entries` so far, from the first one's
    /// feed marks.
    pub(super) fn steps_of<'a>(
        &self,
        mut entries: impl Iterator<Item = &'a crate::entry::EntryId>,
    ) -> Vec<StageMark> {
        entries
            .next()
            .map(|id| self.queue.inner.feed.marks(id))
            .unwrap_or_default()
    }

    /// Record `run` as `verdict` says, with `facts` and `steps`.
    pub(super) async fn end_run(
        &self,
        run: RunRecord,
        verdict: Verdict,
        facts: RunFacts,
        steps: Vec<StageMark>,
    ) {
        let record = run.close(verdict, facts, steps, Utc::now());
        self.queue.record_run(record).await;
    }

    /// Put back what an earlier step or processor left running, or fail
    /// it once it was interrupted too often, after clearing the git locks
    /// it left; record it as cut off for `cause`, saying `why`. A stall
    /// counts toward a systemic streak ([`QueueState::note_stall`]), and
    /// when it makes one the entries waiting on it hear so. Returns the
    /// entries that failed.
    ///
    /// # Errors
    /// The queue can't be saved.
    pub(super) async fn recover_for(
        &self,
        cause: RunCause,
        why: &'static str,
    ) -> Result<Vec<MergeEntry>, QueueError> {
        self.queue.inner.integrator.clear_stale_locks().await;
        let max = self.queue.inner.limits.max_attempts;
        let feed = self.queue.feed().clone();
        let (mut failed, cut, systemic) = self
            .queue
            .change(move |state| {
                let now = Utc::now();
                let cut = cut_off(state);
                let failed = state.recover(now, max);
                let stalled = (cause == RunCause::Stall).then(|| {
                    let marks = cut.first().map(|entry| feed.marks(&entry.id));
                    let stage = marks.as_deref().and_then(stage_cut_in);
                    state.note_stall(&cut, stage, why, now)
                });
                let systemic = stalled.flatten().and_then(|_| state.systemic_hold());
                (failed, cut, systemic)
            })
            .await?;
        self.record_cut_off(&cut, cause, why).await;
        if let Some((hold, waiting)) = systemic {
            failed.retain(|entry| !waiting.iter().any(|w| w.id == entry.id));
            for entry in &waiting {
                self.announce_held(entry, hold.clone());
            }
        }
        self.queue.announce_finished(failed.clone());
        Ok(failed)
    }

    /// Record the run of `cut`, the entries it left running, as cut off
    /// for `cause`, saying `why`: from when the first of them started
    /// until now. Nothing for none.
    pub(super) async fn record_cut_off(&self, cut: &[MergeEntry], cause: RunCause, why: &str) {
        if cut.is_empty() {
            return;
        }
        let kind = if cut.len() > 1 {
            RunKind::Batch
        } else {
            RunKind::Single
        };
        let started = cut
            .iter()
            .filter_map(|entry| entry.started_at)
            .min()
            .unwrap_or_else(Utc::now);
        let run = RunRecord::begin(kind, None, cut, started);
        let steps = self.steps_of(cut.iter().map(|entry| &entry.id));
        let verdict = attribute::interrupted(cause, why);
        self.end_run(run, verdict, self.facts(), steps).await;
    }
}

/// The step a run whose steps so far were `marks` was cut off in: the
/// one still open, else its last.
fn stage_cut_in(marks: &[StageMark]) -> Option<crate::live::Stage> {
    let open = marks.iter().rev().find(|mark| mark.ended_at.is_none());
    open.or(marks.last()).map(|mark| mark.stage)
}

/// The entries `state` has running that are this queue's own: what a run
/// cut off left.
pub(super) fn cut_off(state: &QueueState) -> Vec<MergeEntry> {
    state
        .entries
        .iter()
        .filter(|entry| entry.status == MergeStatus::Running && entry.tested_by.is_none())
        .cloned()
        .collect()
}

fn lock<T>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}
