//! Reading a PR right after the queue pushed to its branch.
//!
//! GitHub shows a push to a PR's branch a few seconds late: a read made
//! at once can still name the head from before the push. Taken at its
//! word, that read ends a batch that passed its checks with nothing
//! landed, or sends a single entry back to be merged and checked again.
//! [`read_after_push`] waits out only that stale view.
//!
//! ## Invariants
//!
//! - It waits only while the PR is open and still shows `before`, the
//!   head from before the queue's push. A closed or merged PR, the
//!   pushed head, or any other head (someone else pushed) is returned at
//!   once, so a real change still stops the landing as before.
//! - It waits at most the sum of `waits` ([`SETTLE_WAITS`]: about 30
//!   seconds), then returns the last read, stale or not.

use crate::forge::{Forge, ForgeError, PrState, PullRequest};
use std::time::Duration;

/// The pauses between reads while GitHub still shows the head from
/// before a push: about 30 seconds in all.
pub(super) const SETTLE_WAITS: [Duration; 7] = [
    Duration::from_millis(250),
    Duration::from_millis(500),
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(4),
    Duration::from_secs(8),
    Duration::from_secs(14),
];

/// PR `number` as the forge has it once it shows the queue's push of
/// `pushed` over `before`, waiting `waits` between reads while it still
/// shows `before`.
///
/// # Errors
/// A read failed.
pub(super) async fn read_after_push(
    forge: &dyn Forge,
    number: u64,
    pushed: &str,
    before: &str,
    waits: &[Duration],
) -> Result<PullRequest, ForgeError> {
    let mut now = forge.pr(number).await?;
    for wait in waits {
        let stale = now.state == PrState::Open && now.head == before && before != pushed;
        if !stale {
            break;
        }
        tracing::debug!(
            pr = number,
            "GitHub doesn't show the queue's push yet; reading again"
        );
        tokio::time::sleep(*wait).await;
        now = forge.pr(number).await?;
    }
    Ok(now)
}

#[cfg(test)]
mod tests;
