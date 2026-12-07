//! Finding pushes the queue never heard of: the forge's open PRs from
//! `aura/*` branches, queued as if their agent had shipped them.
//!
//! The queue hears of a push from the agent's own push tool. A PR pushed
//! by hand with plain git or `gh`, or by an old cloud machine whose push
//! result names no commits, never reaches it and sits open. [`scan`]
//! lists the target's open PRs ([`Forge::open_pulls`], one read) and
//! [`pick`] chooses which to queue. [`branches`] finds pushes with no PR
//! yet the same way, from the remote's `aura/*` branches.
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
//! - A PR whose branch has an entry running is left alone: the running
//!   entry is the branch's. A push by hand meanwhile is found by the
//!   next scan.
//! - A PR whose head is a commit the queue made ([`crate::git::made_by_queue`])
//!   is left alone: a queue from before it landed main only pushed its
//!   merge to the branch, and left it there when the run didn't land; the
//!   branch's own entry runs again.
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

pub mod branches;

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
    let push = Push {
        branch: &pull.branch,
        head: &pull.head,
    };
    decide_push(push, entries, target, owner, made_by_queue).map_err(|skip| skip.why)
}

/// A branch and the head it points at on the remote.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Push<'a> {
    pub branch: &'a str,
    pub head: &'a str,
}

/// Why a push found on the forge isn't queued, and whether a later look
/// may queue it ([`Skip::again`]) or it is settled for that head.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skip {
    /// Why, for the log
    pub why: String,
    /// Whether the same head may be queued on a later look: what stopped
    /// it may pass (a run ending, a draft made ready, a read that failed)
    pub again: bool,
}

impl Skip {
    pub(crate) fn settled(why: impl Into<String>) -> Self {
        Self {
            why: why.into(),
            again: false,
        }
    }

    pub(crate) fn for_now(why: impl Into<String>) -> Self {
        Self {
            why: why.into(),
            again: true,
        }
    }
}

/// The rules every push found on the forge passes before it is queued,
/// open PR or bare branch: an agent's branch other than the target, not
/// in the queue's hands already, with an agent behind its code.
pub(crate) fn decide_push(
    push: Push<'_>,
    entries: &[MergeEntry],
    target: &str,
    owner: &dyn Fn(&str) -> Option<Origin>,
    made_by_queue: &dyn Fn(&str) -> bool,
) -> Result<MergeRequest, Skip> {
    if push.branch == target {
        return Err(Skip::settled("its branch is the target"));
    }
    if !push.branch.starts_with(AGENT_BRANCH_PREFIX) {
        return Err(Skip::settled(format!(
            "{} is not an agent's branch",
            push.branch
        )));
    }
    handled_by_queue(push, entries, made_by_queue)?;
    let code = code_of(push.branch)
        .ok_or_else(|| Skip::settled(format!("{} names no agent code", push.branch)))?;
    let origin = owner(code).ok_or_else(|| Skip::settled(format!("no agent has code {code}")))?;
    Ok(MergeRequest {
        push: QueuedPush {
            branch: push.branch.to_string(),
            head: push.head.to_string(),
            remote: Some("origin".to_string()),
        },
        origin: Origin {
            found_on_github: true,
            ..origin
        },
    })
}

/// Why the queue has `push` in hand already, if it does: its head is an
/// entry's; its branch has an entry running; or its head is a commit the
/// queue made, left on the branch by a queue from before it landed main
/// only (it pushed its merge to the PR's branch first).
fn handled_by_queue(
    push: Push<'_>,
    entries: &[MergeEntry],
    made_by_queue: &dyn Fn(&str) -> bool,
) -> Result<(), Skip> {
    let of_branch = || entries.iter().filter(|entry| entry.branch == push.branch);
    if of_branch().any(|entry| entry.head == push.head) {
        return Err(Skip::settled("its head is in the queue already"));
    }
    if of_branch().any(|entry| entry.status == MergeStatus::Running) {
        return Err(Skip::for_now("its branch has an entry running"));
    }
    if made_by_queue(push.head) {
        return Err(Skip::settled("its head is a commit the merge queue made"));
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
        let enqueued = queue
            .enqueue_observed(request, Some(pr.clone()), None)
            .await?;
        report.queued.push((pr, enqueued));
    }
    Ok(report)
}

/// The heads of `pulls` from agents' branches that the queue committed
/// itself, as the repo at `top` has them. The queue makes its merge
/// commits in that repo's worktree, so it has every one it made.
async fn queue_made_heads(top: &Path, pulls: &[OpenPull], target: &str) -> HashSet<String> {
    let agents = pulls
        .iter()
        .filter(|pull| pull.branch != target && pull.branch.starts_with(AGENT_BRANCH_PREFIX))
        .map(|pull| pull.head.as_str());
    made_heads(top, agents).await
}

/// Which of `heads` the queue committed itself, as the repo at `top` has
/// them ([`crate::git::made_by_queue`]).
pub(crate) async fn made_heads<'a>(
    top: &Path,
    heads: impl Iterator<Item = &'a str>,
) -> HashSet<String> {
    let mut made = HashSet::new();
    for head in heads {
        if crate::git::made_by_queue(top, head, GIT_TIMEOUT).await {
            made.insert(head.to_string());
        }
    }
    made
}

#[cfg(test)]
mod tests;
