//! Deleting member branches that hold no work of their own.
//!
//! Each local channel member gets a branch `aura/<definition>-<hex8>`
//! (`isolation::member::member_branch`). Members work on task branches,
//! so a member branch usually never moves; archiving a member removes its
//! worktree but not its branch, and test runs whose temp folders were
//! inside a repo made hundreds of them. [`sweep`] deletes those branches
//! when that loses nothing.
//!
//! ## Invariants
//!
//! - Only member branches are candidates: `aura/<slug>-<8 hex digits>`.
//!   Task branches end in an agent code (`aura/fix-login-rus220`).
//! - A candidate is kept when a live member owns it (the hub's `keep`),
//!   when a worktree has it checked out, or when `origin` has it.
//! - A candidate is deleted only when every commit on it is on a ref that
//!   stays: every ref but the candidates. A commit only candidates hold
//!   keeps all of them.
//! - Each deleted branch is logged with its tip, so `git branch <name>
//!   <sha>` makes it again.

use super::git::{self, GitError};
use super::observe::{self, REMOTE};
use std::collections::{BTreeMap, HashSet};
use std::path::Path;
use tracing::info;

/// Most branches one `branch -D` deletes.
const BATCH: usize = 50;

/// Whether `name` is a member branch: `aura/<slug>-<8 lower-case hex>`,
/// the slug lower-case letters, digits and `-`.
#[must_use]
pub(crate) fn is_member_branch(name: &str) -> bool {
    let Some(rest) = name.strip_prefix("aura/") else {
        return false;
    };
    let Some((slug, short)) = rest.rsplit_once('-') else {
        return false;
    };
    let slug_fine = !slug.is_empty()
        && !slug.starts_with('-')
        && slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    let short_fine = short.len() == 8
        && short
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    slug_fine && short_fine
}

/// What a sweep did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Swept {
    /// The branches deleted, with the tip each had
    pub(crate) deleted: Vec<(String, String)>,
    /// Candidates kept because they hold commits no other ref has
    pub(crate) holding_work: Vec<String>,
}

/// One ref, as `for-each-ref` lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Ref {
    pub(crate) sha: String,
    pub(crate) name: String,
}

/// The refs `for-each-ref --format='%(objectname) %(refname)'` printed.
pub(crate) fn parse_refs(text: &str) -> Vec<Ref> {
    text.lines()
        .filter_map(|line| line.split_once(' '))
        .map(|(sha, name)| Ref {
            sha: sha.to_string(),
            name: name.to_string(),
        })
        .collect()
}

/// The local member branches of `refs` that may go: not in `keep`, not
/// in `checked_out`, and not on `origin`. Returns full ref names.
pub(crate) fn candidates(
    refs: &[Ref],
    keep: &HashSet<String>,
    checked_out: &HashSet<String>,
) -> Vec<Ref> {
    let on_origin: HashSet<&str> = refs
        .iter()
        .filter_map(|r| r.name.strip_prefix(&format!("refs/remotes/{REMOTE}/")))
        .collect();
    refs.iter()
        .filter(|r| {
            r.name.strip_prefix("refs/heads/").is_some_and(|name| {
                is_member_branch(name)
                    && !keep.contains(name)
                    && !checked_out.contains(name)
                    && !on_origin.contains(name)
            })
        })
        .cloned()
        .collect()
}

/// Delete the member branches of the repo at `top` that hold no work of
/// their own (see the module's invariants), `keep` being the branches of
/// live members. Stale worktree registrations are pruned first, so a
/// worktree whose folder is gone holds no branch.
///
/// # Errors
/// Git failed to read the refs or worktrees.
pub(crate) async fn sweep(top: &Path, keep: &HashSet<String>) -> Result<Swept, GitError> {
    git::ok(top, &["worktree", "prune"]).await?;
    let checked_out: HashSet<String> = observe::worktrees(top)
        .await?
        .into_iter()
        .filter_map(|tree| tree.branch)
        .collect();
    let refs =
        parse_refs(&git::ok(top, &["for-each-ref", "--format=%(objectname) %(refname)"]).await?);
    let found = candidates(&refs, keep, &checked_out);
    if found.is_empty() {
        return Ok(Swept::default());
    }
    let (doomed, holding_work) = split_by_work(top, &refs, &found).await?;
    let deleted = delete(top, &doomed).await?;
    Ok(Swept {
        deleted,
        holding_work,
    })
}

/// The candidates `found` whose every commit a ref of `refs` that stays
/// holds, and the names of the rest.
async fn split_by_work<'a>(
    top: &Path,
    refs: &[Ref],
    found: &'a [Ref],
) -> Result<(Vec<&'a Ref>, Vec<String>), GitError> {
    let names: HashSet<&str> = found.iter().map(|r| r.name.as_str()).collect();
    let mut keepers: Vec<&str> = refs
        .iter()
        .filter(|r| !names.contains(r.name.as_str()))
        .map(|r| r.sha.as_str())
        .collect();
    keepers.sort_unstable();
    keepers.dedup();
    let mut by_tip: BTreeMap<&str, Vec<&Ref>> = BTreeMap::new();
    for r in found {
        by_tip.entry(r.sha.as_str()).or_default().push(r);
    }
    let mut doomed = Vec::new();
    let mut holding_work = Vec::new();
    for (tip, branches) in by_tip {
        let mut args = vec!["rev-list", "--max-count=1", tip, "--not"];
        args.extend(keepers.iter().copied());
        if git::ok(top, &args).await?.trim().is_empty() {
            doomed.extend(branches);
        } else {
            holding_work.extend(branches.iter().map(|r| short_name(&r.name)));
        }
    }
    Ok((doomed, holding_work))
}

/// Delete the branches `doomed` and return those that went, with their
/// tips, each logged.
async fn delete(top: &Path, doomed: &[&Ref]) -> Result<Vec<(String, String)>, GitError> {
    for batch in doomed.chunks(BATCH) {
        let mut args = vec!["branch", "-D", "--"];
        args.extend(
            batch
                .iter()
                .map(|r| r.name.trim_start_matches("refs/heads/")),
        );
        // A branch checked out since is refused by git and stays; what
        // went is read back below.
        git::run(top, &args).await?;
    }
    let left: HashSet<String> = parse_refs(
        &git::ok(
            top,
            &[
                "for-each-ref",
                "--format=%(objectname) %(refname)",
                "refs/heads/aura/",
            ],
        )
        .await?,
    )
    .into_iter()
    .map(|r| r.name)
    .collect();
    let mut deleted = Vec::new();
    for r in doomed.iter().filter(|r| !left.contains(&r.name)) {
        let name = short_name(&r.name);
        info!(top = %top.display(), branch = %name, sha = %r.sha, "Deleted a member branch that held no work of its own");
        deleted.push((name, r.sha.clone()));
    }
    Ok(deleted)
}

fn short_name(reference: &str) -> String {
    reference.trim_start_matches("refs/heads/").to_string()
}
