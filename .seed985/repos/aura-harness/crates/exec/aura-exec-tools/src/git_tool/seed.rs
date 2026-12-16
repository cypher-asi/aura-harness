//! Leaving out of a commit the hub's uncommitted work a cloud machine was
//! seeded with.
//!
//! Machines placed before the hub stopped seeding started with the hub's
//! uncommitted changes unpacked in their workspace, and the hub recorded
//! that starting point as a commit at [`BASE_REF`] whose parent (the
//! seed's base) is the branch's commit then. Those changes are the diff
//! of the seed's base against [`BASE_REF`]. A commit (and so
//! `git_commit_push` and `git_ship`) stages every change, which would push
//! that unfinished work.
//!
//! # What counts
//!
//! Only what this commit would add on top of `HEAD`. After staging, a
//! seeded file the index holds as `HEAD` does isn't in the commit and is
//! left alone, whatever the seed said: a workspace that stashed the seed,
//! or moved to a newer main, carries main's version of it, not the hub's.
//! A seeded file the commit would change is:
//!
//! - unstaged (`reset -q HEAD -- <file>`) when it is exactly as seeded:
//!   the agent left the hub's change as it found it, which stays in the
//!   worktree, out of the commit;
//! - committed when history changed it since the seed's base: the hub's
//!   baseline for it is gone, so the change is the agent's;
//! - committed when the index is nearer the seed's base than the seeded
//!   version: the seed was taken out (stashed, undone) and what is left
//!   is the agent's own edit;
//! - else refused ([`GitToolError::SeededHubChanges`]): the hub's change
//!   is still in it, mixed with the agent's, and nothing is committed.
//!
//! # Retiring the seed
//!
//! Once `HEAD` no longer descends from the seed's base, or history has
//! changed every seeded file since, the seed can't be in a commit any
//! more: [`BASE_REF`] is deleted (`update-ref -d`) and later commits skip
//! all of this. A workspace without [`BASE_REF`] (a local agent, a
//! machine placed since) has nothing seeded, and is left alone.

use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

use tracing::info;

use super::executor::{run_git_expect_ok, spawn_git};
use super::GitToolError;

/// Where a cloud machine's starting point is recorded.
pub(crate) const BASE_REF: &str = "refs/aura/base";

/// The seed's base: the branch's commit when the machine was seeded.
const SEED_BASE: &str = "refs/aura/base^";

/// Unstage the hub's seeded changes the agent didn't touch, or fail when
/// the commit would carry them mixed with its own. Call after staging.
pub(crate) async fn unstage_hub_seed(
    workspace: &Path,
    timeout: Duration,
) -> Result<(), GitToolError> {
    let Some(seeded) = seeded_files(workspace, timeout).await? else {
        return Ok(());
    };
    // A seed of nothing (the hub had no uncommitted work) guards nothing.
    if seeded.is_empty() {
        return retire_seed(workspace, timeout).await;
    }
    if retire_if_moved_off(workspace, &seeded, timeout).await? {
        return Ok(());
    }
    let paths: Vec<&str> = seeded.iter().map(String::as_str).collect();
    // Only what this commit adds on top of HEAD counts.
    let in_commit = staged(workspace, &[], &paths, timeout).await?;
    if in_commit.is_empty() {
        return Ok(());
    }
    let in_commit: Vec<&str> = in_commit.iter().map(String::as_str).collect();
    let verdict = judge(workspace, &in_commit, timeout).await?;
    if !verdict.mixed.is_empty() {
        return Err(GitToolError::SeededHubChanges {
            files: verdict.mixed,
        });
    }
    if !verdict.untouched.is_empty() {
        let untouched: Vec<&str> = verdict.untouched.iter().map(String::as_str).collect();
        reset_paths(workspace, &untouched, timeout).await?;
        info!(
            files = untouched.len(),
            "left the hub's seeded changes out of the commit"
        );
    }
    Ok(())
}

/// The seeded files this commit would change, sorted by what to do.
#[derive(Debug, Default)]
struct Verdict {
    /// Exactly as seeded: unstaged
    untouched: Vec<String>,
    /// The hub's change still in them with the agent's: refused
    mixed: Vec<String>,
}

/// Sort `files`, seeded files the commit would change, into those left
/// as seeded, those mixing the hub's change with the agent's, and (not
/// kept) those that are the agent's own.
async fn judge(
    workspace: &Path,
    files: &[&str],
    timeout: Duration,
) -> Result<Verdict, GitToolError> {
    let moved = changed_between(workspace, (SEED_BASE, "HEAD"), files, timeout).await?;
    let differs_from_seed = staged(workspace, &[BASE_REF], files, timeout).await?;
    let from_seed = numstat(workspace, BASE_REF, files, timeout).await?;
    let from_base = numstat(workspace, SEED_BASE, files, timeout).await?;
    let mut verdict = Verdict::default();
    for file in files {
        let file = (*file).to_string();
        if !differs_from_seed.contains(&file) {
            verdict.untouched.push(file);
        } else if moved.contains(&file) {
            // History changed it since: the hub's baseline for it is gone.
        } else if seed_still_in(from_seed.get(&file), from_base.get(&file)) {
            verdict.mixed.push(file);
        }
    }
    Ok(verdict)
}

