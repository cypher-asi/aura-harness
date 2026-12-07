//! Finding pushes from the remote's branches: every `aura/*` branch head
//! the queue doesn't have, PR or not, queued as its agent's
//! (`docs/merge-queue-roadmap.md` §2.1). The remote is the record of what
//! was pushed; the runner reads it itself ([`crate::runner`]) instead of
//! waiting for the app to forward each push.
//!
//! [`list_agent_branches`] reads the heads (one `ls-remote`), [`screen`]
//! applies the rules every push found on the forge passes
//! ([`super::decide_push`]), [`fetch_facts`] reads what the screened heads
//! are (one fetch), and [`judge`] applies the rules of bare branches.
//!
//! ## Invariants
//!
//! - Everything a PR scan skips is skipped here too ([`super::decide_push`]).
//! - A branch whose open PR is a draft waits until it is made ready.
//! - A head the target holds already is never queued: it landed, by the
//!   queue or by hand.
//! - A head committed more than `fresh_for` ago (the queue's
//!   [`crate::Limits::queued_ttl`]) is not queued: a queue on a fresh disk
//!   doesn't take in every old branch the remote still has. A new push or
//!   a requeue by hand still queues it.
//! - Each skip says whether a later look may queue the same head
//!   ([`Skip::again`]); a head whose facts couldn't be read is looked at
//!   again.
//! - Only reads: `ls-remote`, a fetch into the queue's private
//!   `refs/aura-queue/intake/*` refs (deleted after), and local reads.

use super::{decide_push, Push, Skip, AGENT_BRANCH_PREFIX};
use crate::entry::{MergeEntry, MergeRequest, Origin};
use crate::error::QueueError;
use crate::git;
use chrono::{DateTime, Utc};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::Duration;

/// Where a fact fetch puts the refs it reads, deleted after.
const INTAKE_REFS: &str = "refs/aura-queue/intake";

/// A branch on the remote and the commit it points at.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct BranchHead {
    /// The branch (`aura/fix-rus1`)
    pub branch: String,
    /// The commit it points at
    pub head: String,
}

/// What the queue's repo says of a head, once fetched.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeadFacts {
    /// The target holds it already
    pub on_target: bool,
    /// When it was committed
    pub committed_at: DateTime<Utc>,
}

/// The rules every push found on the forge passes ([`super::decide_push`]).
pub struct Screen<'a> {
    /// The queue's entries, the newest archived ones included
    pub entries: &'a [MergeEntry],
    /// The target branch
    pub target: &'a str,
    /// The agent behind an agent code (`None`: no such agent)
    pub owner: &'a dyn Fn(&str) -> Option<Origin>,
    /// Whether a head is a commit the queue made
    pub made_by_queue: &'a dyn Fn(&str) -> bool,
}

/// The rules only bare branches need.
pub struct Judge<'a> {
    /// The target branch
    pub target: &'a str,
    /// Branches whose open PR is a draft
    pub drafts: &'a HashSet<String>,
    /// What [`fetch_facts`] found, by head
    pub facts: &'a HashMap<String, HeadFacts>,
    /// Now
    pub now: DateTime<Utc>,
    /// How old a head may be and still be queued
    pub fresh_for: chrono::Duration,
}

/// The pushes to queue and the heads left, each with why.
#[derive(Debug, Default)]
pub struct Picked {
    /// The pushes to queue
    pub queue: Vec<MergeRequest>,
    /// The heads left and why
    pub skipped: Vec<(BranchHead, Skip)>,
}

/// The agents' branches in `ls-remote`'s output `listed`.
#[must_use]
pub fn parse_ls_remote(listed: &str) -> Vec<BranchHead> {
    listed
        .lines()
        .filter_map(|line| {
            let (head, name) = line.trim().split_once('\t')?;
            let branch = name.trim().strip_prefix("refs/heads/")?;
            let is_sha = !head.is_empty() && head.chars().all(|c| c.is_ascii_hexdigit());
            (is_sha && branch.starts_with(AGENT_BRANCH_PREFIX)).then(|| BranchHead {
                branch: branch.to_string(),
                head: head.to_string(),
            })
        })
        .collect()
}

