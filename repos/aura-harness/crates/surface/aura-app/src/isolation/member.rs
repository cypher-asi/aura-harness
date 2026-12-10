//! A git worktree of its own for each local channel member, on a branch
//! of its own, so its ships never commit another member's work.
//!
//! A member that joins a local channel whose project folder is in a git
//! repository works in `<data dir>/worktrees/<agent hex>`, a worktree of
//! that repository on `aura/<definition>-<hex8>` started at what is
//! shipped, `origin`'s merge queue target, else the local target branch,
//! or at the repository's HEAD when it has neither
//! ([`provision_member_worktree`]). A project folder below the
//! repository's top maps to the same folder inside the worktree.
//!
//! A repository with no commit at all (an empty remote, a fresh `git
//! init`) still gives each member a worktree: its branch starts at the
//! start commit, one fixed empty root ([`start`]). A member left in the
//! user's folder could not commit, as git tools refuse the user's own
//! checkout, and members started as orphans would share no history; the
//! start commit gives every member, and the target the merge queue makes
//! from the first entry it lands, one shared root. Only objects and the
//! member's branch are written: the user's checkout stays on its unborn
//! branch, its index and files as they were. When the

//! member is archived its worktree is removed if it holds no uncommitted
//! work; its branch, with every commit, stays ([`remove_member_worktree`])
//! until the local git worker's sweep finds another ref holds all its
//! commits (`local_git::sweep`). Restoring it adds the worktree back on
//! its branch, made again at the start point when the sweep deleted it.
//!
//! ## Invariant: a member folder is a worktree or nothing
//!
//! A folder under `worktrees/` without a `.git` of its own is no checkout:
//! git run there walks up and finds whatever repository holds the data
//! dir, which is the user's own checkout when the app runs from it. So
//! [`provision_member_worktree`] repairs such a folder before handing it
//! out: an empty one is removed, one with files is moved aside to
//! `<hex>.stray-<unix secs>` (nothing is deleted), stale worktree
//! registrations are pruned, the worktree is added again on its branch,
//! and git must then find the worktree itself as its top, or it fails.
//!
//! ## Invariant: worktree paths are absolute
//!
//! Git runs at the repository's top, not where the app runs, so a
//! relative worktree path would be made under the top while the app looks
//! for it under its own working directory. Paths are made absolute
//! ([`absolute_in`]) before any git command runs and before a folder is
//! handed out to be stored. A member worktree an older build had git make
//! in the wrong folder (registered under the member's hex elsewhere, or
//! holding its branch) is moved to its own folder with `worktree move`,
//! uncommitted work and all; a branch checked out anywhere else (the
//! user's checkout) fails the repair and moves nothing.
//!
//! The git commands here are local only (`rev-parse`, `worktree add`,
//! `worktree list`, `worktree move`, `worktree prune`, `worktree remove`,
//! `status`, and `mktree` and `commit-tree` for the start commit) and
//! blocking: callers run them on a blocking thread or where
//! the registry's own synchronous writes run. This file is a declared §1
//! exception (docs/invariants.md).

use std::path::{Component, Path, PathBuf};
use std::process::Command;

use super::IsolationError;

mod start;

/// Where a member's worktree goes, under the app's data directory.
#[must_use]
pub(crate) fn member_worktree_path(data_dir: &Path, agent_hex: &str) -> PathBuf {
    data_dir.join("worktrees").join(agent_hex)
}

/// The member worktree `folder` is in: its first path part under
/// `data_dir`'s worktrees (`folder` itself when it is not under them).
#[must_use]
pub(crate) fn member_worktree_root(data_dir: &Path, folder: &Path) -> PathBuf {
    let base = data_dir.join("worktrees");
    folder
        .strip_prefix(&base)
        .ok()
        .and_then(|rest| rest.components().next())
        .map_or_else(|| folder.to_path_buf(), |first| base.join(first))
}

/// The branch a member works on: `aura/<definition>-<hex8>`.
#[must_use]
pub(crate) fn member_branch(definition: Option<&str>, agent_hex: &str) -> String {
    let slug: String = definition
        .unwrap_or("agent")
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let short = agent_hex.get(..8).unwrap_or(agent_hex);
    format!("aura/{}-{short}", slug.trim_matches('-'))
}

/// Whether `path` is under `data_dir`'s worktrees: a member worktree.
#[must_use]
pub(crate) fn is_member_worktree(data_dir: &Path, path: &Path) -> bool {
    path.starts_with(data_dir.join("worktrees"))
}

