//! Changes by hand to entries that the hub made while the cloud runner
//! that lands couldn't be told (`docs/merge-queue-runner.md` §4). They
//! are kept in the queue file, so a restart of the app keeps them, and
//! sent to the runner when it next answers, before the hub mirrors it
//! ([`crate::runner::RunnerLink::poll`]).
//!
//! ## Invariants
//!
//! - A change kept here is made on this queue at once, so the Queue tab
//!   shows it, and is sent in the order it was made. It is kept until
//!   the runner answers for it, whether it made it or refused it.
//! - A cancel the runner refused, of a push it has and didn't fail (it
//!   ran it, or started it, while it couldn't be told), is undone here:
//!   the entry waits again, so the mirror follows the runner's record of
//!   it. A cancel of a push the runner never got stays.
//! - A hand-back of the hub's whole queue to the runner
//!   ([`QueueState::forget_unsent`]) carries what the kept changes did:
//!   none is sent after it.

use super::{Acted, QueueAction, QueueState, Refused};
use crate::entry::MergeStatus;
use crate::report::FailureKind;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// A change by hand to an entry, made on this queue while the runner
/// that lands couldn't be told.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unsent {
    /// The change, naming the entry by this queue's id when it was made
    pub action: QueueAction,
    /// Who asked
    pub by: String,
    /// The entry's branch, which the runner finds it by with its head
    pub branch: String,
    /// The entry's head
    pub head: String,
    /// When it was made here
    pub at: DateTime<Utc>,
}

/// What the runner made of an [`Unsent`] change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delivery {
    /// It made it too
    Made,
    /// It refused it
    Refused {
        /// Its record of the entry's push, when it has one
        theirs: Option<MergeStatus>,
    },
}

impl QueueState {
    /// Do `action`, asked by `by`, at `now`, as [`Self::act`] does, and
    /// keep it to send to the runner when it changes an entry.
    ///
    /// # Errors
    /// [`Refused`] as [`Self::act`] refuses; nothing is kept then.
    pub fn act_unsent(
        &mut self,
        action: &QueueAction,
        by: &str,
        now: DateTime<Utc>,
    ) -> Result<Acted, Refused> {
        let push = action
            .id()
            .and_then(|id| self.entries.iter().find(|entry| &entry.id == id))
            .map(|entry| (entry.branch.clone(), entry.head.clone()));
        let mut acted = self.act(action, by, now)?;
        if let Some((branch, head)) = push {
            self.unsent.push(Unsent {
                action: action.clone(),
                by: by.to_string(),
                branch,
                head,
                at: now,
            });
            acted
                .said
                .push_str("; the cloud runner can't be reached now and is told when it answers");
        }
        Ok(acted)
    }

    /// The runner answered `sent` as `delivery` says, at `now`: it is
    /// kept no longer. Returns whether an entry changed: a cancel it
    /// refused, of a push it ran, undone.
    pub fn delivered(&mut self, sent: &Unsent, delivery: Delivery, now: DateTime<Utc>) -> bool {
        if let Some(at) = self.unsent.iter().position(|kept| kept == sent) {
            self.unsent.remove(at);
        }
        let ran_there = matches!(
            delivery,
            Delivery::Refused { theirs: Some(status) } if status != MergeStatus::Failed
        );
        ran_there
            && matches!(sent.action, QueueAction::Cancel { .. })
            && self.undo_cancel(sent, now)
    }

    /// Put the push `sent` cancelled back to wait at `now`, unless it
    /// finished here another way since.
    fn undo_cancel(&mut self, sent: &Unsent, now: DateTime<Utc>) -> bool {
        let cancelled = self.entries.iter_mut().rev().find(|entry| {
            entry.branch == sent.branch
                && entry.head == sent.head
                && entry.status == MergeStatus::Failed
                && entry.superseded_by.is_none()
                && entry
                    .failure
                    .as_ref()
                    .is_some_and(|failure| failure.kind == FailureKind::Cancelled)
        });
        let Some(entry) = cancelled else {
            return false;
        };
        entry.status = MergeStatus::Queued;
        entry.finished_at = None;
        entry.failure = None;
        entry.updated_at = Some(now);
        entry.detail = Some(format!(
            "the cancel by {} reached the cloud runner after it had started it; \
             it shows as the runner has it",
            sent.by
        ));
        true
    }

    /// Forget every kept change: the runner was given this whole queue,
    /// which carries what they did. Whether any was kept.
    pub fn forget_unsent(&mut self) -> bool {
        let kept = !self.unsent.is_empty();
        self.unsent.clear();
        kept
    }
}

#[cfg(test)]
mod tests;