/// Whether a seeded file the index holds `from_seed` lines away from its
/// seeded version and `from_base` lines away from the seed's base still
/// carries the hub's change: it is no nearer the base than the seed. A
/// distance not counted (a binary file) counts as carrying it.
fn seed_still_in(from_seed: Option<&Option<u64>>, from_base: Option<&Option<u64>>) -> bool {
    match (from_seed.copied().flatten(), from_base.copied().flatten()) {
        (Some(seed), Some(base)) => seed <= base,
        // Not listed against the base: the index is the base, seed taken out.
        (Some(_), None) if from_base.is_none() => false,
        _ => true,
    }
}

/// Delete [`BASE_REF`] when the seed can't be in a commit any more: `HEAD`
/// doesn't descend from its base, or history changed every one of
/// `seeded` since. Returns whether it was retired.
async fn retire_if_moved_off(
    workspace: &Path,
    seeded: &[String],
    timeout: Duration,
) -> Result<bool, GitToolError> {
    let descends = spawn_git(
        workspace,
        "merge-base",
        &["--is-ancestor", SEED_BASE, "HEAD"],
        timeout,
        "merge-base seed",
    )
    .await?
    .status
    .success();
    let moved_off = if descends {
        let paths: Vec<&str> = seeded.iter().map(String::as_str).collect();
        let moved = changed_between(workspace, (SEED_BASE, "HEAD"), &paths, timeout).await?;
        moved.len() == seeded.len()
    } else {
        true
    };
    if moved_off {
        retire_seed(workspace, timeout).await?;
    }
    Ok(moved_off)
}

/// Delete [`BASE_REF`]: nothing of the seed can be in a commit any more.
async fn retire_seed(workspace: &Path, timeout: Duration) -> Result<(), GitToolError> {
    run_git_expect_ok(
        workspace,
        "update-ref",
        &["-d", BASE_REF],
        timeout,
        "retire seed",
    )
    .await?;
    info!("nothing of the hub's seed can be committed any more; retired {BASE_REF}");
    Ok(())
}

/// Take `paths` out of the index as `HEAD` has them, keeping the worktree.
async fn reset_paths(
    workspace: &Path,
    paths: &[&str],
    timeout: Duration,
) -> Result<(), GitToolError> {
    let args = [&["-q", "HEAD", "--"][..], paths].concat();
    // `reset` may exit 1 when the files stay changed in the worktree,
    // which is the point; whether they left the index is what counts.
    let reset = spawn_git(workspace, "reset", &args, timeout, "reset seeded").await?;
    if staged(workspace, &[], paths, timeout).await?.is_empty() {
        return Ok(());
    }
    Err(GitToolError::NonZeroExit {
        op: "reset seeded",
        exit_code: reset.status.code().unwrap_or(-1),
        stderr: String::from_utf8_lossy(&reset.stderr).trim().to_string(),
    })
}

/// Which of `paths` the index holds differently from `against` (a
/// commit, else `HEAD`).
async fn staged(
    workspace: &Path,
    against: &[&str],
    paths: &[&str],
    timeout: Duration,
) -> Result<Vec<String>, GitToolError> {
    let args = [
        &["--cached", "--name-only", "--no-renames"][..],
        against,
        &["--"],
        paths,
    ]
    .concat();
    let out = run_git_expect_ok(workspace, "diff", &args, timeout, "diff --cached").await?;
    Ok(lines(&out.stdout))
}

/// Which of `paths` differ between the commits `from` and `to`.
async fn changed_between(
    workspace: &Path,
    (from, to): (&str, &str),
    paths: &[&str],
    timeout: Duration,
) -> Result<Vec<String>, GitToolError> {
    let args = [&["--name-only", "--no-renames", from, to, "--"][..], paths].concat();
    let out = run_git_expect_ok(workspace, "diff", &args, timeout, "diff history").await?;
    Ok(lines(&out.stdout))
}

/// How many lines the index differs from `against` in each of `paths`
/// that differs: `None` for a binary file. A file not listed is the same.
async fn numstat(
    workspace: &Path,
    against: &str,
    paths: &[&str],
    timeout: Duration,
) -> Result<HashMap<String, Option<u64>>, GitToolError> {
    let args = [
        &["--cached", "--numstat", "--no-renames", against, "--"][..],
        paths,
    ]
    .concat();
    let out = run_git_expect_ok(workspace, "diff", &args, timeout, "diff --numstat").await?;
    Ok(String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|line| {
            let mut parts = line.splitn(3, '\t');
            let added = parts.next()?.parse::<u64>().ok();
            let removed = parts.next()?.parse::<u64>().ok();
            let file = parts.next()?.trim().to_string();
            Some((file, added.zip(removed).map(|(a, r)| a + r)))
        })
        .collect())
}

/// The files the hub seeded the machine with: those its starting point
/// changed against the branch's commit then. None without a starting
/// point.
async fn seeded_files(
    workspace: &Path,
    timeout: Duration,
) -> Result<Option<Vec<String>>, GitToolError> {
    let base = spawn_git(
        workspace,
        "rev-parse",
        &["-q", "--verify", BASE_REF],
        timeout,
        "rev-parse base",
    )
    .await?;
    if !base.status.success() {
        return Ok(None);
    }
    let out = spawn_git(
        workspace,
        "diff",
        &["--name-only", "--no-renames", SEED_BASE, BASE_REF],
        timeout,
        "diff seeded",
    )
    .await?;
    // A starting point without a parent was never seeded.
    if !out.status.success() {
        return Ok(Some(Vec::new()));
    }
    Ok(Some(lines(&out.stdout)))
}

fn lines(bytes: &[u8]) -> Vec<String> {
    String::from_utf8_lossy(bytes)
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect()
}
