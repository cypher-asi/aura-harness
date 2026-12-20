//! Checkpoints of a member's unshipped work on the remote.
//!
//! A checkpoint is one commit pushed to `refs/aura/wip/<member>/<branch>`
//! ([`wip_ref`]) on `origin`: the member's real branch is not touched, no
//! PR is opened and the merge queue never sees it. Its first parent is the
//! member's `HEAD`, so every commit on the branch is in it; its tree is the
//! working tree (tracked changes and untracked files `.gitignore` doesn't
//! exclude), built in a scratch index ([`snapshot`]); its second parent is
//! the previous checkpoint of the same ref, so every push is a
//! fast-forward and no older checkpoint becomes unreachable ([`remote`]).
//! [`restore`] brings the newest checkpoint back into a workspace. Work
//! of a workspace that can't push is saved from another repository it
//! was brought into ([`carried`]).
//!
//! See `docs/unshipped-work.md` at the top of the repo.
//!
//! ## Invariants
//!
//! - The member's index, `HEAD` and branches are never changed by a
//!   checkpoint; only `refs/aura/wip/*` is written, locally and on
//!   `origin`.
//! - A checkpoint is reported saved only once `git ls-remote` shows the
//!   ref at the commit that was pushed.
//! - A restore never overwrites uncommitted work: a workspace with
//!   changes of its own refuses it, and local commits nothing else holds
//!   are kept at `refs/aura/displaced/<branch>` before the branch moves.
//! - Every value put on a command line is checked first: the member id is
//!   hex, branch names are git branch names, commit ids are hex.

mod carried;
mod history;
mod remote;
mod restore;
mod scan;
mod snapshot;

#[cfg(test)]
mod tests;

pub use carried::{checkpoint_carried, Carried};
pub use history::{adopt, delete_refs, list_checkpoints, Listed, Which};
pub use remote::{checkpoint, link_previous, prepare_local};
pub use restore::{restore, restore_exact};

use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::executor::spawn_git_env;
use super::GitToolError;

/// Where checkpoints live, locally and on the remote.
pub const WIP_PREFIX: &str = "refs/aura/wip/";
/// Where a restore keeps local commits it moved the branch off.
pub const DISPLACED_PREFIX: &str = "refs/aura/displaced/";
/// The branch name of a checkpoint taken on a detached `HEAD`.
pub const DETACHED: &str = "detached";
/// Prefix of the one line `aura node checkpoint|restore` prints.
pub const REPORT_PREFIX: &str = "aura-checkpoint: ";
/// Default size limit of a checkpoint's uncommitted files (R7.2).
pub const DEFAULT_MAX_BYTES: u64 = 100 * 1024 * 1024;
/// Most entries of each list a report carries.
pub const MAX_LIST: usize = 50;
/// Limit on each local git step.
const STEP: Duration = Duration::from_secs(60);
/// Limit on a push or fetch.
const NETWORK: Duration = Duration::from_secs(120);
/// Who the checkpoint commits are by: they are on no branch.
const IDENTITY: [(&str, &str); 4] = [
    ("GIT_AUTHOR_NAME", "aura"),
    ("GIT_AUTHOR_EMAIL", "aura@localhost"),
    ("GIT_COMMITTER_NAME", "aura"),
    ("GIT_COMMITTER_EMAIL", "aura@localhost"),
];

/// The ref `member`'s checkpoints of `branch` are pushed to.
#[must_use]
pub fn wip_ref(member: &str, branch: &str) -> String {
    format!("{WIP_PREFIX}{member}/{branch}")
}

/// Whether `member` is an agent id as checkpoint refs name it: 1 to 64
/// hex characters.
#[must_use]
pub fn is_member_id(member: &str) -> bool {
    (1..=64).contains(&member.len()) && member.chars().all(|c| c.is_ascii_hexdigit())
}

/// What a checkpoint is asked to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckpointRequest {
    /// The member's agent id, hex
    pub member: String,
    /// Size limit of the uncommitted files it carries
    pub max_bytes: u64,
    /// Waits between pushes that failed on the network; one retry each
    pub backoff: Vec<Duration>,
    /// The time it is taken at, Unix milliseconds
    pub now_ms: u64,
}

impl CheckpointRequest {
    /// A checkpoint of `member`'s work now, with the default limit and
    /// retries after 2, 10 and 30 seconds (R1.5).
    #[must_use]
    pub fn new(member: impl Into<String>) -> Self {
        Self {
            member: member.into(),
            max_bytes: DEFAULT_MAX_BYTES,
            backoff: [2, 10, 30].map(Duration::from_secs).to_vec(),
            now_ms: aura_core_types::time::now_ms(),
        }
    }
}

