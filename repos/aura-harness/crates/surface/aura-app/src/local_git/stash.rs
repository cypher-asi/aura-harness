//! A manual stash of named tracked files. A pathspec alone is not enough:
//! Git records the whole index in the stash, even for a path-scoped push.

use super::{git, observe, Repo};
use std::collections::HashSet;
use std::path::Path;

const LABEL: &str = "aura-local-stash-";
const LIST_FORMAT: &str = "--format=%H%x00%gs";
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

/// The runner never accepts a general stash command, even from internal callers.
pub(super) fn check_command(rest: &[&str]) -> Result<(), String> {
    match rest {
        ["list", LIST_FORMAT] => Ok(()),
        ["push", "-m", label, "--", paths @ ..]
            if label
                .strip_prefix(LABEL)
                .is_some_and(|id| uuid::Uuid::parse_str(id).is_ok())
                && (1..=MAX_PATHS).contains(&paths.len())
                && paths.iter().all(|p| valid_path(p)) =>
        {
            Ok(())
        }
        _ => Err("only an explicitly named, literal file stash runs".into()),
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
    let staged = read(
        repo,
        &[
            "diff",
            "--cached",
            "--name-only",
            "--no-renames",
            "--ignore-submodules=none",
            "-z",
        ],
    )
    .await?;
    if staged
        .split_terminator('\0')
        .any(|p| !paths.iter().any(|selected| selected == p))
    {
        return Err("unrelated staged changes would be included; leaving the index alone".into());
    }
    for path in paths {
        check_file(repo, path).await?;
    }
    Ok(())
}

async fn check_file(repo: &Repo, path: &str) -> Result<(), String> {
    let entry = read(repo, &["ls-files", "--stage", "-z", "--", path]).await?;
    let regular = entry
        .strip_suffix('\0')
        .and_then(|e| e.split_once('\t'))
        .is_some_and(|(meta, name)| {
            name == path
                && meta.ends_with(" 0")
                && (meta.starts_with("100644 ") || meta.starts_with("100755 "))
        });
    if !regular {
        return Err(format!(
            "{path:?} is not one ordinary tracked file in the index"
        ));
    }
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
    if !ordinary_change || status.get(2..) != Some(&format!(" {path}\0")) {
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

/// Serialize preflight and push; use a unique reflog message instead of
/// guessing that the newest stash is ours. Never pop or drop on any outcome.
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
    let mut args = vec!["stash", "push", "-m", &label, "--"];
    args.extend(paths.iter().map(String::as_str));
    let pushed = read(repo, &args).await;
    let find = format!("inspect `git stash list` for {label} before retrying");
    let list = read(repo, &["stash", "list", LIST_FORMAT])
        .await
        .map_err(|e| format!("{e}; {find}"))?;
    let id = list
        .lines()
        .filter_map(|line| line.split_once('\0'))
        .find_map(|(id, msg)| {
            (git::is_object_id(id) && msg.rsplit_once(": ").is_some_and(|(_, note)| note == label))
                .then_some(id)
        });
    let Some(id) = id else {
        return Err(format!(
            "{}; {find}",
            pushed
                .err()
                .unwrap_or_else(|| "no new stash identified".into())
        ));
    };
    let recovery = format!("Stash {id}. To restore the saved files and staging, run `git stash apply --index {id}` in the original checkout. Apply keeps the stash; check git status before and after.");
    match pushed {
        Ok(_) => Ok(recovery),
        Err(why) => Err(format!(
            "{why}; inspect the checkout before restoring. {recovery}"
        )),
    }
}
