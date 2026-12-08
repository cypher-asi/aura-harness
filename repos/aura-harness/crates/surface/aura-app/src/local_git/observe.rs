//! Reading where the user's checkout stands against origin: the target
//! branch's tips, how far apart they are, where the target is checked
//! out, what is uncommitted there and whether a merge or rebase is under
//! way. Reads only, but for [`fetch_target`], which writes nothing but
//! origin's remote-tracking ref of the target.

use super::git::{self, GitError};
use std::path::{Path, PathBuf};

/// The remote the local git agent follows.
pub(crate) const REMOTE: &str = "origin";

/// A repo the local git agent keeps in sync.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Repo {
    /// The user's checkout: the repo's main worktree
    pub(crate) top: PathBuf,
    /// The branch landings go to, `main` unless the queue's config says
    pub(crate) target: String,
}

impl Repo {
    /// `refs/heads/<target>`.
    pub(crate) fn local_ref(&self) -> String {
        format!("refs/heads/{}", self.target)
    }

    /// `refs/remotes/origin/<target>`.
    pub(crate) fn remote_ref(&self) -> String {
        remote_ref(&self.target)
    }
}

/// `refs/remotes/origin/<branch>`.
pub(crate) fn remote_ref(branch: &str) -> String {
    format!("refs/remotes/{REMOTE}/{branch}")
}

/// One worktree of the repo, as `worktree list --porcelain` lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Worktree {
    pub(crate) path: PathBuf,
    /// Its branch's short name; `None` when detached or bare
    pub(crate) branch: Option<String>,
}

/// Where the target stands, read after a fetch.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Observation {
    pub(crate) target: String,
    /// The local target's tip; `None` when there is no local branch
    pub(crate) local: Option<String>,
    /// Origin's target as last fetched; `None` when origin has none
    pub(crate) remote: Option<String>,
    /// Local commits not on origin
    pub(crate) ahead: u32,
    /// Origin's commits not local
    pub(crate) behind: u32,
    /// The worktree with the target checked out, if one has it
    pub(crate) checkout: Option<PathBuf>,
    /// Uncommitted paths in that worktree, untracked ones included (a
    /// folder of them ends in `/`)
    pub(crate) dirty: Vec<String>,
    /// Reset --keep would unstage these, even outside the incoming paths.
    pub(crate) staged: Vec<String>,
    /// A merge, rebase, cherry-pick, revert or bisect under way there
    pub(crate) in_progress: Option<&'static str>,
    /// Files origin's new commits change
    pub(crate) incoming: Vec<String>,
    /// The branch the user's checkout has, when it isn't the target
    pub(crate) reviewing: Option<String>,
}

/// Fetch origin's `branch` into its remote-tracking ref, once more when
/// another fetch held that ref's lock.
///
/// # Errors
/// The fetch failed (origin unreachable, no such branch, a rewritten
/// history is fine here: the ref is origin's mirror).
pub(crate) async fn fetch_branch(top: &Path, branch: &str) -> Result<(), GitError> {
    let spec = format!("+refs/heads/{branch}:{}", remote_ref(branch));
    let args = ["fetch", "--no-tags", "--quiet", REMOTE, spec.as_str()];
    match git::ok(top, &args).await {
        Err(GitError::Failed { stderr, .. }) if stderr.contains("cannot lock ref") => {
            git::ok(top, &args).await.map(drop)
        }
        done => done.map(drop),
    }
}

/// [`fetch_branch`] of `repo`'s target.
///
/// # Errors
/// As [`fetch_branch`].
pub(crate) async fn fetch_target(repo: &Repo) -> Result<(), GitError> {
    fetch_branch(&repo.top, &repo.target).await
}

/// The commit `reference` names; `None` when it names none.
pub(crate) async fn tip(top: &Path, reference: &str) -> Option<String> {
    let spec = format!("{reference}^{{commit}}");
    git::ok(top, &["rev-parse", "--verify", "--quiet", &spec])
        .await
        .ok()
        .filter(|sha| !sha.is_empty())
}

