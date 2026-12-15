//! A checkout whose `origin` is not the repo the new-channel form asked
//! for: the same repo under a new name, or another repo.
//!
//! # Decisions
//!
//! - **The remotes say whether it is a rename.** GitHub keeps a renamed
//!   repo's old URL working (it redirects, over https and ssh), so the old
//!   `origin` and the URL asked for list the same branches at the same
//!   commits (`ls-remote --heads`). When both list at least one branch and
//!   the lists are equal, it is one repo under a new name: `origin` is
//!   pointed at the new URL (`remote set-url`), then fetched, and nothing
//!   else changes. This needs no GitHub API and no token, and works for
//!   any host. A fork listing exactly its parent's branches passes as a
//!   rename too; that only moves `origin` to the URL asked for, which is
//!   what the user wants, and loses no commit.
//! - **The URL asked for must answer first.** Nothing is changed until
//!   `ls-remote` of it succeeds; when it fails the error says so, with
//!   git's reason, and that nothing was changed.
//! - **Another repo is switched to, keeping the old one.** The old
//!   `origin` is renamed after its repo (`zero-id`, else
//!   `previous-origin`, with `-2`, `-3`… when taken): its URL and
//!   remote-tracking branches stay, and branches that tracked it track it
//!   under its new name. The URL asked for is added as `origin` and
//!   fetched, then its default branch (`origin/HEAD`, set by `remote
//!   set-head --auto`) is checked out. A local branch of that name (the old
//!   repo's `main`) is first renamed to `<old remote>-<branch>`
//!   (`zero-id-main`, with a number when taken), never overwritten. So
//!   every commit, pushed or not, stays on a branch.
//! - **Only a clean checkout is switched.** Uncommitted changes, staged
//!   or not, and untracked files that are not ignored refuse the switch,
//!   as does a merge, rebase, cherry-pick, revert or bisect under way:
//!   the error lists what is in the way and how to clear it, and nothing
//!   is changed. (Ignored files are left to git, which may replace one
//!   the new repo tracks, as on any checkout.)
//! - **Late failures are warnings.** Once the remotes are switched, a
//!   fetch or checkout that fails leaves the folder on its branch and is
//!   reported as a warning: the channel is made, as its `origin` is the
//!   repo asked for, and nothing was lost.
//! - **An empty repo asked for** (no branches yet) is switched to without
//!   a checkout: the folder stays on its branch, which the warning says.

use super::git;
use super::urls::RepoKey;
use super::RepoOutcome;
use anyhow::{bail, Context};
use std::path::Path;

/// The name the old `origin` gets when its URL gives none.
const FALLBACK_REMOTE: &str = "previous-origin";

/// The files in a git dir that mark an operation under way, and what
/// that operation is called.
const UNDER_WAY: [(&str, &str); 6] = [
    ("MERGE_HEAD", "merge"),
    ("rebase-merge", "rebase"),
    ("rebase-apply", "rebase"),
    ("CHERRY_PICK_HEAD", "cherry-pick"),
    ("REVERT_HEAD", "revert"),
    ("BISECT_LOG", "bisect"),
];

/// How many uncommitted paths an error names.
const PATHS_SHOWN: usize = 5;

/// What switching a checkout to another repo did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Switch {
    /// The old `origin`'s URL
    pub(crate) previous: String,
    /// The URL `origin` now has
    pub(crate) url: String,
    /// The remote the old `origin` is now
    pub(crate) kept_remote: String,
    /// The new repo's branch checked out, if one was
    pub(crate) branch: Option<String>,
    /// What the local branch of that name was renamed to, if it existed
    pub(crate) kept_branch: Option<String>,
    /// Why a fetch or checkout failed, if one did
    pub(crate) warning: Option<String>,
}

