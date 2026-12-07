//! Setting up a new channel's repo in its project's folder, as the
//! new-channel form asked ([`ChannelRepoSetup`]), before the channel is
//! made. A channel's repo is its folder's checkout and that checkout's
//! `origin` (INFO links it, `project_repos`; members branch from it).
//!
//! # Decisions
//!
//! - **None** does nothing: the folder is used as it is, as every
//!   channel's was before the form had a repo choice.
//! - **Existing repo, with a URL.** A folder inside a checkout whose
//!   `origin` is that repo is used as it is. A checkout with no `origin`
//!   gets the URL as its `origin` (`remote add`), then fetches it; a
//!   fetch that fails is a warning, as the link is made. A checkout of
//!   another repo is refused. A folder in no checkout is cloned into
//!   when it is empty, and refused, with nothing written, when it holds
//!   files. Two URLs name the same repo when their GitHub `owner/name`
//!   match (ignoring case), else when they are equal once a trailing `/`
//!   and `.git` are trimmed.
//! - **Existing repo, no URL** means the repo the folder holds: it must
//!   be inside a checkout, used as it is.
//! - **New repo** refuses a folder already inside a checkout (choose
//!   Existing repo for it). Otherwise it runs `git init` on branch
//!   `main` and makes an empty first commit, so `main` exists for the
//!   members' worktrees to start from. That commit is by git's
//!   configured identity, or `Aura <aura@localhost>` when no
//!   `user.email` is set; a commit that fails is a warning, as the repo
//!   is made. With a URL it adds it as `origin`, linking the (empty)
//!   GitHub repo the user made for it. The app makes no GitHub repos
//!   (nothing in it calls GitHub's create API or `gh repo create`), and
//!   it never pushes: the channel's merge queue starts `main` on the
//!   remote when the first work lands.
//!
//! # Running off the loop
//!
//! A set-up runs on a task of its own ([`RepoSetups::start`]), so the
//! event loop goes on taking events while git clones, for up to
//! [`git::CLONE_TIMEOUT`]. The loop does only the quick part:
//! `handle_create` checks the channel could be made (its slug valid and
//! free, its project listed, `repo_folder`), notes the set-up on the
//! desk ([`RepoSetups::begin`]), tells the UI which set-ups are under way
//! (`ChannelCommand::RepoSetups`) and starts it. The set-up's end comes
//! back to the loop as an arrival of its own (`SetUpDone`, "channel repo
//! set up" in the loop's timings), and `handle_repo_set_up` makes the
//! channel, or says "Could not set up the channel's repo: …" and makes
//! none, then sends the set-ups under way again, after the channels.
//!
//! - **Working shows in CHANNELS**, as a spinning row with the slug and
//!   `setting up` where the channel will be listed, not in the form: the
//!   form closes on submit, as every dialog does.
//! - **One set-up per slug and per folder tree.** A create with a slug
//!   being set up is refused ("Could not create the channel: …"), repo
//!   or not, and the new-channel form refuses that slug as taken. A
//!   folder that is, holds or is inside one being set up is refused.
//! - **The channel opens once it is made**, as before, even if the user
//!   went elsewhere meanwhile: they asked for it.
//! - **The repo is kept.** Should the slug be taken some other way (a
//!   rename) or the project go while git runs, the channel is refused
//!   ("Could not create the channel: …") and the repo set up stays.
//! - **Quitting mid set-up** drops its task with the runtime, which
//!   kills git (`kill_on_drop`); what a cut-short clone wrote stays in
//!   the folder. Nothing is deleted for the user.
//!
//! Git runs only through [`git`], a declared §1 exception with a closed
//! set of command shapes.

mod git;
mod running;
#[cfg(test)]
mod tests;

use anyhow::{bail, Context};
use aura_exec_merge_queue::forge::RepoSlug;
use aura_ui::events::ChannelRepoSetup;
use git::{GitError, INITIAL_BRANCH, INITIAL_COMMIT};
pub(crate) use running::{RepoSetups, SetUpDone};
use std::path::{Path, PathBuf};

