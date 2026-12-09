//! An entry run on its own: to its end, timed, announced and recorded
//! ([`crate::runs`]).

use super::{Processor, QueueEvent, LANDED_CHECK};
use crate::entry::{MergeEntry, MergeStatus};
use crate::error::QueueError;
use crate::report::Hold;
use crate::runs::{attribute, RunKind};
use crate::state::RunOutcome;
use chrono::Utc;
use std::time::Duration;

impl Processor {
    /// Run the claimed `entry` to its end; returns it as it ended (queued
    /// again when it ran into a hold).
    ///
    /// # Errors
    /// The queue can't be saved.
    pub(super) async fn run_one(
        &self,
        entry: MergeEntry,
    ) -> Result<Option<MergeEntry>, QueueError> {
        let queue = &self.queue;
        queue.announce(QueueEvent::Changed);
        tracing::info!(entry = %entry.id, branch = %entry.branch, head = %entry.short_head(), "Merging");
        let run = self.begin_run(RunKind::Single, std::slice::from_ref(&entry));
        let limit = queue.inner.limits.entry_timeout;
        let integrating = queue.inner.integrator.integrate(&entry);
        let (outcome, timed_out) = match tokio::time::timeout(limit, integrating).await {
            Ok(outcome) => (outcome, false),
            Err(_) => (self.timed_out(&entry, limit).await, true),
        };
        // Its end is known: a stop from here on waits until it is saved.
        let _recording = queue.recording();
        let id = entry.id.clone();
        let outcome = self.settle_moved(outcome);
        let requeued = matches!(outcome, RunOutcome::Requeued(_));
        let held = match &outcome {
            RunOutcome::Held(hold) => Some(hold.clone()),
            _ => None,
        };
        let facts = self.facts();
        let verdict = attribute::single(&outcome, &facts, timed_out);
        let stages = queue.inner.feed.take_marks(&id);
        self.end_run(run, verdict, facts, stages.clone()).await;
        let ended = held.is_none() && !requeued;
        let (finished, systemic) = queue
            .change(move |state| {
                if ended {
                    state.set_stages(&id, stages);
                }
                let finished = state.finish(&id, outcome, Utc::now());
                (finished, state.systemic_hold())
            })
            .await?;
        let Some(finished) = finished else {
            return Ok(None);
        };
        self.announce_ended(&finished, held, requeued, systemic);
        Ok(Some(finished))
    }

    /// Announce how the entry run on its own ended as `finished`: held
    /// when it ran into `held`, queued again when `requeued`, else
    /// finished, unless its failure made the queue's `systemic` hold,
    /// which every entry waiting on it hears.
    fn announce_ended(
        &self,
        finished: &MergeEntry,
        held: Option<Hold>,
        requeued: bool,
        systemic: Option<(Hold, Vec<MergeEntry>)>,
    ) {
        if let Some(hold) = held {
            self.announce_held(finished, hold);
            return;
        }
        if requeued {
            tracing::info!(entry = %finished.id, "The target kept moving under the run; its entry is queued again");
            self.queue.announce(QueueEvent::Changed);
            return;
        }
        if finished.status == MergeStatus::Queued {
            if let Some((hold, waiting)) = systemic {
                for entry in &waiting {
                    self.announce_held(entry, hold.clone());
                }
                return;
            }
        }
        tracing::info!(entry = %finished.id, status = finished.status.label(), "Merge ended");
        self.queue.announce_finished(vec![finished.clone()]);
    }

    pub(super) fn announce_held(&self, entry: &MergeEntry, hold: Hold) {
        tracing::warn!(entry = %entry.id, reason = %hold.reason, "The merge queue holds");
        self.queue.announce(QueueEvent::Held {
            entry: Box::new(entry.clone()),
            hold,
        });
    }

    /// How an entry that ran past `limit` ended: merged when it landed
    /// before it was cut off, else failed.
    async fn timed_out(&self, entry: &MergeEntry, limit: Duration) -> RunOutcome {
        let minutes = limit.as_secs() / 60;
        let integrator = &self.queue.inner.integrator;
        match tokio::time::timeout(LANDED_CHECK, integrator.landed(entry)).await {
            Ok(Some(merged)) => RunOutcome::Merged {
                merged,
                note: format!("landed; the run then passed its {minutes} minute limit"),
                pr: entry.pr.clone(),
            },
            _ => RunOutcome::Failed(format!("took longer than {minutes} minutes").into()),
        }
    }
}