/// The agents' branches on `remote` of the repo at `top`, one
/// `ls-remote`.
///
/// # Errors
/// The remote couldn't be read.
pub async fn list_agent_branches(
    top: &Path,
    remote: &str,
    timeout: Duration,
) -> Result<Vec<BranchHead>, QueueError> {
    let pattern = format!("refs/heads/{AGENT_BRANCH_PREFIX}*");
    let listed = git::ok(top, &["ls-remote", remote, &pattern], timeout).await?;
    Ok(parse_ls_remote(&listed))
}

/// Split `heads` into the pushes that pass `rules` and those skipped.
#[must_use]
pub fn screen(heads: &[BranchHead], rules: &Screen<'_>) -> Picked {
    let mut picked = Picked::default();
    for found in heads {
        let push = Push {
            branch: &found.branch,
            head: &found.head,
        };
        match decide_push(
            push,
            rules.entries,
            rules.target,
            rules.owner,
            rules.made_by_queue,
        ) {
            Ok(request) => picked.queue.push(request),
            Err(skip) => picked.skipped.push((found.clone(), skip)),
        }
    }
    picked
}

/// Split `candidates`, screened pushes, into those to queue and those
/// `rules` skip.
#[must_use]
pub fn judge(candidates: Vec<MergeRequest>, rules: &Judge<'_>) -> Picked {
    let mut picked = Picked::default();
    for request in candidates {
        match passes(&request, rules) {
            Ok(()) => picked.queue.push(request),
            Err(skip) => {
                let found = BranchHead {
                    branch: request.push.branch,
                    head: request.push.head,
                };
                picked.skipped.push((found, skip));
            }
        }
    }
    picked
}

fn passes(request: &MergeRequest, rules: &Judge<'_>) -> Result<(), Skip> {
    if rules.drafts.contains(&request.push.branch) {
        return Err(Skip::for_now("its PR is a draft"));
    }
    let facts = rules
        .facts
        .get(&request.push.head)
        .ok_or_else(|| Skip::for_now("its commit couldn't be read"))?;
    if facts.on_target {
        return Err(Skip::settled(format!("{} holds its head", rules.target)));
    }
    if facts.committed_at + rules.fresh_for < rules.now {
        return Err(Skip::settled(format!(
            "its head was committed over {} h ago",
            rules.fresh_for.num_hours()
        )));
    }
    Ok(())
}

/// [`screen`], then [`judge`], the skips of both together.
#[must_use]
pub fn pick_branches(heads: &[BranchHead], screen_by: &Screen<'_>, judge_by: &Judge<'_>) -> Picked {
    let screened = screen(heads, screen_by);
    let mut judged = judge(screened.queue, judge_by);
    let mut skipped = screened.skipped;
    skipped.append(&mut judged.skipped);
    judged.skipped = skipped;
    judged
}

/// Whether the queue's target already contains this observed push. Only a
/// positive git result skips admission: a missing target (first landing)
/// or an unreadable remote must not silently drop a push. Never consult
/// the agent's current HEAD, index or working tree.
pub async fn holds_push(top: &Path, target: &str, push: &crate::QueuedPush) -> bool {
    let timeout = crate::config::GIT_TIMEOUT;
    let head = &push.head;
    if !matches!(head.len(), 40 | 64) || !head.bytes().all(|b| b.is_ascii_hexdigit()) {
        return false;
    }
    let reference = format!("refs/heads/{target}");
    let tip = match push.remote.as_deref() {
        None => reference,
        Some("origin") => {
            let Ok(listed) = git::ok(top, &["ls-remote", "origin", &reference], timeout).await
            else {
                return false;
            };
            let Some((tip, name)) = listed.trim().split_once('\t') else {
                return false;
            };
            if name != reference {
                return false;
            }
            if tip == head {
                return true;
            }
            // A hub clone need not have the remote tip. Fetch its objects
            // without moving any local ref (including FETCH_HEAD).
            if git::ok(top, &["cat-file", "-e", tip], timeout)
                .await
                .is_err()
            {
                let mut args = git::FETCH_ARGS.to_vec();
                args.extend(["--no-write-fetch-head", "origin", tip]);
                if git::ok(top, &args, timeout).await.is_err() {
                    return false;
                }
            }
            tip.to_string()
        }
        Some(_) => return false,
    };
    git::run(top, &["merge-base", "--is-ancestor", head, &tip], timeout)
        .await
        .is_ok_and(|out| out.ok)
}

