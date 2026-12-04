//! Finding pushes the queue never heard of: the forge's open PRs from
//! `aura/*` branches, queued as if their agent had shipped them.
//!
//! The queue hears of a push from the agent's own push tool. A PR pushed
//! by hand with plain git or `gh`, or by an old cloud machine whose push
//! result names no commits, never reaches it and sits open. [`scan`]
//! lists the target's open PRs ([`Forge::open_pulls`], one read) and
//! [`pick`] chooses which to queue.
//!
//! ## Invariants
//!
//! - Only an open, non-draft PR from a branch of this repository (no
//!   fork) named `aura/<slug>-<code>`, other than the target, is queued.
//! - A PR whose head is already an entry of its branch, in any state
//!   (queued, running, merged or failed, archived to the history file
//!   too, up to [`SCAN_HISTORY`] finished entries), is left alone: a failed head
//!   isn't retried until it moves, and nothing is queued twice. A moved
//!   head is queued again, as a re-push is.
//! - A PR whose branch has an entry running is left alone: while it
//!   lands, the queue pushes its own merge commit to the branch, and the
//!   running entry is the branch's. A push by hand meanwhile is found by
//!   the next scan.
//! - A PR whose head is a commit the queue made ([`crate::git::made_by_queue`])
//!   is left alone: a run or batch that didn't land left it on the branch,
//!   and the branch's own entry runs it again.
//! - An owner is never guessed: a branch whose code names no agent is
//!   skipped, and [`Scanned::skipped`] says why.
//! - Entries go in through [`MergeQueue::enqueue`], so the queue's own
//!   rules (one running entry, a broken target parking entries) apply.
//! - The scan only reads the forge. A forge error is returned for the
//!   caller to log; it never stops the processor.

use crate::config::GIT_TIMEOUT;
use crate::entry::{MergeEntry, MergeRequest, MergeStatus, Origin, QueuedPush};
use crate::error::QueueError;
use crate::forge::{Forge, ForgeError, OpenPull};
use crate::processor::MergeQueue;
use crate::report::PrRef;
use crate::state::Enqueued;
use std::collections::HashSet;
use std::path::Path;

/// Finished entries a scan checks heads against, archived ones included
/// ([`MergeQueue::page`]): a failed head older than these whose PR is
/// still open is queued once more, then fails as before.
pub const SCAN_HISTORY: usize = 1_000;

/// The prefix of the branches aura's agents push.
pub const AGENT_BRANCH_PREFIX: &str = "aura/";

/// Which open PRs to queue, and which were left and why.
#[derive(Debug, Default)]
pub struct Scanned {
    /// The pushes to queue, each with its PR
    pub queue: Vec<(PrRef, MergeRequest)>,
    /// The PRs left alone and why, for the log
    pub skipped: Vec<(PrRef, String)>,
}

/// The agent code a branch names: the last `-` part of
/// `aura/<slug>-<code>` (`aura/fix-scroll-rus12` is `rus12`).
#[must_use]
pub fn code_of(branch: &str) -> Option<&str> {
    let rest = branch.strip_prefix(AGENT_BRANCH_PREFIX)?;
    let (_, code) = rest.rsplit_once('-')?;
    let valid = !code.is_empty()
        && code.chars().all(|c| c.is_ascii_alphanumeric())
        && code.chars().any(|c| c.is_ascii_digit());
    valid.then_some(code)
}

/// Choose from `pulls`, the target's open PRs, the ones to queue against
/// `entries`, the queue's entries. `owner` names the agent with a code
/// (`None`: no such agent); `made_by_queue` tells a head the queue
/// committed itself ([`crate::git::made_by_queue`]).
#[must_use]
pub fn pick(
    pulls: &[OpenPull],
    entries: &[MergeEntry],
    target: &str,
    owner: &dyn Fn(&str) -> Option<Origin>,
    made_by_queue: &dyn Fn(&str) -> bool,
) -> Scanned {
    let mut scanned = Scanned::default();
    for pull in pulls {
        match decide(pull, entries, target, owner, made_by_queue) {
            Ok(request) => scanned.queue.push((pull.pr.clone(), request)),
            Err(why) => scanned.skipped.push((pull.pr.clone(), why)),
        }
    }
    scanned
}

