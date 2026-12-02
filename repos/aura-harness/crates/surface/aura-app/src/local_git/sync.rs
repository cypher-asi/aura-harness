//! Keeping the local target where origin's is: fetch, read where it
//! stands ([`super::observe`]), decide ([`decide`], pure) and move it,
//! only ever by fast-forward.
//!
//! A checked-out target moves with `merge --ff-only` in its worktree, and
//! only when no uncommitted path there is one the update changes. A
//! target checked out nowhere moves with `fetch . <origin's>:<target>`,
//! which git refuses unless it is a fast-forward and refuses for a branch
//! checked out in any worktree, in one step.

use super::git::{self, GitError};
use super::observe::{self, clashes, Observation, Repo};
use super::state::{SyncKind, SyncState};
use std::fmt;
use std::path::PathBuf;

/// Most clashing files a reason names.
const NAMED_FILES: usize = 5;

/// What to do with the local target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Decision {
    /// It is origin's already
    InSync,
    /// Fast-forward the worktree that has it checked out
    FastForwardCheckout(PathBuf),
    /// Fast-forward the branch itself: no worktree has it
    FastForwardRef,
    /// Leave it: moving it would lose or clash with the user's work
    Blocked(Block),
    /// Nothing to follow
    Unavailable(String),
}

/// Why the local target is left as it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Block {
    /// It has commits origin doesn't
    Ahead { ahead: u32 },
    /// It and origin both moved
    Diverged { ahead: u32, behind: u32 },
    /// A merge or rebase is under way where it is checked out
    InProgress {
        what: &'static str,
        checkout: PathBuf,
    },
    /// Uncommitted changes touch files the update changes
    Clash {
        files: Vec<String>,
        checkout: PathBuf,
    },
    /// Git refused the fast-forward, and said why
    Refused(String),
}

impl fmt::Display for Block {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Ahead { ahead } => write!(
                f,
                "the local branch has {ahead} commit(s) that are not on origin; it is left as it is"
            ),
            Self::Diverged { ahead, behind } => write!(
                f,
                "the local branch and origin both moved ({ahead} local commit(s) not on origin, \
                 {behind} new on origin); it is left as it is"
            ),
            Self::InProgress { what, checkout } => write!(
                f,
                "{what} is under way in {}; once it is finished or aborted the branch follows",
                checkout.display()
            ),
            Self::Clash { files, checkout } => {
                let named: Vec<&str> = files.iter().take(NAMED_FILES).map(String::as_str).collect();
                let more = files.len().saturating_sub(NAMED_FILES);
                let more = if more > 0 {
                    format!(" and {more} more")
                } else {
                    String::new()
                };
                write!(
                    f,
                    "uncommitted changes in {} touch files the update changes ({}{more}); \
                     once they are committed or stashed the branch follows",
                    checkout.display(),
                    named.join(", ")
                )
            }
            Self::Refused(why) => write!(f, "git refused the fast-forward: {why}"),
        }
    }
}

/// What to do with the local target, from `seen`.
pub(crate) fn decide(seen: &Observation) -> Decision {
    let Some(remote) = &seen.remote else {
        return Decision::Unavailable(format!("origin has no {} branch", seen.target));
    };
    let Some(local) = &seen.local else {
        return Decision::FastForwardRef;
    };
    if local == remote {
        return Decision::InSync;
    }
    match (seen.ahead, seen.behind) {
        (0, 0) => Decision::InSync,
        (ahead, 0) => Decision::Blocked(Block::Ahead { ahead }),
        (0, _) => fast_forward(seen),
        (ahead, behind) => Decision::Blocked(Block::Diverged { ahead, behind }),
    }
}

/// How to fast-forward the target `seen` found behind.
fn fast_forward(seen: &Observation) -> Decision {
    let Some(checkout) = seen.checkout.clone() else {
        return Decision::FastForwardRef;
    };
    if let Some(what) = seen.in_progress {
        return Decision::Blocked(Block::InProgress { what, checkout });
    }
    let files = clashes(&seen.incoming, &seen.dirty);
    if !files.is_empty() {
        return Decision::Blocked(Block::Clash { files, checkout });
    }
    Decision::FastForwardCheckout(checkout)
}

/// The local target moved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Moved {
    /// Where it was; `None` when there was no local branch
    pub(crate) from: Option<String>,
    /// Where it is
    pub(crate) to: String,
    /// Commits it took
    pub(crate) commits: u32,
}

/// How a sync went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Synced {
    pub(crate) state: SyncState,
    /// The move it made, if any
    pub(crate) moved: Option<Moved>,
}

/// Fetch origin's target, then bring the local one to it if that is
/// safe ([`settle`]).
///
/// # Errors
/// The fetch failed, or git failed to read the repo.
pub(crate) async fn sync(repo: &Repo) -> Result<Synced, GitError> {
    observe::fetch_target(repo).await?;
    settle(repo).await
}

/// Bring the local target to origin's as last fetched, if that is safe,
/// and say where it stands.
///
/// # Errors
/// Git failed to read the repo. A refused move is a [`Block`], not an
/// error.
pub(crate) async fn settle(repo: &Repo) -> Result<Synced, GitError> {
    let seen = observe::observe(repo).await?;
    let decision = decide(&seen);
    let moved = match &decision {
        Decision::FastForwardCheckout(checkout) => {
            let args = ["merge", "--ff-only", "--quiet", &repo.remote_ref()];
            git::run(checkout, &args).await?
        }
        Decision::FastForwardRef => {
            let spec = format!("{}:{}", repo.remote_ref(), repo.local_ref());
            git::run(&repo.top, &["fetch", "--quiet", ".", &spec]).await?
        }
        _ => return Ok(unmoved(repo, &seen, &decision)),
    };
    if !moved.ok {
        let why = first_line(&moved.stderr);
        let refused = Decision::Blocked(Block::Refused(why));
        return Ok(unmoved(repo, &seen, &refused));
    }
    let after = observe::observe(repo).await?;
    let moved = after.local.clone().map(|to| Moved {
        from: seen.local.clone(),
        to,
        commits: seen.behind,
    });
    let state = state_of(repo, &after, &decide(&after));
    Ok(Synced { state, moved })
}

/// The first line of git's `stderr`, or a word when it said nothing.
fn first_line(stderr: &str) -> String {
    let line = stderr.lines().find(|line| !line.trim().is_empty());
    line.map_or_else(
        || "no reason given".to_string(),
        |line| line.trim().to_string(),
    )
}

/// A sync that moved nothing, `decision` having been made from `seen`.
fn unmoved(repo: &Repo, seen: &Observation, decision: &Decision) -> Synced {
    Synced {
        state: state_of(repo, seen, decision),
        moved: None,
    }
}

/// The state `seen` and `decision` make.
pub(crate) fn state_of(repo: &Repo, seen: &Observation, decision: &Decision) -> SyncState {
    let (kind, reason) = match decision {
        Decision::InSync => (SyncKind::InSync, None),
        Decision::FastForwardCheckout(_) | Decision::FastForwardRef => (SyncKind::Behind, None),
        Decision::Blocked(block) => (SyncKind::Blocked, Some(block.to_string())),
        Decision::Unavailable(why) => (SyncKind::Unavailable, Some(why.clone())),
    };
    SyncState {
        kind,
        target: repo.target.clone(),
        checkout: repo.top.clone(),
        local: seen.local.clone(),
        remote: seen.remote.clone(),
        ahead: seen.ahead,
        behind: seen.behind,
        reason,
        reviewing: seen.reviewing.clone(),
        checked_at: Some(chrono::Utc::now()),
    }
}
