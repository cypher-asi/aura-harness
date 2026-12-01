//! Learning of an entry's conflict with the target early: when it is
//! queued and each time the target moves, not only at its turn.
//!
//! [`probe`] is a dry run of the merge the queue will make: `git
//! merge-tree --write-tree` of the target and the entry's head. It needs
//! no worktree and writes nothing a checkout sees (only loose objects and,
//! for a remote entry, private refs it deletes again), so it runs beside
//! the processor. Conflicts only in generated files and the target's
//! union files ([`crate::resolve`]) don't count: the queue resolves those
//! itself.
//!
//! The probe is a warning, never a verdict: the entry stays queued, and
//! the real merge at its turn decides. Its agent can fix the conflict
//! meanwhile instead of learning of it only when its turn comes.

use crate::entry::MergeEntry;
use crate::error::QueueError;
use crate::git;
use crate::integrate::RepoPaths;
use crate::resolve;
use crate::union_files::UnionFiles;

/// What a probe found: the files that would conflict, against which
/// commit of the target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conflict {
    /// The target's tip the probe merged with
    pub target_tip: String,
    /// The files that would conflict, generated ones left out
    pub files: Vec<String>,
}

/// Dry-run merging `entry`'s head into `target`: `None` when it would
/// merge cleanly, or conflict only in generated files.
///
/// # Errors
/// The branch or the target can't be fetched, or git fails otherwise.
pub async fn probe(
    repo: &RepoPaths,
    target: &str,
    entry: &MergeEntry,
    timeout: std::time::Duration,
) -> Result<Option<Conflict>, QueueError> {
    let top = &repo.top;
    let Some(remote) = entry.remote.as_deref() else {
        return merge_tree(top, &format!("refs/heads/{target}"), &entry.head, timeout).await;
    };
    let refs = format!("refs/aura-queue/probe/{}", entry.id);
    let (target_ref, head_ref) = (format!("{refs}/target"), format!("{refs}/head"));
    let (target_spec, head_spec) = (
        format!("+refs/heads/{target}:{target_ref}"),
        format!("+refs/heads/{}:{head_ref}", entry.branch),
    );
    let args = [
        &git::FETCH_ARGS[..],
        &["--no-write-fetch-head", remote, &target_spec, &head_spec],
    ]
    .concat();
    let found = match git::ok(top, &args, timeout).await {
        Ok(_) => merge_tree(top, &target_ref, &entry.head, timeout).await,
        Err(error) => Err(error),
    };
    for reference in [&target_ref, &head_ref] {
        // A ref left behind is overwritten by the next probe of the entry.
        let _ = git::run(top, &["update-ref", "-d", reference], timeout).await;
    }
    found
}

async fn merge_tree(
    dir: &std::path::Path,
    target: &str,
    head: &str,
    timeout: std::time::Duration,
) -> Result<Option<Conflict>, QueueError> {
    let tip = git::ok(dir, &["rev-parse", target], timeout).await?;
    let merged = git::run(
        dir,
        &[
            "merge-tree",
            "--write-tree",
            "--name-only",
            "--no-messages",
            &tip,
            head,
        ],
        timeout,
    )
    .await?;
    if merged.ok {
        return Ok(None);
    }
    let conflicted = conflicted_files(&merged.stdout);
    if conflicted.is_empty() {
        // Exit 1 with no file listed: git failed, not a conflict.
        return Err(QueueError::Git {
            command: "merge-tree".to_string(),
            reason: merged.stderr,
        });
    }
    let union = UnionFiles::at(dir, &tip, timeout).await?;
    let (real, _generated) = resolve::split(&conflicted, &union);
    Ok((!real.is_empty()).then_some(Conflict {
        target_tip: tip,
        files: real,
    }))
}

/// The conflicted files `git merge-tree --write-tree --name-only` lists
/// after the tree id on its first line.
fn conflicted_files(stdout: &str) -> Vec<String> {
    let mut files: Vec<String> = stdout
        .lines()
        .skip(1)
        .map(str::trim)
        .take_while(|line| !line.is_empty())
        .map(str::to_string)
        .collect();
    files.dedup();
    files
}

#[cfg(test)]
mod tests {
    use super::conflicted_files;

    #[test]
    fn the_files_follow_the_tree_id() {
        let out = "5526c01e\nsrc/a.rs\nsrc/a.rs\nCHANGELOG.md\n\nmessages";
        assert_eq!(conflicted_files(out), ["src/a.rs", "CHANGELOG.md"]);
        assert!(conflicted_files("66ecbc79\n").is_empty());
    }
}