/// Commits only in `left`, and only in `right`.
///
/// # Errors
/// Git failed to count.
pub(crate) async fn counts(top: &Path, left: &str, right: &str) -> Result<(u32, u32), GitError> {
    let range = format!("{left}...{right}");
    let out = git::ok(top, &["rev-list", "--left-right", "--count", &range]).await?;
    Ok(parse_counts(&out).unwrap_or_default())
}

/// `A\tB` from `rev-list --left-right --count`.
pub(crate) fn parse_counts(text: &str) -> Option<(u32, u32)> {
    let mut parts = text.split_whitespace();
    let left = parts.next()?.parse().ok()?;
    let right = parts.next()?.parse().ok()?;
    Some((left, right))
}

/// The repo's worktrees.
///
/// # Errors
/// Git failed to list them.
pub(crate) async fn worktrees(top: &Path) -> Result<Vec<Worktree>, GitError> {
    let out = git::ok(top, &["worktree", "list", "--porcelain"]).await?;
    Ok(parse_worktrees(&out))
}

/// The worktrees `worktree list --porcelain` printed.
pub(crate) fn parse_worktrees(text: &str) -> Vec<Worktree> {
    let mut found: Vec<Worktree> = Vec::new();
    for line in text.lines() {
        if let Some(path) = line.strip_prefix("worktree ") {
            found.push(Worktree {
                path: PathBuf::from(path),
                branch: None,
            });
        } else if let Some(branch) = line.strip_prefix("branch ") {
            if let Some(last) = found.last_mut() {
                let short = branch.strip_prefix("refs/heads/").unwrap_or(branch);
                last.branch = Some(short.to_string());
            }
        }
    }
    found
}

/// The worktree of `worktrees` that has `branch` checked out.
pub(crate) fn checked_out_at<'a>(worktrees: &'a [Worktree], branch: &str) -> Option<&'a Path> {
    worktrees
        .iter()
        .find(|tree| tree.branch.as_deref() == Some(branch))
        .map(|tree| tree.path.as_path())
}

/// Whether `a` and `b` are the same folder.
pub(crate) async fn same_folder(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    match (
        tokio::fs::canonicalize(a).await,
        tokio::fs::canonicalize(b).await,
    ) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

/// The uncommitted paths in `dir`, with untracked ones when `untracked`.
///
/// # Errors
/// Git failed to read the status.
pub(crate) async fn dirty_files(dir: &Path, untracked: bool) -> Result<Vec<String>, GitError> {
    let mode = if untracked {
        "--untracked-files=all"
    } else {
        "--untracked-files=no"
    };
    let out = git::ok(dir, &["status", "--porcelain", "-z", mode]).await?;
    Ok(parse_status(&out))
}

/// The paths `status --porcelain -z` printed: each entry's path, and a
/// rename's source as well.
pub(crate) fn parse_status(text: &str) -> Vec<String> {
    let mut paths = Vec::new();
    let mut entries = text.split('\0').filter(|entry| !entry.is_empty());
    while let Some(entry) = entries.next() {
        let Some((code, path)) = entry.split_at_checked(3) else {
            continue;
        };
        paths.push(path.to_string());
        if code.starts_with('R') || code.starts_with('C') {
            if let Some(source) = entries.next() {
                paths.push(source.to_string());
            }
        }
    }
    paths
}

/// What is under way in the worktree `dir` that a branch move must wait
/// for; `None` when nothing is.
pub(crate) async fn operation_in_progress(dir: &Path) -> Option<&'static str> {
    let git_dir = git::ok(dir, &["rev-parse", "--absolute-git-dir"])
        .await
        .ok()?;
    let git_dir = PathBuf::from(git_dir);
    let markers = [
        ("MERGE_HEAD", "a merge"),
        ("rebase-merge", "a rebase"),
        ("rebase-apply", "a rebase"),
        ("CHERRY_PICK_HEAD", "a cherry-pick"),
        ("REVERT_HEAD", "a revert"),
        ("BISECT_LOG", "a bisect"),
    ];
    for (file, what) in markers {
        if tokio::fs::try_exists(git_dir.join(file))
            .await
            .unwrap_or(false)
        {
            return Some(what);
        }
    }
    None
}

