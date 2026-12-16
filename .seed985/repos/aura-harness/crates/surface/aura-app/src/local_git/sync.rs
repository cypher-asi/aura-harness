//! Keeping the local target where origin's is: fetch, read where it
//! stands ([`super::observe`]), decide ([`decide`], pure) and move it,
//! by fast-forward, or by recovery when both moved.
//!
//! A checked-out target moves with `merge --ff-only` in its worktree, and
//! only when no uncommitted path there is one the update changes. A
//! target checked out nowhere moves with `fetch . <origin's>:<target>`,
//! which git refuses unless it is a fast-forward and refuses for a branch
//! checked out in any worktree, in one step.
//!
//! A diverged target (commits origin lacks, and origin moved on) is
//! recovered, under the same conditions as a fast-forward of a checked
//! out one: its local commits are kept on `aura/recovered-<target>-<sha8>`
//! first, then it moves to origin's with `reset --keep` where it is
//! checked out (git refuses that rather than drop a local change), else
//! with `update-ref` from the tip it was read at. [`RECOVER_SWITCH`]
//! `=off` leaves it blocked instead.

use super::git::{self, GitError};
use super::observe::{self, clashes, Observation, Repo};
use super::state::{short, SyncKind, SyncState};
use std::fmt;
use std::path::PathBuf;

/// Most clashing files a reason names.
const NAMED_FILES: usize = 5;

/// The setting that turns recovery of a diverged target off.
pub(crate) const RECOVER_SWITCH: &str = "AURA_LOCAL_GIT_RECOVER";

/// Whether [`RECOVER_SWITCH`] leaves recovery on (it is unless off).
fn recovery_on() -> bool {
    !std::env::var(RECOVER_SWITCH).is_ok_and(|value| {
        matches!(
            value.trim().to_ascii_lowercase().as_str(),
            "off" | "0" | "false" | "no"
        )
    })
}

/// What to do with the local target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Decision {
    /// It is origin's already
    InSync,
    /// Fast-forward the worktree that has it checked out
    FastForwardCheckout(PathBuf),
    /// Fast-forward the branch itself: no worktree has it
    FastForwardRef,
    /// Keep its local commits on a branch, then move it to origin's: in
    /// the worktree that has it checked out, else the ref itself
    Recover(Option<PathBuf>),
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
    /// A reset, even --keep, would replace the index.
    Staged(PathBuf),
    /// Git refused the fast-forward, and said why
    Refused(String),
}

impl fmt::Display for Block {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Ahead { ahead } => write!(
                f,
                "the local branch has {} that {} not on origin; it is left as it is",
                commits(*ahead),
                if *ahead == 1 { "is" } else { "are" }
            ),
            Self::Diverged { ahead, behind } => write!(
                f,
                "the local branch and origin both moved ({} not on origin, {behind} new on \
                 origin); it is left as it is",
                local_commits(*ahead)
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
                )?;
                if files.iter().any(|file| {
                    PathBuf::from(file)
                        .parent()
                        .is_some_and(|p| p.ends_with(".aura/tasks"))
                }) {
                    write!(f, "; for a legacy task preview `aura migrate task --workspace <task workspace> --id <record id>`")?;
                }
                Ok(())
            }
            Self::Staged(path) => write!(
                f,
                "divergence recovery would unstage changes in {}; commit or stash them first",
                path.display()
            ),
            Self::Refused(why) => write!(f, "git refused the fast-forward: {why}"),
        }
    }
}

/// What to do with the local target, from `seen`; a diverged one is
/// recovered unless [`RECOVER_SWITCH`] is off.
pub(crate) fn decide(seen: &Observation) -> Decision {
    decide_with(seen, recovery_on())
}

/// [`decide`], recovering a diverged target when `recover`.
pub(crate) fn decide_with(seen: &Observation, recover: bool) -> Decision {
    let Some(remote) = &seen.remote else {
        // The merge queue makes the target on an origin without it from
        // the first entry it lands; until then there is nothing to follow.
        return Decision::Unavailable(format!(
            "origin has no {} yet; the merge queue creates it with the first entry it lands",
            seen.target
        ));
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
        (_, _) if recover => recover_diverged(seen),
        (ahead, behind) => Decision::Blocked(Block::Diverged { ahead, behind }),
    }
}

/// How to fast-forward the target `seen` found behind.
fn fast_forward(seen: &Observation) -> Decision {
    let Some(checkout) = seen.checkout.clone() else {
        return Decision::FastForwardRef;
    };
    if let Some(block) = checkout_block(seen, &checkout) {
        return Decision::Blocked(block);
    }
    Decision::FastForwardCheckout(checkout)
}

/// How to recover the target `seen` found diverged.
fn recover_diverged(seen: &Observation) -> Decision {
    let Some(checkout) = seen.checkout.clone() else {
        return Decision::Recover(None);
    };
    if let Some(block) = checkout_block(seen, &checkout) {
        return Decision::Blocked(block);
    }
    if !seen.staged.is_empty() {
        return Decision::Blocked(Block::Staged(checkout));
    }
    Decision::Recover(Some(checkout))
}