/// Who makes a new repo's first commit when git has no `user.email`.
const FALLBACK_NAME: &str = "Aura";
const FALLBACK_EMAIL: &str = "aura@localhost";

/// What the set-up did to the folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RepoOutcome {
    /// Nothing: no repo was asked for.
    Untouched,
    /// The checkout there is the repo asked for, used as it is.
    UsedAsIs,
    /// The checkout there had no `origin` and now has the one asked for.
    Linked {
        /// Why its fetch failed, if it did
        warning: Option<String>,
    },
    /// The repo was cloned into the empty folder.
    Cloned,
    /// A new repo was started there.
    Initialized {
        /// Why its first commit failed, if it did
        warning: Option<String>,
    },
}

impl RepoOutcome {
    /// What to tell the user it did in `folder`; none when it did nothing.
    pub(crate) fn summary(&self, folder: &Path) -> Option<String> {
        let folder = folder.display();
        Some(match self {
            Self::Untouched => return None,
            Self::UsedAsIs => format!("The channel uses the repo in {folder}"),
            Self::Linked { .. } => format!("Linked the checkout in {folder} to its origin"),
            Self::Cloned => format!("Cloned the channel's repo into {folder}"),
            Self::Initialized { .. } => {
                format!("Started a new repo in {folder} on branch {INITIAL_BRANCH}")
            }
        })
    }

    /// What went wrong without stopping the set-up.
    pub(crate) fn warning(&self) -> Option<&str> {
        match self {
            Self::Linked { warning } | Self::Initialized { warning } => warning.as_deref(),
            _ => None,
        }
    }
}

/// Set up `folder`'s repo as `setup` asks.
///
/// # Errors
/// The folder can't take the repo asked for (a checkout of another repo,
/// files where a clone would go, a checkout where a new repo would go, no
/// checkout where its own is asked for), or git failed; the error names
/// the folder and the URL.
pub(crate) async fn set_up(folder: &Path, setup: &ChannelRepoSetup) -> anyhow::Result<RepoOutcome> {
    match setup {
        ChannelRepoSetup::None => Ok(RepoOutcome::Untouched),
        ChannelRepoSetup::Existing { url } => existing(folder, url.as_deref()).await,
        ChannelRepoSetup::Init { origin } => init(folder, origin.as_deref()).await,
    }
}

/// Use the repo at `url` (or, without one, the one there) in `folder`.
async fn existing(folder: &Path, url: Option<&str>) -> anyhow::Result<RepoOutcome> {
    let shown = folder.display();
    let top = checkout_top(folder).await?;
    match (top, url) {
        (Some(_), None) => Ok(RepoOutcome::UsedAsIs),
        (None, None) => bail!(
            "{shown} is not in a git checkout: give the repo's URL to clone it there, \
             or choose New repo"
        ),
        (Some(top), Some(url)) => link(folder, &top, url).await,
        (None, Some(url)) => clone_into(folder, url).await,
    }
}

/// `folder` is in the checkout at `top`: use it when its `origin` is
/// `url`, give it `url` as its `origin` when it has none.
async fn link(folder: &Path, top: &Path, url: &str) -> anyhow::Result<RepoOutcome> {
    let origin = git::run(folder, &["remote", "get-url", "origin"]).await?;
    if origin.ok && !origin.stdout.is_empty() {
        if same_repo(&origin.stdout, url) {
            return Ok(RepoOutcome::UsedAsIs);
        }
        bail!(
            "{} is a checkout of {}, not {url}: choose another folder, or Existing repo \
             with no URL to use it",
            top.display(),
            origin.stdout
        );
    }
    git::ok(folder, &["remote", "add", "origin", url])
        .await
        .with_context(|| format!("linking {} to {url}", top.display()))?;
    let warning = git::ok(folder, &["fetch", "--quiet", "origin"])
        .await
        .err()
        .map(|error| format!("Linked {} to {url}, but {error}", top.display()));
    Ok(RepoOutcome::Linked { warning })
}

