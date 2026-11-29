//! Files a branch added under a folder the target moved as a whole.
//!
//! Git's directory-rename detection (`merge.directoryRenames`, see
//! [`crate::MERGE_ACROSS_MOVES`]) carries a file added in a renamed folder
//! to the folder's new place, but not when the folder moved from the top of
//! the repo into a subfolder: `crates/` becoming
//! `repos/aura-harness/crates/` is, to git, the repo's root renamed to
//! `repos/aura-harness/`, and git never renames the root. So after the
//! `repos/` move a branch's new `crates/x/src/new.rs` landed at the old,
//! now orphaned, path (`runner/link/pause.rs` did, #277).
//!
//! [`follow_moved_roots`] fixes that after a merge: it finds every top-level
//! folder that one side moved, whole, under a new prefix (every file the
//! base had under it now sits at `<prefix><same path>`, and nothing is
//! left at the old place), and moves the files the merge left under the
//! old folder to the same place under the prefix. A file whose new place
//! is taken is left alone, for the build to report.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use crate::error::QueueError;
use crate::git;

/// After the merge commit `HEAD` in `dir` (`HEAD^1` one side, `HEAD^2`
/// the other), carry the files it left under a top-level folder either
/// side moved whole into that folder's new place, and fold the moves into
/// the merge commit, noting so in `how` (the queue's account of how it
/// merged). Returns how many files moved; `HEAD` is unchanged when none
/// did, or when `HEAD` is no merge.
pub async fn after_merge(
    dir: &Path,
    timeout: Duration,
    how: &mut String,
) -> Result<usize, QueueError> {
    let base = git::run(dir, &["merge-base", "HEAD^1", "HEAD^2"], timeout).await?;
    if !base.ok {
        return Ok(0);
    }
    let base = base.stdout.trim().to_string();
    let mut moved = 0;
    for side in ["HEAD^1", "HEAD^2"] {
        moved += follow_moved_roots(dir, (&base, side), timeout).await?.len();
    }
    if moved > 0 {
        git::ok(
            dir,
            &["commit", "--amend", "--no-edit", "--no-verify"],
            timeout,
        )
        .await?;
        how.push_str(&format!(
            "; moved {moved} file(s) into folders the other side moved"
        ));
    }
    Ok(moved)
}

/// Move the files a merge in `dir` left under a top-level folder that
/// `moved_side` moved, whole, since `base`, to where that side put the
/// folder. Returns each move made, `(from, to)`, in path order; nothing is
/// staged when the list is empty.
pub async fn follow_moved_roots(
    dir: &Path,
    (base, moved_side): (&str, &str),
    timeout: Duration,
) -> Result<Vec<(String, String)>, QueueError> {
    let renamed = git::run(
        dir,
        &[
            "diff",
            "--name-status",
            "-M",
            "--diff-filter=RD",
            base,
            moved_side,
        ],
        timeout,
    )
    .await?;
    let moved = moved_whole(dir, moved_roots(&renamed.stdout), moved_side, timeout).await?;
    if moved.is_empty() {
        return Ok(Vec::new());
    }
    let moves = carry(dir, &moved, timeout).await?;
    for top in moved.keys() {
        remove_empty_dirs(&dir.join(top)).await;
    }
    Ok(moves)
}

/// Remove `dir` and the folders under it that hold no file any more, as
/// `git mv` leaves them; a folder still holding a file stays, with it.
async fn remove_empty_dirs(dir: &Path) {
    let Ok(mut listed) = tokio::fs::read_dir(dir).await else {
        return;
    };
    while let Ok(Some(entry)) = listed.next_entry().await {
        if entry.file_type().await.is_ok_and(|kind| kind.is_dir()) {
            Box::pin(remove_empty_dirs(&entry.path())).await;
        }
    }
    // Fails, harmlessly, on a folder that isn't empty.
    let _ = tokio::fs::remove_dir(dir).await;
}

/// The folders of `maybe` that `side` left nothing of: a folder one of
/// whose files was renamed away, the rest kept, is no move.
async fn moved_whole(
    dir: &Path,
    mut maybe: BTreeMap<String, String>,
    side: &str,
    timeout: Duration,
) -> Result<BTreeMap<String, String>, QueueError> {
    let mut kept = Vec::new();
    for top in maybe.keys() {
        let args = ["ls-tree", "--name-only", side, "--", top.as_str()];
        if !git::ok(dir, &args, timeout).await?.trim().is_empty() {
            kept.push(top.clone());
        }
    }
    for top in kept {
        maybe.remove(&top);
    }
    Ok(maybe)
}

/// `git mv` every tracked file under one of `moved` to its new place,
/// skipping one whose new place is taken. Returns each move made.
async fn carry(
    dir: &Path,
    moved: &BTreeMap<String, String>,
    timeout: Duration,
) -> Result<Vec<(String, String)>, QueueError> {
    let listed = git::ok(dir, &["ls-files"], timeout).await?;
    let mut moves = Vec::new();
    for path in listed.lines() {
        let Some(to) = new_place(path, moved) else {
            continue;
        };
        let dest = dir.join(&to);
        if dest.exists() {
            continue;
        }
        // `git mv` wants the folder there; a new folder isn't, yet.
        if let Some(parent) = dest.parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(|e| QueueError::io(parent, e))?;
        }
        git::ok(dir, &["mv", path, &to], timeout).await?;
        moves.push((path.to_string(), to));
    }
    Ok(moves)
}

/// Where `path` goes when its top-level folder is one of `moved`: the
/// same path under the folder's prefix.
fn new_place(path: &str, moved: &BTreeMap<String, String>) -> Option<String> {
    let (top, _) = path.split_once('/')?;
    let prefix = moved.get(top)?;
    Some(format!("{prefix}{path}"))
}

/// The top-level folders a `diff --name-status -M --diff-filter=RD`
/// listing may have moved whole, each with the prefix it gained: every
/// file that left the folder was renamed to `<prefix><its path>`, one
/// prefix for all, and none was deleted. Whether anything stayed behind
/// the listing can't tell; [`follow_moved_roots`] checks.
fn moved_roots(listing: &str) -> BTreeMap<String, String> {
    // top folder -> the prefix each of its files gained, None once two
    // differ or a file was deleted rather than moved
    let mut seen: BTreeMap<String, Option<String>> = BTreeMap::new();
    for line in listing.lines() {
        let mut fields = line.split('\t');
        let (Some(status), Some(from)) = (fields.next(), fields.next()) else {
            continue;
        };
        let Some((top, _)) = from.split_once('/') else {
            continue;
        };
        let prefix = status
            .starts_with('R')
            .then(|| fields.next())
            .flatten()
            .and_then(|to| to.strip_suffix(from))
            .filter(|prefix| prefix.ends_with('/'))
            .map(str::to_string);
        let entry = seen
            .entry(top.to_string())
            .or_insert_with(|| prefix.clone());
        if *entry != prefix {
            *entry = None;
        }
    }
    seen.into_iter()
        .filter_map(|(top, prefix)| Some((top, prefix?)))
        .collect()
}

#[cfg(test)]
mod tests;