/// A checkpoint confirmed on the remote.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Saved {
    /// The checkpoint commit
    pub sha: String,
    /// The ref it is at, on `origin` and here
    pub refname: String,
    /// The branch it was taken on ([`DETACHED`] for none)
    pub branch: String,
    /// The branch's tip it holds
    pub head: String,
    /// The working tree it holds
    pub tree: String,
    /// When it was taken, Unix milliseconds
    pub at_ms: u64,
    /// Commits on no remote branch, one line each
    pub ahead: Vec<String>,
    /// `git status --porcelain` lines: changed and untracked files
    pub dirty: Vec<String>,
    /// Untracked files left out: over the size limit, or refused by the
    /// remote's secret scanning
    pub skipped: Vec<String>,
    /// Files that look like they hold a secret (stored all the same)
    pub flagged: Vec<String>,
    /// The previous checkpoint's head is not in this one's history: the
    /// branch was reset since
    pub regressed: bool,
    /// The remote held this state already; nothing was pushed
    pub unchanged: bool,
    /// Pushes tried
    pub attempts: u32,
}

/// Why a checkpoint failed, as the guards and the book tell it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FailKind {
    /// The remote refused the credentials
    Auth,
    /// The remote couldn't be reached, after every retry
    Network,
    /// The remote refused the size, or is out of storage
    Size,
    /// The remote's secret scanning refused it
    SecretRejected,
    /// The workspace has no `origin`
    NoOrigin,
    /// The workspace is no git repository with a commit
    NotARepo,
    /// Not tried: the machine sleeps and wasn't to be woken
    Skipped,
    /// Anything else
    Other,
}

impl FailKind {
    /// The kind's name, as reports say it.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auth => "auth",
            Self::Network => "network",
            Self::Size => "size",
            Self::SecretRejected => "secret_rejected",
            Self::NoOrigin => "no_origin",
            Self::NotARepo => "not_a_repo",
            Self::Skipped => "skipped",
            Self::Other => "other",
        }
    }
}

/// A checkpoint that could not be confirmed, with what it left unsaved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Failed {
    /// Why
    pub kind: FailKind,
    /// What git or the remote said, cut short
    pub message: Box<str>,
    /// Pushes tried
    pub attempts: u32,
    /// The branch, when it was read
    pub branch: Option<String>,
    /// Its tip, when it was read
    pub head: Option<String>,
    /// Commits on no remote branch, one line each
    pub ahead: Box<[String]>,
    /// `git status --porcelain` lines
    pub dirty: Box<[String]>,
}

impl Failed {
    /// A failure of `kind` saying `message` (credentials in URLs masked,
    /// cut short), with nothing read of the workspace.
    #[must_use]
    pub fn new(kind: FailKind, message: impl Into<String>) -> Self {
        let message = mask_credentials(&message.into());
        Self {
            kind,
            message: message.chars().take(600).collect::<String>().into(),
            attempts: 0,
            branch: None,
            head: None,
            ahead: Box::default(),
            dirty: Box::default(),
        }
    }

    /// Whether the workspace had anything a transition would lose.
    #[must_use]
    pub fn has_work(&self) -> bool {
        !self.ahead.is_empty() || !self.dirty.is_empty()
    }
}

/// How a restore went.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RestoreState {
    /// The checkpoint is in the workspace now
    Restored,
    /// The workspace already held it
    AlreadyThere,
    /// The workspace moved past it: its work is newer
    WorkspaceNewer,
    /// The member has no checkpoint on the remote
    NoCheckpoint,
    /// The workspace has uncommitted changes of its own: nothing changed
    RefusedDirty,
    /// It couldn't be read or applied
    Failed,
}

/// What a restore did ([`restore`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Restore {
    pub state: RestoreState,
    /// One sentence on it
    pub message: String,
    /// The checkpoint, when one was found
    pub sha: Option<String>,
    /// When it was taken, Unix milliseconds
    pub at_ms: Option<u64>,
    /// The branch it restored
    pub branch: Option<String>,
    /// The branch tip it restored
    pub head: Option<String>,
    /// The `HEAD` the workspace had before
    pub replaced: Option<String>,
    /// Commits of the restored branch on no remote branch: what it holds
    /// beyond origin
    pub ahead: Vec<String>,
    /// Uncommitted and untracked files it restored
    pub files: Vec<String>,
    /// Where local commits it moved the branch off are kept
    pub displaced: Option<String>,
}

impl Restore {
    /// A report in `state` saying `message` and nothing else.
    #[must_use]
    pub fn only(state: RestoreState, message: impl Into<String>) -> Self {
        Self {
            state,
            message: message.into(),
            sha: None,
            at_ms: None,
            branch: None,
            head: None,
            replaced: None,
            ahead: Vec::new(),
            files: Vec::new(),
            displaced: None,
        }
    }
}