/// Clone `url` into `folder`, which is in no checkout; refused unless it
/// is empty.
async fn clone_into(folder: &Path, url: &str) -> anyhow::Result<RepoOutcome> {
    let shown = folder.display();
    if !is_empty_folder(folder).await? {
        bail!(
            "{shown} has files and is not a git checkout, so {url} can't be cloned there: \
             choose an empty folder, or New repo"
        );
    }
    let args = ["clone", "--quiet", "--", url, "."];
    let output = git::run_with(folder, &args, &[], git::CLONE_TIMEOUT).await;
    output
        .and_then(|output| git::checked(&args, output))
        .with_context(|| format!("cloning {url} into {shown}"))?;
    Ok(RepoOutcome::Cloned)
}

/// Start a new repo in `folder`, with `origin` when given.
async fn init(folder: &Path, origin: Option<&str>) -> anyhow::Result<RepoOutcome> {
    let shown = folder.display();
    if let Some(top) = checkout_top(folder).await? {
        bail!(
            "{shown} is already in the git checkout {}: choose Existing repo to use it",
            top.display()
        );
    }
    let branch = format!("--initial-branch={INITIAL_BRANCH}");
    git::ok(folder, &["init", "--quiet", &branch])
        .await
        .with_context(|| format!("starting a repo in {shown}"))?;
    if let Some(url) = origin {
        git::ok(folder, &["remote", "add", "origin", url])
            .await
            .with_context(|| format!("linking the new repo in {shown} to {url}"))?;
    }
    let warning = first_commit(folder)
        .await
        .err()
        .map(|error| format!("Started a repo in {shown}, but its first commit failed: {error}"));
    Ok(RepoOutcome::Initialized { warning })
}

/// The empty first commit of a new repo, by git's identity or, without
/// one, [`FALLBACK_NAME`].
async fn first_commit(folder: &Path) -> Result<(), GitError> {
    let email = git::run(folder, &["config", "--get", "user.email"]).await?;
    let fallback = [
        ("GIT_AUTHOR_NAME", FALLBACK_NAME),
        ("GIT_AUTHOR_EMAIL", FALLBACK_EMAIL),
        ("GIT_COMMITTER_NAME", FALLBACK_NAME),
        ("GIT_COMMITTER_EMAIL", FALLBACK_EMAIL),
    ];
    let env: &[(&str, &str)] = if email.ok && !email.stdout.is_empty() {
        &[]
    } else {
        &fallback
    };
    let args = ["commit", "--quiet", "--allow-empty", "-m", INITIAL_COMMIT];
    let output = git::run_with(folder, &args, env, git::GIT_TIMEOUT).await?;
    git::checked(&args, output).map(drop)
}

/// The top of the checkout `folder` is in, if it is in one.
pub(in crate::event_loop) async fn checkout_top(folder: &Path) -> anyhow::Result<Option<PathBuf>> {
    let output = git::run(folder, &["rev-parse", "--show-toplevel"])
        .await
        .with_context(|| format!("checking whether {} is a checkout", folder.display()))?;
    Ok((output.ok && !output.stdout.is_empty()).then(|| PathBuf::from(output.stdout)))
}

/// Whether `folder` holds nothing.
async fn is_empty_folder(folder: &Path) -> anyhow::Result<bool> {
    let mut entries = tokio::fs::read_dir(folder)
        .await
        .with_context(|| format!("reading {}", folder.display()))?;
    let first = entries
        .next_entry()
        .await
        .with_context(|| format!("reading {}", folder.display()))?;
    Ok(first.is_none())
}

/// Whether remote URLs `a` and `b` name the same repo.
fn same_repo(a: &str, b: &str) -> bool {
    match (RepoSlug::from_remote_url(a), RepoSlug::from_remote_url(b)) {
        (Some(a), Some(b)) => {
            a.owner.eq_ignore_ascii_case(&b.owner) && a.name.eq_ignore_ascii_case(&b.name)
        }
        _ => bare_url(a) == bare_url(b),
    }
}

/// `url` without a trailing `/` and `.git`.
fn bare_url(url: &str) -> &str {
    let url = url.trim().trim_end_matches('/');
    url.strip_suffix(".git").unwrap_or(url)
}
