//! What the processor does with a run that pushes from outside the queue
//! got in the way of ([`crate::batch::BatchOutcome::Settled`],
//! [`crate::batch::BatchOutcome::Moved`], [`RunOutcome::Requeued`]).
//!
//! ## Invariants
//!
//! - Neither changes the batch size: nothing was learned about the
//!   entries, so the next run is as large as this one was.
//! - An entry settled outside the queue is finished with its own record
//!   and announced like any finished entry, which is how its owner
//!   hears. Every other entry of its batch goes back uncharged.
//! - A target that keeps moving costs no entry anything, until it has
//!   moved under [`crate::batch::MOVED_RUNS`] runs in a row: then a batch
//!   falls back to one entry, and an entry alone fails, saying so. That
//!   bounds the work when the queue sees the target move wrongly.

use super::{Processor, QueueEvent};
use crate::entry::{EntryId, MergeEntry};
use crate::error::QueueError;
use crate::report::{Failure, FailureKind};
use crate::state::RunOutcome;
use chrono::Utc;

impl Processor {
    /// `settled` of the batch `ids` need no run: finish each as it ended
    /// and put the others back, to be batched again at once.
    pub(super) async fn batch_settled(
        &self,
        ids: Vec<EntryId>,
        settled: Vec<(EntryId, RunOutcome)>,
    ) -> Result<Vec<MergeEntry>, QueueError> {
        for id in &ids {
            self.queue.feed().take_marks(id);
        }
        let why = format!(
            "queued again; {} of its batch landed or lost their branch outside the queue",
            settled.len()
        );
        let finished = self
            .queue
            .change(move |state| {
                let now = Utc::now();
                let finished: Vec<MergeEntry> = settled
                    .into_iter()
                    .filter_map(|(id, outcome)| state.finish(&id, outcome, now))
                    .collect();
                state.release(&ids, &why, now);
                finished
            })
            .await?;
        for entry in &finished {
            tracing::info!(entry = %entry.id, branch = %entry.branch, status = entry.status.label(), detail = entry.detail.as_deref().unwrap_or_default(), "Settled outside the queue");
        }
        self.queue.announce_finished(finished.clone());
        self.queue.announce(QueueEvent::Changed);
        Ok(finished)
    }

    /// The target moved under every try of the batch `ids`: put it back,
    /// to run again as a batch unless that keeps happening.
    pub(super) async fn batch_moved(
        &self,
        ids: Vec<EntryId>,
    ) -> Result<Vec<MergeEntry>, QueueError> {
        let why = if self.planner().moved() {
            tracing::warn!(
                "The target moved under batch after batch; the next entry runs on its own"
            );
            self.planner().run_single();
            "queued again; the target kept moving under its batches, the next runs on its own"
        } else {
            "queued again; the target moved under its batch (a push from outside the queue)"
        };
        self.put_back(ids, why.to_string()).await
    }

    /// How an entry run on its own that ended as `outcome` ends: one put
    /// back for a target that moved is failed once that kept happening.
    pub(super) fn settle_moved(&self, outcome: RunOutcome) -> RunOutcome {
        let RunOutcome::Requeued(why) = outcome else {
            return outcome;
        };
        if !self.planner().moved() {
            return RunOutcome::Requeued(why);
        }
        RunOutcome::Failed(Failure::new(
            FailureKind::Other,
            format!(
                "the target or the branch moved under every try of {} runs in a row, by pushes \
                 from outside the queue; ship it again once they stop",
                crate::batch::MOVED_RUNS
            ),
        ))
    }
}
