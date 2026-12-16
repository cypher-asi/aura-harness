//! A manual stash of named tracked files. A pathspec alone is not enough:
//! Git records the whole index in the stash, even for a path-scoped push.

use super::{git, observe, Repo};
use std::collections::HashSet;
use std::path::Path;

const LABEL: &str = "aura-local-stash-";
mod snapshot;
pub(super) use snapshot::check_private_command;
const MAX_PATHS: usize = 64;

/// A conservative literal path on all supported platforms; never a directory
/// shorthand, pathspec expression, drive prefix, option, or git metadata.
pub(super) fn valid_path(path: &str) -> bool {
    path.len() <= 4096
        && !path.starts_with('-')
        && !path.contains([':', '*', '?', '[', ']', '\\', '\u{fffd}'])
        && !path.chars().any(char::is_control)
        && path
            .split('/')
            .all(|c| !c.is_empty() && c != "." && c != ".." && !c.eq_ignore_ascii_case(".git"))
}

fn valid_label(label: &str) -> bool {
    label
        .strip_prefix(LABEL)
        .is_some_and(|id| uuid::Uuid::parse_str(id).is_ok())
}

fn valid_paths(paths: &[&str]) -> bool {
    (1..=MAX_PATHS).contains(&paths.len()) && paths.iter().all(|p| valid_path(p))
}

pub(super) fn check_cleanup(rest: &[&str]) -> Result<(), String> {
    match rest {
        ["--source", head, "--staged", "--worktree", "--", paths @ ..]
            if git::is_object_id(head) && valid_paths(paths) =>
        {
            Ok(())
        }
        _ => Err("expected a saved base and literal paths".into()),
    }
}

pub(super) fn check_command(rest: &[&str]) -> Result<(), String> {
    match rest {
        ["store", "-m", label, id] if valid_label(label) && git::is_object_id(id) => Ok(()),
        _ => Err("only storing an identified named-file stash is allowed".into()),
    }
}

async fn read(repo: &Repo, args: &[&str]) -> Result<String, String> {
    git::ok(&repo.top, args).await.map_err(|e| e.to_string())
}

async fn check_checkout(repo: &Repo, paths: &[String]) -> Result<(), String> {
    let lock = read(repo, &["rev-parse", "--git-path", "index.lock"]).await?;
    let lock = repo.top.join(lock);
    match tokio::fs::symlink_metadata(&lock).await {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(format!("cannot inspect {}: {e}", lock.display())),
        Ok(_) => {
            return Err(format!(
                "{} exists; leave it in place and retry after the Git operation finishes",
                lock.display()
            ))
        }
    }
    if let Some(op) = observe::operation_in_progress(&repo.top).await {
        return Err(format!("finish {op} before stashing"));
    }
    if !read(repo, &["ls-files", "--unmerged", "-z"])
        .await?
        .is_empty()
    {
        return Err("resolve unmerged index entries before stashing".into());
    }
    for path in paths {
        check_file(repo, path).await?;
    }
    Ok(())
}

async fn index_entry(repo: &Repo, path: &str) -> Result<(String, String), String> {
    let entry = read(repo, &["ls-files", "-v", "--stage", "-z", "--", path]).await?;
    let invalid = || format!("{path:?} is not one ordinary tracked file in the index");
    let (meta, name) = entry
        .strip_suffix('\0')
        .and_then(|e| e.split_once('\t'))
        .ok_or_else(invalid)?;
    // H (not h or S) excludes assume-unchanged and skip-worktree entries.
    let fields: Vec<_> = meta.split(' ').collect();
    match fields.as_slice() {
        ["H", mode @ ("100644" | "100755"), id, "0"] if name == path && git::is_object_id(id) => {
            Ok(((*mode).into(), (*id).into()))
        }
        _ => Err(invalid()),
    }
}

async fn check_file(repo: &Repo, path: &str) -> Result<(), String> {
    index_entry(repo, path).await?;
    let status = read(
        repo,
        &[
            "status",
            "--porcelain",
            "--no-renames",
            "--untracked-files=no",
            "-z",
            "--",
            path,
        ],
    )
    .await?;
    let ordinary_change = status
        .get(..2)
        .is_some_and(|xy| xy.bytes().all(|b| matches!(b, b' ' | b'A' | b'M' | b'D')));
    if status.starts_with(" A")
        || !ordinary_change
        || status.get(2..) != Some(&format!(" {path}\0"))
    {
        return Err(format!("{path:?} has no stashable tracked change"));
    }
    // In particular, do not hand stash a tracked file replaced by a directory.
    for parent in Path::new(path).ancestors().skip(1) {
        match tokio::fs::symlink_metadata(repo.top.join(parent)).await {
            Ok(m) if m.is_dir() => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            _ => return Err(format!("{path:?} crosses a non-directory or symlink")),
        }
    }
    let full = repo.top.join(path);
    match tokio::fs::symlink_metadata(&full).await {
        Ok(m) if m.is_file() => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        _ => Err(format!("{path:?} is not an ordinary file")),
    }
}

/// Background sync follows the main worktree, but the selected files belong
/// to the caller’s channel worktree. Refuse a stale worker assignment.
pub(crate) async fn channel_stash(
    worker: &Repo,
    folder: &Path,
    paths: &[String],
) -> Result<String, String> {
    let channel = aura_exec_merge_queue::RepoPaths::of(folder)
        .await
        .map_err(|e| e.to_string())?;
    if !observe::same_folder(&worker.top, &channel.top).await {
        return Err("channel checkout changed; retry after the worker refreshes".into());
    }
    let root = git::ok(folder, &["rev-parse", "--show-toplevel"])
        .await
        .map_err(|e| e.to_string())?;
    stash(
        &Repo {
            top: root.into(),
            target: worker.target.clone(),
        },
        paths,
    )
    .await
}

/// Serialize Aura checkout writers; never pop or drop on any outcome.
pub(crate) async fn stash(repo: &Repo, paths: &[String]) -> Result<String, String> {
    if !(1..=MAX_PATHS).contains(&paths.len())
        || !paths.iter().all(|p| valid_path(p))
        || paths.iter().collect::<HashSet<_>>().len() != paths.len()
    {
        return Err(format!(
            "select 1 to {MAX_PATHS} distinct literal repo-relative file paths"
        ));
    }
    let _guard = aura_exec_merge_queue::repo::CheckoutLock::acquire(&repo.top)
        .await
        .map_err(|e| e.to_string())?;
    check_checkout(repo, paths).await?;
    let label = format!("{LABEL}{}", uuid::Uuid::new_v4());
    snapshot::save(repo, paths, &label).await
}