/// What the repo at `top` says of each of `candidates`' heads, after one
/// fetch of `target` and their branches from `remote`. A head the fetch
/// didn't bring (its branch moved meanwhile) has no facts.
///
/// # Errors
/// The fetch failed (a branch deleted since it was listed, the remote
/// unreachable).
pub async fn fetch_facts(
    top: &Path,
    remote: &str,
    target: &str,
    candidates: &[MergeRequest],
    timeout: Duration,
) -> Result<HashMap<String, HeadFacts>, QueueError> {
    let target_ref = format!("{INTAKE_REFS}/target");
    let mut refs = vec![target_ref.clone()];
    let mut specs = vec![format!("+refs/heads/{target}:{target_ref}")];
    for (index, request) in candidates.iter().enumerate() {
        let local = format!("{INTAKE_REFS}/{index}");
        specs.push(format!("+refs/heads/{}:{local}", request.push.branch));
        refs.push(local);
    }
    let mut args: Vec<&str> = git::FETCH_ARGS.to_vec();
    args.extend(["--no-write-fetch-head", remote]);
    let mut fetched = git::ok(top, &[&args[..], &as_strs(&specs)].concat(), timeout).await;
    if fetched
        .as_ref()
        .is_err_and(|error| lacks_target(error, target))
    {
        // A remote with no target yet (the queue creates it with its
        // first landing): its heads are on no target, so fetch them alone.
        let heads = specs.get(1..).unwrap_or_default();
        fetched = git::ok(top, &[&args[..], &as_strs(heads)].concat(), timeout).await;
    }
    let facts = match fetched {
        Ok(_) => Ok(read_facts(top, &target_ref, candidates, timeout).await),
        Err(error) => Err(error),
    };
    for reference in &refs {
        // A ref left behind is only overwritten by the next fetch.
        let _ = git::run(top, &["update-ref", "-d", reference], timeout).await;
    }
    facts
}

/// `specs` as the `&str`s git's arguments take.
fn as_strs(specs: &[String]) -> Vec<&str> {
    specs.iter().map(String::as_str).collect()
}

/// Whether a fetch failed with `error` because the remote lacks `target`.
fn lacks_target(error: &QueueError, target: &str) -> bool {
    let QueueError::Git { reason, .. } = error else {
        return false;
    };
    let wanted = format!("refs/heads/{target}");
    reason
        .lines()
        .any(|line| line.contains("couldn't find remote ref") && line.trim_end().ends_with(&wanted))
}

async fn read_facts(
    top: &Path,
    target_ref: &str,
    candidates: &[MergeRequest],
    timeout: Duration,
) -> HashMap<String, HeadFacts> {
    let mut facts = HashMap::new();
    for request in candidates {
        let head = &request.push.head;
        if let Some(found) = facts_of(top, target_ref, head, timeout).await {
            facts.insert(head.clone(), found);
        }
    }
    facts
}

/// `head`'s facts; `None` when the repo lacks it or git fails.
async fn facts_of(
    top: &Path,
    target_ref: &str,
    head: &str,
    timeout: Duration,
) -> Option<HeadFacts> {
    let commit = format!("{head}^{{commit}}");
    let dated = git::ok(top, &["log", "-1", "--format=%ct", &commit, "--"], timeout)
        .await
        .ok()?;
    let committed_at = DateTime::from_timestamp(dated.trim().parse().ok()?, 0)?;
    let on_target = git::run(
        top,
        &["merge-base", "--is-ancestor", head, target_ref],
        timeout,
    )
    .await
    .ok()?
    .ok;
    Some(HeadFacts {
        on_target,
        committed_at,
    })
}

#[cfg(test)]
mod tests;