/// The checkouts `folders` (project folders) are in: for each, the
/// nearest folder at or above it holding a `.git`, canonical when it can
/// be. These are the user's own checkouts, which no channel agent
/// commits in (`aura_exec_tools::git_tool::CheckoutGuard`).
#[must_use]
pub(crate) fn shared_checkouts<'a>(folders: impl IntoIterator<Item = &'a Path>) -> Vec<PathBuf> {
    let mut tops: Vec<PathBuf> = folders
        .into_iter()
        .filter_map(|folder| folder.ancestors().find(|dir| dir.join(".git").exists()))
        .map(|top| top.canonicalize().unwrap_or_else(|_| top.to_path_buf()))
        .collect();
    tops.sort();
    tops.dedup();
    tops
}

/// The folder a new local channel member `agent_hex` (an instance of
/// `definition`) works in: its own worktree of the repository `shared`
/// is in. `Ok(None)` (it works in `shared`) when `shared` is in no
/// repository.
///
/// # Errors
/// The worktree can't be made; the caller decides whether the member
/// may share `shared` instead.
pub(crate) fn member_folder(
    data_dir: &Path,
    shared: Option<&Path>,
    definition: Option<&str>,
    agent_hex: &str,
) -> Result<Option<PathBuf>, IsolationError> {
    let Some(shared) = shared else {
        return Ok(None);
    };
    let worktree = member_worktree_path(data_dir, agent_hex);
    let branch = member_branch(definition, agent_hex);
    let folder = provision_member_worktree(shared, &worktree, &branch)?;
    if let Some(folder) = &folder {
        tracing::info!(agent = %agent_hex, %branch, folder = %folder.display(), "Channel member works in its own worktree");
    }
    Ok(folder)
}

/// Make `worktree` a worktree of the repository `folder` is in, on
/// `branch` (made when new at `origin`'s merge queue target, else the
/// local target, else the repository's HEAD, else, with no commit at
/// all, the start commit), and return the folder the member works in:
/// `folder`'s place inside it. A `worktree` folder without a `.git` of
/// its own is repaired first (see the module's invariant). `None` when
/// `folder` is in no repository: the member works in `folder` then.
///
/// # Errors
/// [`IsolationError::Git`] when git fails to add the worktree or write
/// the start commit, or the added worktree isn't a checkout of its own;
/// [`IsolationError::Io`] when a stray folder can't be moved aside.
pub(crate) fn provision_member_worktree(
    folder: &Path,
    worktree: &Path,
    branch: &str,
) -> Result<Option<PathBuf>, IsolationError> {
    let app_dir = std::env::current_dir()?;
    provision_member_worktree_from(&app_dir, folder, worktree, branch)
}

/// [`provision_member_worktree`] for an app running in `app_dir`:
/// relative `folder` and `worktree` are taken from there. Both are made
/// absolute before git runs, as git runs at the repository's top and
/// would put a relative `worktree` under it, where the app never looks.
///
/// # Errors
/// As [`provision_member_worktree`].
pub(crate) fn provision_member_worktree_from(
    app_dir: &Path,
    folder: &Path,
    worktree: &Path,
    branch: &str,
) -> Result<Option<PathBuf>, IsolationError> {
    let folder = absolute_in(app_dir, folder);
    let worktree = absolute_in(app_dir, worktree);
    let Some(top) = git_out(&folder, &["rev-parse", "--show-toplevel"]).map(PathBuf::from) else {
        return Ok(None);
    };
    let inside = folder
        .canonicalize()
        .ok()
        .zip(top.canonicalize().ok())
        .and_then(|(folder, top)| folder.strip_prefix(&top).ok().map(Path::to_path_buf))
        .unwrap_or_default();
    if !worktree.join(".git").exists() {
        add_worktree(&top, &worktree, branch)?;
    }
    let member_folder = worktree.join(inside);
    // A start point may lack the project's folder (the start commit's
    // empty tree lacks every folder); the member must still be handed
    // a folder that is there.
    std::fs::create_dir_all(&member_folder)?;
    Ok(Some(member_folder))
}

/// `path` taken from `base` when it is relative, without its `.` parts:
/// what a process running in `base` means by it.
#[must_use]
pub(crate) fn absolute_in(base: &Path, path: &Path) -> PathBuf {
    base.join(path)
        .components()
        .filter(|part| *part != Component::CurDir)
        .collect()
}

