//! Checking out a member's branch in the user's checkout for review, and
//! going back to the target.
//!
//! Nothing here loses work: the checkout is switched only when it has no
//! uncommitted change to a tracked file and nothing under way, a local
//! branch with commits origin lacks is never moved, and a branch moves
//! only by fast-forward. A branch checked out in another worktree (a
//! local member's) is not taken from it: its path is reported instead.

use super::git::{self, GitError};
use super::observe::{self, remote_ref, Repo, REMOTE};
use std::path::{Path, PathBuf};

/// Longest branch name taken.
const MAX_BRANCH: usize = 200;
/// Most uncommitted files a refusal names.
const NAMED_FILES: usize = 5;

/// How a review checkout went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Reviewed {
    /// The checkout has `branch` at `tip` now
    CheckedOut { branch: String, tip: String },
    /// The checkout is back on the target; a sync follows
    BackOnTarget,
    /// Another worktree has `branch` checked out: review it there
    Elsewhere { branch: String, path: PathBuf },
}

/// Why a review checkout didn't happen.
#[derive(Debug, thiserror::Error)]
pub(crate) enum ReviewError {
    /// It would have lost or clashed with work, or the branch is unknown
    #[error("{0}")]
    Refused(String),
    /// Git failed to read the repo
    #[error(transparent)]
    Git(#[from] GitError),
}

/// Fail unless `name` is a branch name the agent takes: what git takes,
/// minus anything that could read as an option or a refspec.
///
/// # Errors
/// Says what is wrong with it.
pub(crate) fn valid_branch(name: &str) -> Result<(), String> {
    let bad = |why: &str| Err(format!("`{name}` is not a branch name: {why}"));
    if name.is_empty() || name.len() > MAX_BRANCH {
        return bad("empty or too long");
    }
    if name.starts_with(['-', '/', '.']) || name.ends_with(['/', '.']) {
        return bad("it starts or ends with `-`, `/` or `.`");
    }
    if name.contains("..") || name.contains("//") || name.contains("/.") || name.contains("@{") {
        return bad("it has `..`, `//`, `/.` or `@{`");
    }
    if name.ends_with(".lock") || name == "HEAD" {
        return bad("git reserves it");
    }
    let allowed = |c: char| c.is_ascii_alphanumeric() || matches!(c, '/' | '-' | '_' | '.');
    if !name.chars().all(allowed) {
        return bad("only letters, digits, `/`, `-`, `_` and `.` are taken");
    }
    Ok(())
}

/// Check out `branch` in `repo`'s checkout for review; the target takes
/// the checkout back to it.
///
/// # Errors
/// [`ReviewError::Refused`] when it would lose or clash with work, the
/// name is no branch's or origin has no such branch; git failing to read
/// the repo.
pub(crate) async fn check_out(repo: &Repo, branch: &str) -> Result<Reviewed, ReviewError> {
    valid_branch(branch).map_err(ReviewError::Refused)?;
    let top = repo.top.as_path();
    let trees = observe::worktrees(top).await?;
    if let Some(path) = observe::checked_out_at(&trees, branch) {
        if !observe::same_folder(path, top).await {
            return Ok(Reviewed::Elsewhere {
                branch: branch.to_string(),
                path: path.to_path_buf(),
            });
        }
        if branch == repo.target {
            return Ok(Reviewed::BackOnTarget);
        }
        return refresh_checked_out(top, branch).await;
    }
    check_clean(top).await?;
    if branch == repo.target {
        switch(
            top,
            branch,
            &["switch", "--no-overwrite-ignore", "--quiet", branch],
        )
        .await?;
        return Ok(Reviewed::BackOnTarget);
    }
    fetch_review_branch(top, branch).await?;
    match observe::tip(top, &format!("refs/heads/{branch}")).await {
        Some(local) => bring_local_up(top, branch, &local).await?,
        None => {
            let start = format!("{REMOTE}/{branch}");
            let args = [
                "switch",
                "--no-overwrite-ignore",
                "--quiet",
                "-c",
                branch,
                "--track",
                &start,
            ];
            switch(top, branch, &args).await?;
        }
    }
    checked_out(top, branch).await
}

/// Refuse unless `top` has no uncommitted change to a tracked file and
/// nothing under way. Untracked files stay: git refuses a switch that
/// would overwrite one.
async fn check_clean(top: &Path) -> Result<(), ReviewError> {
    let dirty = observe::dirty_files(top, false).await?;
    if !dirty.is_empty() {
        let named: Vec<&str> = dirty.iter().take(NAMED_FILES).map(String::as_str).collect();
        return Err(ReviewError::Refused(format!(
            "the checkout at {} has uncommitted changes ({}); they are left alone, so nothing \
             was checked out. Commit or stash them first",
            top.display(),
            named.join(", ")
        )));
    }
    if let Some(what) = observe::operation_in_progress(top).await {
        return Err(ReviewError::Refused(format!(
            "{what} is under way in {}; nothing was checked out",
            top.display()
        )));
    }
    Ok(())
}

/// Fetch origin's `branch`, refusing when origin has none.
async fn fetch_review_branch(top: &Path, branch: &str) -> Result<(), ReviewError> {
    observe::fetch_branch(top, branch).await.map_err(|error| {
        ReviewError::Refused(format!("could not fetch {branch} from {REMOTE}: {error}"))
    })
}

/// Switch the checkout to the local `branch` at `local`, fast-forwarded
/// to origin's first; refused when it has commits origin lacks.
async fn bring_local_up(top: &Path, branch: &str, local: &str) -> Result<(), ReviewError> {
    let remote = remote_ref(branch);
    let (ahead, behind) = observe::counts(top, local, &remote).await?;
    if ahead > 0 {
        return Err(ReviewError::Refused(format!(
            "the local branch {branch} has {ahead} commit(s) that are not on {REMOTE}; it is \
             left as it is and nothing was checked out"
        )));
    }
    if behind > 0 {
        let spec = format!("{remote}:refs/heads/{branch}");
        let moved = git::run(top, &["fetch", "--quiet", ".", &spec]).await?;
        if !moved.ok {
            return Err(refused_by_git("fast-forwarding", branch, &moved.stderr));
        }
    }
    switch(
        top,
        branch,
        &["switch", "--no-overwrite-ignore", "--quiet", branch],
    )
    .await
}

/// The checkout has `branch` already: fast-forward it to origin's when
/// that is safe, else leave it.
async fn refresh_checked_out(top: &Path, branch: &str) -> Result<Reviewed, ReviewError> {
    fetch_review_branch(top, branch).await?;
    let remote = remote_ref(branch);
    if let Some(local) = observe::tip(top, &format!("refs/heads/{branch}")).await {
        let (ahead, behind) = observe::counts(top, &local, &remote).await?;
        let clean = observe::dirty_files(top, false).await?.is_empty();
        if ahead == 0 && behind > 0 && clean {
            let merged = git::run(
                top,
                &[
                    "merge",
                    "--ff-only",
                    "--no-autostash",
                    "--no-overwrite-ignore",
                    "--quiet",
                    &remote,
                ],
            )
            .await?;
            if !merged.ok {
                return Err(refused_by_git("fast-forwarding", branch, &merged.stderr));
            }
        }
    }
    checked_out(top, branch).await
}

/// Run `args`, a `switch` to `branch`, refused with git's reason when it
/// fails.
async fn switch(top: &Path, branch: &str, args: &[&str]) -> Result<(), ReviewError> {
    let switched = git::run(top, args).await?;
    if switched.ok {
        return Ok(());
    }
    Err(refused_by_git("switching to", branch, &switched.stderr))
}

/// What the user is told when git refused `doing` `branch`.
fn refused_by_git(doing: &str, branch: &str, stderr: &str) -> ReviewError {
    let why = stderr
        .lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("no reason given")
        .trim();
    ReviewError::Refused(format!(
        "git refused {doing} {branch}, and nothing was lost: {why}"
    ))
}

/// The checkout has `branch`: where it is.
async fn checked_out(top: &Path, branch: &str) -> Result<Reviewed, ReviewError> {
    let tip = observe::tip(top, "HEAD").await.unwrap_or_default();
    Ok(Reviewed::CheckedOut {
        branch: branch.to_string(),
        tip,
    })
}