/// The checkout at `top` (holding `folder`) has `origin` at `previous`,
/// another repo than `url` by its URL: follow a rename or switch to it.
///
/// # Errors
/// `url` can't be reached, or the checkout is not clean enough to switch;
/// in both cases nothing was changed.
pub(super) async fn mismatched(
    folder: &Path,
    top: &Path,
    previous: &str,
    url: &str,
) -> anyhow::Result<RepoOutcome> {
    let shown = top.display();
    let asked = match heads(folder, url).await {
        Ok(asked) => asked,
        Err(error) => bail!(
            "{shown} is a checkout of {previous}, not {url}, and {url} can't be reached \
             ({error}): check the URL and your access to it, then create the channel again. \
             Nothing was changed"
        ),
    };
    let current = heads(folder, "origin").await.ok();
    if !asked.is_empty() && current.as_ref() == Some(&asked) {
        return follow_rename(folder, top, previous, url).await;
    }
    check_clean(folder, top, previous, url).await?;
    switch(folder, top, previous, url, asked.is_empty()).await
}

/// The branches `remote` (a URL or a remote's name) lists, as sorted
/// `<commit>\t<ref>` lines.
async fn heads(folder: &Path, remote: &str) -> Result<Vec<String>, git::GitError> {
    let listed = git::ok(folder, &["ls-remote", "--quiet", "--heads", remote]).await?;
    let mut lines: Vec<String> = listed.lines().map(str::to_string).collect();
    lines.sort();
    Ok(lines)
}

/// `previous` is `url`'s old name: point `origin` at `url` and fetch it.
async fn follow_rename(
    folder: &Path,
    top: &Path,
    previous: &str,
    url: &str,
) -> anyhow::Result<RepoOutcome> {
    git::ok(folder, &["remote", "set-url", "origin", url])
        .await
        .with_context(|| format!("pointing {}'s origin at {url}", top.display()))?;
    let warning = git::ok(folder, &["fetch", "--quiet", "origin"])
        .await
        .err()
        .map(|error| format!("Pointed {}'s origin at {url}, but {error}", top.display()));
    Ok(RepoOutcome::Renamed {
        previous: previous.to_string(),
        warning,
    })
}

/// Refuse a checkout with uncommitted work or an operation under way.
async fn check_clean(folder: &Path, top: &Path, previous: &str, url: &str) -> anyhow::Result<()> {
    let shown = top.display();
    let lead = format!("{shown} is a checkout of {previous}, not {url}");
    if let Some(operation) = operation_under_way(folder).await? {
        bail!(
            "{lead}, and a {operation} is under way there: finish it, or abort it \
             (git {operation} --abort), then create the channel again. Nothing was changed"
        );
    }
    let status = git::ok(
        folder,
        &["status", "--porcelain", "--untracked-files=normal"],
    )
    .await
    .with_context(|| format!("reading {shown}'s status"))?;
    let paths: Vec<&str> = status.lines().filter_map(|line| line.get(3..)).collect();
    if paths.is_empty() {
        return Ok(());
    }
    let mut named = paths
        .iter()
        .take(PATHS_SHOWN)
        .copied()
        .collect::<Vec<_>>()
        .join(", ");
    if paths.len() > PATHS_SHOWN {
        named.push_str(&format!(" and {} more", paths.len() - PATHS_SHOWN));
    }
    bail!(
        "{lead}, and switching it to {url} would check another repo's files out over its \
         {count} uncommitted change(s) ({named}): commit them, or stash them \
         (git stash --include-untracked), then create the channel again; or choose another \
         folder. Nothing was changed",
        count = paths.len()
    )
}

/// The merge, rebase or other operation under way in `folder`'s checkout.
async fn operation_under_way(folder: &Path) -> anyhow::Result<Option<&'static str>> {
    let git_dir = git::ok(folder, &["rev-parse", "--absolute-git-dir"])
        .await
        .with_context(|| format!("finding {}'s git dir", folder.display()))?;
    let git_dir = Path::new(&git_dir);
    for (marker, operation) in UNDER_WAY {
        if tokio::fs::try_exists(git_dir.join(marker))
            .await
            .unwrap_or(false)
        {
            return Ok(Some(operation));
        }
    }
    Ok(None)
}

