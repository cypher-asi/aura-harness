//! Changes by hand the hub made while its runner couldn't be told
//! ([`crate::QueueState::act_unsent`]): made on the hub's queue, kept in
//! its file, and sent to the runner on the next poll it answers, before
//! that poll's mirror, so the runner doesn't land an entry the hub
//! cancelled.

use super::RunnerLink;
use crate::entry::MergeStatus;
use crate::error::QueueError;
use crate::runner::{ActAnswer, ActRequest, RunnerError, RunnerPage};
use crate::state::{Delivery, QueueAction, Unsent};

impl RunnerLink {
    /// Make `action`, asked by `by`, that the runner couldn't be reached
    /// for (`error`), on the hub's queue, kept to send to the runner
    /// when it answers.
    pub(super) async fn act_unreached(
        &self,
        action: QueueAction,
        by: &str,
        error: &RunnerError,
    ) -> Result<ActAnswer, QueueError> {
        tracing::warn!(%error, "The merge queue runner can't be reached; the change by hand is made on the hub and sent when it answers");
        self.local.act_unsent(action, by).await
    }

    /// `page`, the runner's queue as just read, read again once the
    /// runner answered a change kept for it ([`Self::send_unsent`]), so
    /// the mirror reads what it made of them.
    pub(super) async fn after_unsent(&self, page: RunnerPage, finished: usize) -> RunnerPage {
        if !self.send_unsent(&page).await {
            return page;
        }
        match self.api.page(finished).await {
            Ok(fresh) => fresh,
            Err(error) => {
                tracing::warn!(%error, "Could not read the merge queue runner's queue again; mirroring the one read before");
                page
            }
        }
    }

    /// Send the runner, oldest first, each change kept for it, `page`
    /// being its queue. Stops at the first it can't be reached for: that
    /// one and those after it wait for the next poll. Returns whether it
    /// answered any.
    async fn send_unsent(&self, page: &RunnerPage) -> bool {
        let kept = match self.local.unsent().await {
            Ok(kept) => kept,
            Err(error) => {
                tracing::warn!(%error, "Could not read the changes kept for the merge queue runner");
                return false;
            }
        };
        let mut answered = false;
        for sent in kept {
            let request = ActRequest {
                action: sent.action.clone(),
                by: sent.by.clone(),
                entry: Some((sent.branch.clone(), sent.head.clone())),
            };
            let delivery = match self.api.act(&request).await {
                Ok(Ok(_)) => Delivery::Made,
                Ok(Err(refused)) => {
                    tracing::info!(%refused, branch = %sent.branch, "The merge queue runner refused a change made while it was away");
                    Delivery::Refused {
                        theirs: status_of(page, &sent),
                    }
                }
                Err(error) => {
                    tracing::warn!(%error, "The merge queue runner didn't take a kept change; it is sent again");
                    break;
                }
            };
            answered = true;
            if let Err(error) = self.local.delivered(sent, delivery).await {
                tracing::warn!(%error, "Could not record a change the merge queue runner answered");
                break;
            }
        }
        answered
    }
}

/// The runner's record, in `page`, of the push `sent` changed.
fn status_of(page: &RunnerPage, sent: &Unsent) -> Option<MergeStatus> {
    page.entries
        .iter()
        .rev()
        .find(|entry| entry.branch == sent.branch && entry.head == sent.head)
        .map(|entry| entry.status)
}