fn decide(
    pull: &OpenPull,
    entries: &[MergeEntry],
    target: &str,
    owner: &dyn Fn(&str) -> Option<Origin>,
    made_by_queue: &dyn Fn(&str) -> bool,
) -> Result<MergeRequest, String> {
    if pull.draft {
        return Err("a draft".to_string());
    }
    if pull.fork {
        return Err("from a fork".to_string());
    }
    if pull.branch == target {
        return Err("its branch is the target".to_string());
    }
    if !pull.branch.starts_with(AGENT_BRANCH_PREFIX) {
        return Err(format!("{} is not an agent's branch", pull.branch));
    }
    handled_by_queue(pull, entries, made_by_queue)?;
    let code =
        code_of(&pull.branch).ok_or_else(|| format!("{} names no agent code", pull.branch))?;
    let origin = owner(code).ok_or_else(|| format!("no agent has code {code}"))?;
    Ok(MergeRequest {
        push: QueuedPush {
            branch: pull.branch.clone(),
            head: pull.head.clone(),
            remote: Some("origin".to_string()),
        },
        origin: Origin {
            found_on_github: true,
            ..origin
        },
    })
}

/// Why the queue has `pull` in hand already, if it does: its head is an
/// entry's; its branch has an entry running, which moves the branch to
/// the queue's own merge commit while it lands; or its head is such a
/// commit, left on the branch by a run or batch that didn't land.
fn handled_by_queue(
    pull: &OpenPull,
    entries: &[MergeEntry],
    made_by_queue: &dyn Fn(&str) -> bool,
) -> Result<(), String> {
    let of_branch = || entries.iter().filter(|entry| entry.branch == pull.branch);
    if of_branch().any(|entry| entry.head == pull.head) {
        return Err("its head is in the queue already".to_string());
    }
    if of_branch().any(|entry| entry.status == MergeStatus::Running) {
        return Err("its branch has an entry running".to_string());
    }
    if made_by_queue(&pull.head) {
        return Err("its head is a commit the merge queue made".to_string());
    }
    Ok(())
}

/// What one scan did.
#[derive(Debug, Default)]
pub struct ScanReport {
    /// The PRs queued and the entry each went in as
    pub queued: Vec<(PrRef, Enqueued)>,
    /// The PRs left alone and why
    pub skipped: Vec<(PrRef, String)>,
}

/// Why a scan stopped.
#[derive(Debug, thiserror::Error)]
pub enum ScanError {
    /// Listing the PRs failed: GitHub unreachable, or the hub's
    /// credentials refused (the message says how to sign in)
    #[error(transparent)]
    Forge(#[from] ForgeError),
    /// The queue couldn't take an entry
    #[error(transparent)]
    Queue(#[from] QueueError),
}

/// List `forge`'s open PRs into `target` and queue the ones [`pick`]
/// chooses.
///
/// # Errors
/// Listing failed, or the queue couldn't be saved.
pub async fn scan(
    queue: &MergeQueue,
    forge: &dyn Forge,
    target: &str,
    owner: &(dyn Fn(&str) -> Option<Origin> + Sync),
) -> Result<ScanReport, ScanError> {
    let pulls = forge.open_pulls(target).await?;
    // The live entries and the newest archived ones: an old failed head
    // whose PR is still open must not come back once it is archived.
    let entries = queue.page(SCAN_HISTORY).await.entries;
    let made = queue_made_heads(&queue.repo().top, &pulls, target).await;
    let Scanned {
        queue: picked,
        skipped,
    } = pick(&pulls, &entries, target, owner, &|head| made.contains(head));
    let mut report = ScanReport {
        skipped,
        ..ScanReport::default()
    };
    for (pr, request) in picked {
        let enqueued = queue.enqueue(request).await?;
        report.queued.push((pr, enqueued));
    }
    Ok(report)
}

/// The heads of `pulls` from agents' branches that the queue committed
/// itself, as the repo at `top` has them. The queue makes its merge
/// commits in that repo's worktree, so it has every one it made.
async fn queue_made_heads(top: &Path, pulls: &[OpenPull], target: &str) -> HashSet<String> {
    let mut made = HashSet::new();
    let agents = pulls
        .iter()
        .filter(|pull| pull.branch != target && pull.branch.starts_with(AGENT_BRANCH_PREFIX));
    for pull in agents {
        if crate::git::made_by_queue(top, &pull.head, GIT_TIMEOUT).await {
            made.insert(pull.head.clone());
        }
    }
    made
}

#[cfg(test)]
mod tests;