/// Keep the old `origin` under a name of its own, make `url` the
/// `origin`, fetch it and check out its default branch.
async fn switch(
    folder: &Path,
    top: &Path,
    previous: &str,
    url: &str,
    empty: bool,
) -> anyhow::Result<RepoOutcome> {
    let shown = top.display();
    let kept_remote = free_remote_name(folder, RepoKey::of(previous).name()).await?;
    git::ok(folder, &["remote", "rename", "origin", &kept_remote])
        .await
        .with_context(|| format!("keeping {shown}'s origin {previous} as {kept_remote}"))?;
    git::ok(folder, &["remote", "add", "origin", url])
        .await
        .with_context(|| {
            format!("linking {shown} to {url} (its old origin is now {kept_remote})")
        })?;
    let mut switch = Switch {
        previous: previous.to_string(),
        url: url.to_string(),
        kept_remote,
        branch: None,
        kept_branch: None,
        warning: None,
    };
    let lead = format!(
        "Switched {shown} from {previous} to {url} (the old repo stays as remote {})",
        switch.kept_remote
    );
    if let Err(error) = git::ok(folder, &["fetch", "--quiet", "origin"]).await {
        switch.warning = Some(format!(
            "{lead}, but {error}; the folder stays on its branch"
        ));
    } else if empty {
        switch.warning = Some(format!(
            "{lead}, but {url} has no branches yet, so the folder stays on its branch"
        ));
    } else if let Err(error) = check_out_default(folder, &mut switch).await {
        switch.warning = Some(format!(
            "{lead}, but checking out its default branch failed: {error}"
        ));
    }
    Ok(RepoOutcome::Switched(switch))
}

/// Check out `origin`'s default branch, first renaming a local branch of
/// that name out of the way; notes both in `switch`.
async fn check_out_default(folder: &Path, switch: &mut Switch) -> Result<(), git::GitError> {
    git::ok(folder, &["remote", "set-head", "origin", "--auto"]).await?;
    let head = git::ok(
        folder,
        &[
            "symbolic-ref",
            "--quiet",
            "--short",
            "refs/remotes/origin/HEAD",
        ],
    )
    .await?;
    let branch = head.strip_prefix("origin/").unwrap_or(&head).to_string();
    if branch_exists(folder, &branch).await? {
        let kept = free_branch_name(folder, &format!("{}-{branch}", switch.kept_remote)).await?;
        git::ok(folder, &["branch", "--move", &branch, &kept]).await?;
        switch.kept_branch = Some(kept);
    }
    let start = format!("origin/{branch}");
    git::ok(
        folder,
        &["checkout", "--quiet", "--track", "-b", &branch, &start],
    )
    .await?;
    switch.branch = Some(branch);
    Ok(())
}

/// `base`, made a plain remote name, with `-2`, `-3`… until no remote of
/// `folder`'s checkout has it.
async fn free_remote_name(folder: &Path, base: &str) -> anyhow::Result<String> {
    let listed = git::ok(folder, &["remote"])
        .await
        .with_context(|| format!("listing {}'s remotes", folder.display()))?;
    let taken: Vec<&str> = listed.lines().collect();
    let base = plain_name(base);
    let free = numbered(&base).find(|name| !taken.contains(&name.as_str()));
    // `numbered` never ends and `taken` is finite, so one is free.
    Ok(free.unwrap_or(base))
}

/// `base` with `-2`, `-3`… until no local branch has it.
async fn free_branch_name(folder: &Path, base: &str) -> Result<String, git::GitError> {
    for name in numbered(base) {
        if !branch_exists(folder, &name).await? {
            return Ok(name);
        }
    }
    Ok(base.to_string())
}

/// `base`, then `base-2`, `base-3`…
fn numbered(base: &str) -> impl Iterator<Item = String> + '_ {
    std::iter::once(base.to_string()).chain((2_u32..).map(move |n| format!("{base}-{n}")))
}

/// Whether `folder`'s checkout has a local branch `name`.
async fn branch_exists(folder: &Path, name: &str) -> Result<bool, git::GitError> {
    let reference = format!("refs/heads/{name}");
    let args = ["show-ref", "--verify", "--quiet", reference.as_str()];
    Ok(git::run(folder, &args).await?.ok)
}

/// `name` as a remote name the guard passes, or [`FALLBACK_REMOTE`].
fn plain_name(name: &str) -> String {
    let plain: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_') {
                c
            } else {
                '-'
            }
        })
        .collect();
    let plain = plain.trim_matches('-');
    if plain.is_empty() || !git::is_safe_name(plain) {
        FALLBACK_REMOTE.to_string()
    } else {
        plain.to_string()
    }
}