/// What `aura node checkpoint|restore` prints, on one line after
/// [`REPORT_PREFIX`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum Report {
    Saved(Saved),
    Failed(Failed),
    Restore(Restore),
}

impl Report {
    /// The report as its one printed line.
    #[must_use]
    pub fn line(&self) -> String {
        let json = serde_json::to_string(self).unwrap_or_else(|e| {
            format!(r#"{{"outcome":"failed","kind":"other","message":"{e}","attempts":0,"branch":null,"head":null,"ahead":[],"dirty":[]}}"#)
        });
        format!("{REPORT_PREFIX}{json}")
    }

    /// The last report line in `stdout`, if any.
    #[must_use]
    pub fn parse(stdout: &str) -> Option<Self> {
        stdout
            .lines()
            .rev()
            .find_map(|line| line.trim().strip_prefix(REPORT_PREFIX))
            .and_then(|json| serde_json::from_str(json).ok())
    }
}

/// `text` with the user-info of every URL in it masked.
fn mask_credentials(text: &str) -> String {
    static USERINFO: std::sync::OnceLock<Option<regex::Regex>> = std::sync::OnceLock::new();
    match USERINFO.get_or_init(|| regex::Regex::new(r"://[^/@\s]+@").ok()) {
        Some(userinfo) => userinfo.replace_all(text, "://***@").into_owned(),
        None => text.to_string(),
    }
}

// Only managed snapshot/apply use this scope. No process-global changes
// and no transport (including lazy fetches) during these local operations.
tokio::task_local! { static LOCAL_ONLY: (); }

/// `git <subcmd> <args>` in `root` with `env`; its stdout when it exits 0.
async fn git_env(
    root: &Path,
    subcmd: &str,
    args: &[&str],
    env: &[(&str, &str)],
    timeout: Duration,
) -> Result<String, GitToolError> {
    let mut local;
    let env = if LOCAL_ONLY.try_with(|()| ()).is_ok() {
        local = env.to_vec();
        local.extend([
            ("GIT_ALLOW_PROTOCOL", ""),
            ("GIT_NO_REPLACE_OBJECTS", "1"),
            ("GIT_CONFIG_GLOBAL", "/dev/null"),
            ("GIT_CONFIG_NOSYSTEM", "1"),
            ("GIT_CONFIG_COUNT", "3"),
            ("GIT_CONFIG_KEY_0", "core.hooksPath"),
            ("GIT_CONFIG_VALUE_0", "/dev/null"),
            ("GIT_CONFIG_KEY_1", "core.fsmonitor"),
            ("GIT_CONFIG_VALUE_1", "false"),
            ("GIT_CONFIG_KEY_2", "submodule.recurse"),
            ("GIT_CONFIG_VALUE_2", "false"),
        ]);
        &local[..]
    } else {
        env
    };
    let out = spawn_git_env(root, subcmd, args, env, timeout, "checkpoint").await?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(GitToolError::NonZeroExit {
            op: "checkpoint",
            exit_code: out.status.code().unwrap_or(-1),
            stderr: format!("git {subcmd}: {stderr}"),
        });
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// `git <subcmd> <args>` in `root`; its stdout, trimmed, when it exits 0.
async fn git(root: &Path, subcmd: &str, args: &[&str]) -> Result<String, GitToolError> {
    git_env(root, subcmd, args, &[], STEP)
        .await
        .map(|out| out.trim().to_string())
}

/// [`git`], `None` when it fails.
async fn git_ok(root: &Path, subcmd: &str, args: &[&str]) -> Option<String> {
    git(root, subcmd, args).await.ok()
}

/// The non-empty lines of `text`, at most [`MAX_LIST`].
fn lines(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim_end)
        .filter(|line| !line.trim().is_empty())
        .take(MAX_LIST)
        .map(str::to_string)
        .collect()
}

/// What `root` holds that no remote branch has: its commits on no remote
/// branch, and its changed and untracked files.
async fn unsaved_lists(root: &Path) -> Result<(Vec<String>, Vec<String>), GitToolError> {
    let limit = MAX_LIST.to_string();
    let ahead = git(
        root,
        "log",
        &["--format=%h %s", "-n", &limit, "HEAD", "--not", "--remotes"],
    )
    .await?;
    let dirty = git_env(
        root,
        "status",
        &["--porcelain", "--untracked-files=all"],
        &[],
        STEP,
    )
    .await?;
    Ok((lines(&ahead), lines(&dirty)))
}
