//! Learning of an entry's conflict with the target early: when it is
//! queued and each time the target moves, not only at its turn.
//!
//! [`probe`] is a dry run of the merge the queue will make: `git
//! merge-tree --write-tree` of the target and the entry's head. It needs
//! no worktree and writes nothing a checkout sees (only loose objects and,
//! for a remote entry, private refs it deletes again), so it runs beside
//! the processor. Conflicts only in generated files, the target's union
//! files and Rust `use` lists ([`crate::resolve`]) don't count: the queue
//! resolves those itself.
//!
//! [`probe_ahead`] dry-runs the same merge against an entry queued ahead
//! instead of the target: the conflict the entry will meet once that one
//! lands, learned while it is still being checked.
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

/// Dry-run merging `entry`'s head with `ahead`'s, an entry queued or
/// running before it: what its merge will find if `ahead` lands first.
/// `None` when they merge cleanly, or conflict only where the queue
/// resolves it; the conflict's `target_tip` is `ahead`'s head.
///
/// # Errors
/// Either branch can't be fetched, or git fails otherwise.
pub async fn probe_ahead(
    repo: &RepoPaths,
    ahead: &MergeEntry,
    entry: &MergeEntry,
    timeout: std::time::Duration,
) -> Result<Option<Conflict>, QueueError> {
    let top = &repo.top;
    let refs = format!("refs/aura-queue/probe/{}/ahead", entry.id);
    let mut fetched = Vec::new();
    let mut ready = Ok(());
    for (side, queued) in [ahead, entry].into_iter().enumerate() {
        let Some(remote) = queued.remote.as_deref() else {
            continue;
        };
        let local = format!("{refs}/{side}");
        let spec = format!("+refs/heads/{}:{local}", queued.branch);
        let args = [
            &git::FETCH_ARGS[..],
            &["--no-write-fetch-head", remote, &spec],
        ]
        .concat();
        fetched.push(local);
        if let Err(error) = git::ok(top, &args, timeout).await {
            ready = Err(error);
            break;
        }
    }
    let found = match ready {
        Ok(()) => merge_tree(top, &ahead.head, &entry.head, timeout).await,
        Err(error) => Err(error),
    };
    for reference in &fetched {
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
    if real.is_empty() || uses_only(dir, &tip, head, &real, timeout).await {
        return Ok(None);
    }
    Ok(Some(Conflict {
        target_tip: tip,
        files: real,
    }))
}

/// Whether every one of `real` is a Rust file whose conflicts the queue
/// settles in its `use` lists ([`resolve::uses`]). False when git can't
/// say: the probe warns then.
async fn uses_only(
    dir: &std::path::Path,
    tip: &str,
    head: &str,
    real: &[String],
    timeout: std::time::Duration,
) -> bool {
    if !real.iter().all(|path| resolve::is_rust(path)) {
        return false;
    }
    let Ok(merged) = git::run(
        dir,
        &["merge-tree", "--write-tree", "--no-messages", tip, head],
        timeout,
    )
    .await
    else {
        return false;
    };
    let stages = stage_ids(&merged.stdout);
    let scratch = std::env::temp_dir();
    for path in real {
        let Some([base, Some(ours), Some(theirs)]) = stages.get(path.as_str()) else {
            return false;
        };
        let (Some(ours), Some(theirs)) = (
            blob(dir, ours, timeout).await,
            blob(dir, theirs, timeout).await,
        ) else {
            return false;
        };
        let base = match base {
            Some(id) => match blob(dir, id, timeout).await {
                Some(text) => text,
                None => return false,
            },
            None => String::new(),
        };
        let sides = [base.as_str(), ours.as_str(), theirs.as_str()];
        if !matches!(
            resolve::uses::merge(&scratch, sides, timeout).await,
            Ok(Some(_))
        ) {
            return false;
        }
    }
    true
}

/// Each conflicted file's base, ours and theirs blob ids, from `git
/// merge-tree --write-tree` without `--name-only`: lines of `<mode>
/// <id> <stage>\t<path>` after the tree id.
fn stage_ids(stdout: &str) -> std::collections::HashMap<&str, [Option<&str>; 3]> {
    let mut stages: std::collections::HashMap<&str, [Option<&str>; 3]> = Default::default();
    for line in stdout.lines().skip(1).take_while(|line| !line.is_empty()) {
        let Some((info, path)) = line.split_once('\t') else {
            continue;
        };
        let mut fields = info.split(' ').skip(1);
        let (Some(id), Some(stage)) = (fields.next(), fields.next()) else {
            continue;
        };
        let slot = match stage {
            "1" => 0,
            "2" => 1,
            "3" => 2,
            _ => continue,
        };
        stages.entry(path).or_default()[slot] = Some(id);
    }
    stages
}

/// Blob `id`'s text, its trailing newline restored; `None` when git
/// can't show it.
async fn blob(dir: &std::path::Path, id: &str, timeout: std::time::Duration) -> Option<String> {
    let shown = git::run(dir, &["show", id], timeout).await.ok()?;
    shown.ok.then(|| format!("{}\n", shown.stdout))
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
