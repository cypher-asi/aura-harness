//! The hold by hand under a cloud runner: the hub's queue file keeps it,
//! and the runner follows.
//!
//! The runner's queue file is a copy that can go: a runner on a new
//! machine starts with none, and a hold made while the hub held the lease
//! was never sent. So the hub never reads the runner's hold as the truth;
//! it makes the runner's match its own on every poll and before every
//! hand-back.
//!
//! ## Invariants
//!
//! - A hold or a resume is saved in the hub's queue file before the
//!   runner is told, and the runner's answer never undoes it.
//! - The runner is resumed only on what the hub's file says: when it
//!   can't be read, nothing is sent.
//! - Each poll reads the runner's page before the hub's file, so the
//!   action it sends is the hub's latest; whatever the order of a change
//!   and a poll, the next poll leaves both the same.

use super::RunnerLink;
use crate::error::QueueError;
use crate::runner::{ActAnswer, ActRequest, RunnerPage};
use crate::state::{Paused, QueueAction};

/// Who a resume sent to even the runner out is by.
const HUB: &str = "the hub's queue";

impl RunnerLink {
    /// Hold or resume the queue: on the hub's queue, which keeps it, then
    /// on the runner. The hub's refusal is the answer; a runner that
    /// can't be reached, or that already is as asked, changes nothing:
    /// it follows on its next poll.
    pub(super) async fn act_on_hold(
        &self,
        action: QueueAction,
        by: &str,
    ) -> Result<ActAnswer, QueueError> {
        let mut acted = match self.local.act(action.clone(), by).await? {
            Ok(acted) => acted,
            Err(refused) => return Ok(Err(refused)),
        };
        let request = ActRequest {
            action,
            by: by.to_string(),
            entry: None,
        };
        match self.api.act(&request).await {
            Ok(Ok(_)) => {}
            Ok(Err(refused)) => {
                tracing::info!(%refused, "The merge queue runner was already as the hub's hold says");
            }
            Err(error) => {
                tracing::warn!(%error, "The merge queue runner didn't hear of a hold; it follows once it answers");
                acted
                    .said
                    .push_str("; the runner, out of reach, follows once it answers");
            }
        }
        Ok(Ok(acted))
    }

    /// Make the runner's hold by hand, as `page` shows it, the hub's.
    /// Returns whether they match now.
    pub(super) async fn match_pause(&self, page: &RunnerPage) -> bool {
        let ours = match self.local.paused().await {
            Ok(ours) => ours,
            Err(error) => {
                tracing::warn!(%error, "Could not read the hub's hold; the runner's is left as it is");
                return false;
            }
        };
        let Some(request) = evening(ours.as_ref(), page.paused.as_ref()) else {
            return true;
        };
        match self.api.act(&request).await {
            Ok(Ok(acted)) => {
                tracing::info!(said = %acted.said, "The merge queue runner follows the hub's hold");
                true
            }
            // A resume refused: it wasn't held after all.
            Ok(Err(_)) if request.action == QueueAction::Resume => true,
            Ok(Err(refused)) => {
                tracing::warn!(%refused, "The merge queue runner refused the hub's hold");
                false
            }
            Err(error) => {
                tracing::warn!(%error, "The merge queue runner didn't take the hub's hold; it is sent again");
                false
            }
        }
    }
}

/// What makes the runner's hold `theirs` the hub's `ours`; `None` when
/// they already match (by who held it and why).
fn evening(ours: Option<&Paused>, theirs: Option<&Paused>) -> Option<ActRequest> {
    let (action, by) = match (ours, theirs) {
        (None, None) => return None,
        (Some(ours), Some(theirs)) if ours.by == theirs.by && ours.reason == theirs.reason => {
            return None
        }
        (Some(ours), _) => (
            QueueAction::Hold {
                reason: ours.reason.clone(),
            },
            ours.by.clone(),
        ),
        (None, Some(_)) => (QueueAction::Resume, HUB.to_string()),
    };
    Some(ActRequest {
        action,
        by,
        entry: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;

    fn paused(by: &str, reason: &str) -> Paused {
        Paused {
            by: by.to_string(),
            reason: reason.to_string(),
            since: Utc::now(),
        }
    }

    #[test]
    fn the_runner_is_made_to_hold_as_the_hub_does() {
        let held = paused("COO2", "fixing main");
        let other = paused("user", "lunch");
        let action = |ours: Option<&Paused>, theirs: Option<&Paused>| {
            evening(ours, theirs).map(|request| (request.action, request.by))
        };
        assert_eq!(action(None, None), None);
        assert_eq!(action(Some(&held), Some(&held)), None, "the same hold");
        let hold = Some((
            QueueAction::Hold {
                reason: "fixing main".to_string(),
            },
            "COO2".to_string(),
        ));
        assert_eq!(action(Some(&held), None), hold, "a runner that lost it");
        assert_eq!(action(Some(&held), Some(&other)), hold, "another hold");
        assert_eq!(
            action(None, Some(&held)),
            Some((QueueAction::Resume, HUB.to_string())),
            "resumed on the hub"
        );
    }
}