/// Add `worktree`, which has no `.git`, as a worktree of the repository
/// at `top` on `branch`, then check git sees it as a checkout of its own.
/// When the member's worktree is registered elsewhere (made by git in
/// the wrong folder), it is moved to `worktree` instead.
fn add_worktree(top: &Path, worktree: &Path, branch: &str) -> Result<(), IsolationError> {
    clear_stray(worktree)?;
    if let Some(parent) = worktree.parent() {
        std::fs::create_dir_all(parent)?;
    }
    // A worktree whose folder went (or was moved aside) stays registered,
    // its branch checked out there, until pruned; git then refuses to add
    // the path or the branch again.
    git_ok(top, &["worktree", "prune"])?;
    if let Some(misplaced) = misplaced_worktree(top, worktree, branch)? {
        return move_worktree(top, &misplaced, worktree);
    }
    let target = worktree.to_string_lossy().into_owned();
    let exists = git_out(
        top,
        &[
            "rev-parse",
            "--verify",
            "-q",
            &format!("refs/heads/{branch}"),
        ],
    )
    .is_some();
    // Only a new branch needs a start point; looking for one may write
    // the start commit.
    let start = if exists {
        None
    } else {
        Some(start::start_point(top)?)
    };
    let args: Vec<&str> = match &start {
        None => vec!["worktree", "add", "-q", &target, branch],
        Some(start) => vec![
            "worktree",
            "add",
            "-q",
            "--no-track",
            "-b",
            branch,
            &target,
            start,
        ],
    };
    git_ok(top, &args)?;
    check_own_top(worktree)
}

/// A worktree of the repository at `top`, registered at a path git can
/// still see, as `git worktree list --porcelain` tells it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Registered {
    path: PathBuf,
    /// `refs/heads/<name>` it has checked out, if any
    branch: Option<String>,
    /// The repository's main worktree (listed first), not a linked one
    is_main: bool,
}

/// The registered worktrees `porcelain` (`git worktree list
/// --porcelain`) lists, the main one first.
fn parse_worktree_list(porcelain: &str) -> Vec<Registered> {
    let mut found: Vec<Registered> = Vec::new();
    for line in porcelain.lines() {
        if let Some(path) = line.strip_prefix("worktree ") {
            found.push(Registered {
                path: PathBuf::from(path),
                branch: None,
                is_main: found.is_empty(),
            });
        } else if let (Some(branch), Some(last)) = (line.strip_prefix("branch "), found.last_mut())
        {
            last.branch = Some(branch.to_string());
        }
    }
    found
}

/// This member's worktree registered somewhere other than `worktree`:
/// the linked worktree named like `worktree` (its agent hex), else the
/// one with `branch` checked out. That is where an older build had git
/// make it, from a relative data directory taken at the repository's top.
///
/// # Errors
/// [`IsolationError::Git`] when `branch` is checked out somewhere that is
/// no worktree of this member's (the user's own checkout, another
/// worktree): nothing is moved and no worktree can be added on it.
fn misplaced_worktree(
    top: &Path,
    worktree: &Path,
    branch: &str,
) -> Result<Option<PathBuf>, IsolationError> {
    let listed = git_ok(top, &["worktree", "list", "--porcelain"])?;
    let head = format!("refs/heads/{branch}");
    let is_target = |path: &Path| canonical(path) == canonical(worktree);
    let is_named_like = |entry: &Registered| {
        !entry.is_main
            && entry.path.file_name().is_some()
            && entry.path.file_name() == worktree.file_name()
    };
    let others: Vec<Registered> = parse_worktree_list(&listed)
        .into_iter()
        .filter(|entry| !is_target(&entry.path))
        .collect();
    if let Some(own) = others.iter().find(|entry| is_named_like(entry)) {
        return Ok(Some(own.path.clone()));
    }
    match others
        .iter()
        .find(|entry| entry.branch.as_deref() == Some(head.as_str()))
    {
        Some(holder) => Err(IsolationError::Git(format!(
            "{branch} is checked out in {}, which is not this member's worktree, so {} can't \
             be made on it",
            holder.path.display(),
            worktree.display()
        ))),
        None => Ok(None),
    }
}

