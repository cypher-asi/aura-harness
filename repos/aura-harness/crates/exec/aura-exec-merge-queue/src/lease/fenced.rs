//! The fenced landing push: the target and a renewal of the lease, in
//! one atomic push, with the lease's lock let go of while git talks to
//! the remote.
//!
//! ## Invariants
//!
//! - The remote's compare-and-swap on the lease's ref is the fence, not
//!   the lock: a push made from a lease another queue has taken since
//!   moves nothing, whether the lease moved before the push started
//!   (`stale info`) or while it was under way (the remote can't lock the
//!   lease at the sha the push expected, and the whole atomic push
//!   fails).
//! - The cache lock (`held`) is taken only to prepare the push and to
//!   record how it went, never while git runs, so a renewal
//!   ([`RemoteLease::claim`]) never waits for a push (q824, q844). The
//!   `pushing` lock is taken first and held throughout; a claim only
//!   tries it and answers from the cache while it is held.
//! - The cache is updated only when it still names the lease the push
//!   was made from, so nothing a claim recorded meanwhile is overwritten.
//! - A push cut off (its future dropped) frees both locks and leaves the
//!   cache as it was; the remote has the lease the push left, which the
//!   next claim reads.

use super::{rejected, Fenced, Held, LeaseRecord, Ownership, RemoteLease};
use crate::error::QueueError;
use crate::git;

impl RemoteLease {
    /// Push `landing` to `branch` (`refs/heads/main`) on the remote,
    /// atomically with a renewal of the lease this queue holds: both, or
    /// neither. The branch is never forced.
    ///
    /// # Errors
    /// Git failed for another reason than a rejection (the push may have
    /// landed all the same when it timed out).
    pub async fn push_fenced(&self, landing: &str, branch: &str) -> Result<Fenced, QueueError> {
        self.push_fenced_from(landing, branch, None).await
    }

    /// [`Self::push_fenced`], forced over `from`, the branch's tip as
    /// read: a lane rebuilt on its parent ([`crate::lanes`]) drops the
    /// merges it had. A branch that moved from `from` meanwhile is
    /// [`Fenced::Moved`], and nothing moves.
    ///
    /// # Errors
    /// As [`Self::push_fenced`].
    pub async fn push_fenced_over(
        &self,
        landing: &str,
        branch: &str,
        from: &str,
    ) -> Result<Fenced, QueueError> {
        self.push_fenced_from(landing, branch, Some(from)).await
    }

    async fn push_fenced_from(
        &self,
        landing: &str,
        branch: &str,
        over: Option<&str>,
    ) -> Result<Fenced, QueueError> {
        let _pushing = self.pushing.lock().await;
        let Some((from, renewed)) = self.prepare_push().await? else {
            return Ok(Fenced::NotOwner);
        };
        let lease_ref = &self.lease_ref;
        let lease = format!("--force-with-lease={lease_ref}:{from}");
        let (forced, target_spec) = match over {
            Some(tip) => (
                Some(format!("--force-with-lease={branch}:{tip}")),
                format!("+{landing}:{branch}"),
            ),
            None => (None, format!("{landing}:{branch}")),
        };
        let lease_spec = format!("{}:{lease_ref}", renewed.sha);
        let mut args = vec!["push", "--atomic", "--porcelain", &lease];
        args.extend(forced.as_deref());
        args.extend([self.remote.as_str(), &target_spec, &lease_spec]);
        let pushed = self.remote_git(&args).await?;
        let fenced = fenced_outcome(&pushed, lease_ref);
        self.record_push(&from, fenced.as_ref(), renewed).await;
        fenced.ok_or_else(|| QueueError::Git {
            command: "push".to_string(),
            reason: format!(
                "fenced push to {}: {}\n{}",
                self.remote, pushed.stdout, pushed.stderr
            ),
        })
    }

    /// The lease the push is fenced on (its sha) and the renewal it
    /// pushes; `None` when this queue doesn't hold the lease. Takes it
    /// again first when it expired by this queue's clock.
    async fn prepare_push(&self) -> Result<Option<(String, Held)>, QueueError> {
        let mut held = self.held.lock().await;
        let now = (self.clock)();
        let expired = held
            .as_ref()
            .is_none_or(|current| current.record.expires_at <= now);
        if expired && self.try_claim(&mut held).await? != Ownership::Owned {
            return Ok(None);
        }
        let Some(current) = held.clone() else {
            return Ok(None);
        };
        let record = LeaseRecord {
            expires_at: now + self.times.ttl,
            ..current.record
        };
        let sha = self.commit(&record).await?;
        Ok(Some((current.sha, Held { sha, record })))
    }

    /// Record how the push from lease `from` went: the renewal it pushed
    /// is held once it landed, nothing once the lease was found taken.
    /// Left as it is when a claim changed it meanwhile.
    async fn record_push(&self, from: &str, fenced: Option<&Fenced>, renewed: Held) {
        let mut held = self.held.lock().await;
        if held.as_ref().is_none_or(|current| current.sha != from) {
            return;
        }
        match fenced {
            Some(Fenced::Pushed) => *held = Some(renewed),
            Some(Fenced::NotOwner) => *held = None,
            _ => {}
        }
    }
}

/// How an atomic fenced push on the lease at `lease_ref` went, from its
/// porcelain output; `None` when it failed for another reason.
pub(super) fn fenced_outcome(pushed: &git::GitOutput, lease_ref: &str) -> Option<Fenced> {
    if pushed.ok {
        return Some(Fenced::Pushed);
    }
    let said = format!("{}\n{}", pushed.stdout, pushed.stderr);
    let lease_line = said
        .lines()
        .find(|line| line.contains(lease_ref) && line.starts_with('!'));
    let stale = lease_line.is_some_and(|line| line.contains("stale info"));
    if stale || said.contains(&format!("cannot lock ref '{lease_ref}': is at")) {
        return Some(Fenced::NotOwner);
    }
    if said.contains("non-fast-forward")
        || said.contains("fetch first")
        || (said.contains("cannot lock ref '") && said.contains("': is at"))
    {
        return Some(Fenced::Moved);
    }
    // The remote refused a ref without saying why (GitHub's bare
    // `[remote rejected] (failed)`, q979 on 2026-12-04). The push is
    // atomic, so nothing moved: try again from the fetch. The retry is
    // fenced on the same lease, so a lease taken meanwhile still ends
    // in `stale info`, never a landing.
    if said.contains("[remote rejected]") {
        return Some(Fenced::Moved);
    }
    rejected(pushed).then_some(Fenced::Moved)
}