/// The files that differ between `from` and `to`.
///
/// # Errors
/// Git failed to diff.
pub(crate) async fn changed_files(
    top: &Path,
    from: &str,
    to: &str,
) -> Result<Vec<String>, GitError> {
    let out = git::ok(
        top,
        &["diff", "--name-only", "--no-renames", "-z", from, to],
    )
    .await?;
    Ok(out
        .split('\0')
        .filter(|path| !path.is_empty())
        .map(str::to_string)
        .collect())
}

/// The paths of `incoming` that uncommitted `dirty` paths clash with:
/// the same file, or a file inside an untracked folder.
pub(crate) fn clashes(incoming: &[String], dirty: &[String]) -> Vec<String> {
    incoming
        .iter()
        .filter(|file| {
            dirty.iter().any(|path| {
                let dirty = Path::new(path);
                let incoming = Path::new(file);
                incoming.starts_with(dirty) || dirty.starts_with(incoming)
            })
        })
        .cloned()
        .collect()
}

/// Where `repo`'s target stands, from what was fetched last.
///
/// # Errors
/// Git failed to read the repo.
pub(crate) async fn observe(repo: &Repo) -> Result<Observation, GitError> {
    let top = repo.top.as_path();
    let trees = worktrees(top).await?;
    let mut seen = Observation {
        target: repo.target.clone(),
        local: tip(top, &repo.local_ref()).await,
        remote: tip(top, &repo.remote_ref()).await,
        checkout: checked_out_at(&trees, &repo.target).map(Path::to_path_buf),
        reviewing: reviewing(top, &trees, &repo.target).await,
        ..Observation::default()
    };
    if let (Some(local), Some(remote)) = (seen.local.clone(), seen.remote.clone()) {
        (seen.ahead, seen.behind) = counts(top, &local, &remote).await?;
        if seen.behind > 0 {
            seen.incoming = changed_files(top, &local, &remote).await?;
        }
    }
    if let Some(checkout) = seen.checkout.clone() {
        seen.dirty = dirty_files(&checkout, true).await?;
        if seen.behind > 0 {
            observe_index_and_tasks(&mut seen, &checkout).await?;
        }
        seen.in_progress = operation_in_progress(&checkout).await;
    }
    Ok(seen)
}

/// The branch the user's checkout `top` has, when it isn't `target`.
async fn reviewing(top: &Path, trees: &[Worktree], target: &str) -> Option<String> {
    for tree in trees {
        if same_folder(&tree.path, top).await {
            return tree.branch.clone().filter(|branch| branch != target);
        }
    }
    None
}

/// Include ignored legacy files before testing either checkout move.
async fn observe_index_and_tasks(seen: &mut Observation, checkout: &Path) -> Result<(), GitError> {
    // Status omits ignored records. With the default merge settings
    // Git may otherwise silently overwrite these files.
    let records = git::ok(
        checkout,
        &[
            "status",
            "--porcelain",
            "-z",
            "--ignored",
            "--untracked-files=all",
            "--",
            ":(glob)**/.aura/tasks/*.json",
        ],
    )
    .await?;
    seen.dirty.extend(parse_status(&records));
    if seen.ahead > 0 {
        let names = git::ok(
            checkout,
            &[
                "diff",
                "--cached",
                "--name-only",
                "--ita-visible-in-index",
                "--no-renames",
                "-z",
            ],
        )
        .await?;
        seen.staged = names.split_terminator('\0').map(str::to_owned).collect();
    }
    Ok(())
}