/// Move the member worktree registered at `misplaced` to `worktree`, its
/// uncommitted work and branch with it, then check git sees it there as
/// a checkout of its own.
fn move_worktree(top: &Path, misplaced: &Path, worktree: &Path) -> Result<(), IsolationError> {
    let from = misplaced.to_string_lossy().into_owned();
    let to = worktree.to_string_lossy().into_owned();
    git_ok(top, &["worktree", "move", &from, &to])?;
    tracing::warn!(
        from = %misplaced.display(),
        to = %worktree.display(),
        "A member worktree was made in the wrong folder; it was moved to the member's own"
    );
    check_own_top(worktree)
}

/// `path` with its links resolved, when it exists.
fn canonical(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

/// Make room for a worktree at `worktree`, a folder without a `.git`:
/// remove it when empty, else move it aside, files and all, to
/// `<name>.stray-<unix secs>` next to it.
fn clear_stray(worktree: &Path) -> Result<(), IsolationError> {
    if !worktree.exists() {
        return Ok(());
    }
    if std::fs::read_dir(worktree)?.next().is_none() {
        std::fs::remove_dir(worktree)?;
        return Ok(());
    }
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let name = worktree
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let aside = worktree.with_file_name(format!("{name}.stray-{secs}"));
    std::fs::rename(worktree, &aside)?;
    tracing::warn!(
        worktree = %worktree.display(),
        aside = %aside.display(),
        "A member worktree had lost its .git; its files were moved aside and the worktree made again"
    );
    Ok(())
}

/// Fail unless git, run in `worktree`, finds `worktree` as its top: a
/// checkout of its own, not one around it.
fn check_own_top(worktree: &Path) -> Result<(), IsolationError> {
    let found = git_out(worktree, &["rev-parse", "--show-toplevel"]).map(PathBuf::from);
    match found {
        Some(top) if canonical(&top) == canonical(worktree) => Ok(()),
        other => Err(IsolationError::Git(format!(
            "{} is no checkout of its own: git finds {}",
            worktree.display(),
            other.map_or_else(
                || "no repository".to_string(),
                |top| top.display().to_string()
            )
        ))),
    }
}

/// What [`remove_member_worktree`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Removal {
    /// The worktree is gone; its branch stays.
    Removed,
    /// It holds uncommitted work, so it stays where it is.
    Kept,
    /// There was none.
    Missing,
}

/// Remove the member worktree `worktree` unless it holds uncommitted
/// work. Its branch and commits stay.
///
/// # Errors
/// [`IsolationError::Git`] when git can't read or remove it.
pub(crate) fn remove_member_worktree(worktree: &Path) -> Result<Removal, IsolationError> {
    if !worktree.join(".git").exists() {
        return Ok(Removal::Missing);
    }
    let status = git_ok(worktree, &["status", "--porcelain"])?;
    if !status.trim().is_empty() {
        return Ok(Removal::Kept);
    }
    let target = worktree.to_string_lossy().into_owned();
    git_ok(worktree, &["worktree", "remove", &target])?;
    Ok(Removal::Removed)
}

/// Whether the checkout at `worktree` has an `origin` to keep
/// checkpoints on.
pub(crate) fn has_origin(worktree: &Path) -> bool {
    git_out(worktree, &["remote", "get-url", "origin"]).is_some()
}

/// Standard output of `git <args>` in `dir`, trimmed, when it succeeds.
fn git_out(dir: &Path, args: &[&str]) -> Option<String> {
    git_ok(dir, args).ok().filter(|out| !out.is_empty())
}

/// `git <args>` in `dir`; its standard output, trimmed.
fn git_ok(dir: &Path, args: &[&str]) -> Result<String, IsolationError> {
    // Agents can write the repository's `.git`: none of its hooks (a
    // `worktree add` runs `post-checkout`) or fsmonitor run here.
    let mut command = Command::new("git");
    command
        .args(["-c", "core.fsmonitor=false"])
        .args(["-c", "core.hooksPath=/dev/null"])
        .args(args)
        .current_dir(dir)
        .env("GIT_TERMINAL_PROMPT", "0");
    // A test's folders are under the temp dir; when that is inside a
    // repository, git must not find it and branch there.
    #[cfg(test)]
    command.env("GIT_CEILING_DIRECTORIES", std::env::temp_dir());
    #[cfg(test)]
    crate::test_git::isolate(&mut command);
    let output = command.output()?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).trim().to_string());
    }
    let subcommand = args.first().copied().unwrap_or_default();
    Err(IsolationError::Git(format!(
        "git {subcommand}: {}",
        String::from_utf8_lossy(&output.stderr).trim()
    )))
}

#[cfg(test)]
mod tests;