/// What keeps the target checked out at `checkout` from moving: an
/// operation under way, or uncommitted paths the move changes.
fn checkout_block(seen: &Observation, checkout: &std::path::Path) -> Option<Block> {
    if let Some(what) = seen.in_progress {
        return Some(Block::InProgress {
            what,
            checkout: checkout.to_path_buf(),
        });
    }
    let files = clashes(&seen.incoming, &seen.dirty);
    (!files.is_empty()).then(|| Block::Clash {
        files,
        checkout: checkout.to_path_buf(),
    })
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

/// A diverged target's local commits, kept on a branch before it moved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Recovered {
    /// The branch they are on
    pub(crate) branch: String,
    /// How many there are
    pub(crate) commits: u32,
}

/// How a sync went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Synced {
    pub(crate) state: SyncState,
    /// The move it made, if any
    pub(crate) moved: Option<Moved>,
    /// The local commits a recovery kept on a branch, if it made one
    pub(crate) recovered: Option<Recovered>,
}

/// The branch a diverged `target` at `local` keeps its commits on.
pub(crate) fn recovery_branch(target: &str, local: &str) -> String {
    format!("aura/recovered-{target}-{}", short(local))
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
    if let Decision::Recover(checkout) = &decision {
        return recover(repo, &seen, checkout.as_deref()).await;
    }
    let moved = match &decision {
        Decision::FastForwardCheckout(checkout) => {
            let args = [
                "merge",
                "--ff-only",
                "--no-autostash",
                "--no-overwrite-ignore",
                "--quiet",
                &repo.remote_ref(),
            ];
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
    Ok(Synced {
        state,
        moved,
        recovered: None,
    })
}

/// Check tips, index and checkout again after creating the recovery branch.
async fn recovery_changed(
    repo: &Repo,
    seen: &Observation,
    checkout: &std::path::Path,
) -> Result<Option<Synced>, GitError> {
    let now = observe::observe(repo).await?;
    let decision = decide(&now);
    Ok((now.local != seen.local
        || now.remote != seen.remote
        || decision != Decision::Recover(Some(checkout.to_owned())))
    .then(|| unmoved(repo, &now, &decision)))
}

/// Keep the current tip under a new name, never overwriting an existing branch.
async fn preserve_local_tip(
    repo: &Repo,
    branch: &str,
    local: &str,
) -> Result<Option<String>, GitError> {
    match observe::tip(&repo.top, &format!("refs/heads/{branch}")).await {
        Some(tip) if tip == local => {}
        Some(_) => {
            let why = format!("{branch} exists at another commit; the local commits stay put");
            return Ok(Some(why));
        }
        None => {
            let made = git::run(&repo.top, &["branch", "--no-track", branch, local]).await?;
            if !made.ok {
                return Ok(Some(first_line(&made.stderr)));
            }
        }
    }
    Ok(None)
}

/// Recover the diverged target `seen` read: keep its local commits on
/// [`recovery_branch`], then move it to origin's, in `checkout` when it
/// is checked out there. A move git refuses leaves it where it was, its
/// commits on that branch as well.
async fn recover(
    repo: &Repo,
    seen: &Observation,
    checkout: Option<&std::path::Path>,
) -> Result<Synced, GitError> {
    let (Some(local), Some(remote)) = (seen.local.as_deref(), seen.remote.as_deref()) else {
        return Ok(unmoved(repo, seen, &decide_with(seen, false)));
    };
    let branch = recovery_branch(&repo.target, local);
    if let Some(reason) = preserve_local_tip(repo, &branch, local).await? {
        return Ok(unmoved(
            repo,
            seen,
            &Decision::Blocked(Block::Refused(reason)),
        ));
    }
    let moved = match checkout {
        Some(checkout) => {
            if let Some(changed) = recovery_changed(repo, seen, checkout).await? {
                return Ok(changed);
            }
            git::run(checkout, &["reset", "--quiet", "--keep", remote]).await?
        }
        None => {
            let args = ["update-ref", &repo.local_ref(), remote, local];
            git::run(&repo.top, &args).await?
        }
    };
    if !moved.ok {
        let why = format!(
            "{} (its local commits are kept on {branch})",
            first_line(&moved.stderr)
        );
        return Ok(unmoved(repo, seen, &Decision::Blocked(Block::Refused(why))));
    }
    let after = observe::observe(repo).await?;
    Ok(Synced {
        state: state_of(repo, &after, &decide(&after)),
        moved: after.local.clone().map(|to| Moved {
            from: seen.local.clone(),
            to,
            commits: seen.behind,
        }),
        recovered: Some(Recovered {
            branch,
            commits: seen.ahead,
        }),
    })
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
        recovered: None,
    }
}

/// The state `seen` and `decision` make.
pub(crate) fn state_of(repo: &Repo, seen: &Observation, decision: &Decision) -> SyncState {
    let (kind, reason) = match decision {
        Decision::InSync => (SyncKind::InSync, None),
        Decision::FastForwardCheckout(_) | Decision::FastForwardRef => (SyncKind::Behind, None),
        Decision::Recover(_) => (
            SyncKind::Behind,
            Some(format!(
                "{} not on origin {} kept on a branch before it follows origin",
                local_commits(seen.ahead),
                if seen.ahead == 1 { "is" } else { "are" }
            )),
        ),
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

/// `count` commits, said as a person would: `1 commit`, `2 commits`.
pub(crate) fn commits(count: u32) -> String {
    match count {
        1 => "1 commit".to_string(),
        count => format!("{count} commits"),
    }
}

/// `count` local commits: `1 local commit`, `2 local commits`.
fn local_commits(count: u32) -> String {
    match count {
        1 => "1 local commit".to_string(),
        count => format!("{count} local commits"),
    }
}
