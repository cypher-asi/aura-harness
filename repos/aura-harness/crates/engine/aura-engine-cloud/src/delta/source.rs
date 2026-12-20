//! Which commit a project's snapshot is built from, and machines of
//! channel members start at: `origin`'s merge target, as the hub fetches
//! it, not the hub checkout's HEAD.
//!
//! # Invariant
//!
//! A snapshot never builds from commits only this computer has. The hub's
//! checkout may be behind `origin`, or carry unpushed commits that don't
//! build; what is shipped is what the merge queue landed on the target.
//! Without `origin` or its target branch, the snapshot falls back to HEAD
//! and says so: an empty GitHub repo has no target until the merge queue
//! creates it with its first landing.
//!
//! A project with no commit at all (an unborn HEAD) and no target builds
//! from the **start commit** (`aura_exec_merge_queue::start_commit`): the
//! fixed empty root every member of such a repo starts from, so their
//! branches share one root with the target the queue later makes. It is
//! written into the project as objects only, never a ref, and bundled
//! from a scratch repo ([`bundle_start`]), since git bundles only what a
//! ref points at.

use std::path::Path;
use std::process::Command;

use aura_exec_merge_queue::start_commit::start_commit_blocking;

use super::{bundle, git, repo_error, HistoryBundle};
use crate::error::{CloudError, CloudResult};

/// Seconds a fetch of the target from `origin` may take before the last
/// fetched copy is used instead.
const FETCH_TIMEOUT_SECS: u32 = 60;

/// The ref the start commit's bundle carries, in its scratch repo only.
const START_REF: &str = "refs/heads/start";

/// The commit a project snapshot is built from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildSource {
    /// The commit.
    pub commit: String,
    /// `refs/remotes/origin/<target>`, when it is `origin`'s target.
    pub upstream: Option<String>,
    /// What the hub's checkout has that the snapshot leaves out, or why it
    /// builds from HEAD: shown as a warning, never silently.
    pub note: Option<String>,
    /// Whether `commit` is the start commit of a project with no commit
    /// yet: no ref of the project holds it, so it is bundled from a
    /// scratch repo ([`bundle_start`]).
    pub start: bool,
}

/// Why a snapshot can't build from `origin/<target>`.
enum NoUpstream {
    /// The target is not a branch name.
    NotBranch,
    /// The fetch failed, saying this, and nothing was fetched before.
    Unfetched(String),
    /// `origin` has no such branch yet.
    Absent,
}

impl NoUpstream {
    /// The warning's reason, for `target`.
    fn why(&self, target: &str) -> String {
        match self {
            Self::NotBranch => format!("`{target}` is not a branch name"),
            Self::Unfetched(why) => format!("origin/{target} could not be fetched ({why})"),
            Self::Absent => format!(
                "there is no origin/{target} yet (the merge queue creates it with its first \
                 landing)"
            ),
        }
    }
}

/// Where a snapshot of `project` builds from: `origin`'s `target`, fetched
/// first (the last fetched copy when the fetch fails), else HEAD, else
/// the start commit when `project` has no commit yet. Blocking.
///
/// # Errors
///
/// When `project` is not a repository, or the start commit can't be
/// written in it.
pub fn build_source(project: &Path, target: &str) -> CloudResult<BuildSource> {
    let Some(remote) =
        crate::workspace::is_branch_name(target).then(|| format!("refs/remotes/origin/{target}"))
    else {
        return fallback(project, target, &NoUpstream::NotBranch);
    };
    let fetched = fetch_target(project, target, &remote);
    let Some(commit) = resolve(project, &remote) else {
        let missing = match fetched {
            // An empty GitHub repo: the target isn't there to fetch yet.
            Err(why) if why.contains("couldn't find remote ref") => NoUpstream::Absent,
            Err(why) => NoUpstream::Unfetched(why),
            Ok(()) => NoUpstream::Absent,
        };
        return fallback(project, target, &missing);
    };
    let mut notes = Vec::new();
    if let Err(why) = fetched {
        notes.push(format!(
            "origin/{target} could not be fetched ({why}); using the copy fetched last"
        ));
    }
    let ahead = git(
        project,
        &["rev-list", "--count", &format!("{remote}..HEAD")],
    )
    .ok()
    .and_then(|count| count.trim().parse::<u64>().ok())
    .unwrap_or(0);
    if ahead > 0 {
        notes.push(format!(
            "the hub's checkout has {ahead} commit(s) not on origin/{target}; the snapshot \
             leaves them out (push them to share them)"
        ));
    }
    Ok(BuildSource {
        commit,
        upstream: Some(remote),
        note: (!notes.is_empty()).then(|| notes.join("; ")),
        start: false,
    })
}

/// `source`'s history as a bundle for the snapshot builder. Blocking.
///
/// # Errors
///
/// When `project` is a shallow clone, git fails, or the bundle is too
/// large.
pub fn bundle_source(project: &Path, source: &BuildSource) -> CloudResult<HistoryBundle> {
    if source.start {
        return bundle_start(project, &source.commit);
    }
    if git(project, &["rev-parse", "--is-shallow-repository"])?.trim() == "true" {
        return Err(repo_error(
            project,
            "it is a shallow clone, so its history can't go to a cloud machine; \
             run `git fetch --unshallow` first",
        ));
    }
    let Some(upstream) = source.upstream.as_deref() else {
        return super::bundle_head(project);
    };
    Ok(HistoryBundle {
        commit: source.commit.clone(),
        upstream: Some(upstream.to_string()),
        bytes: bundle(project, &[upstream])?,
    })
}

/// The bytes of `path` at `commit` in `project`, `None` when it has none.
/// Blocking.
#[must_use]
pub fn file_at(project: &Path, commit: &str, path: &str) -> Option<Vec<u8>> {
    let output = Command::new("git")
        .arg("-C")
        .arg(project)
        .args(super::NO_REPO_PROGRAMS)
        .args(["show", &format!("{commit}:{path}")])
        .output()
        .ok()?;
    output.status.success().then_some(output.stdout)
}

/// Building from HEAD at `head`, because of `why`.
fn from_head(head: String, why: &str) -> BuildSource {
    let short: String = head.chars().take(12).collect();
    BuildSource {
        commit: head,
        upstream: None,
        note: Some(format!("{why}; building from the hub's HEAD {short}")),
        start: false,
    }
}

/// With no `origin/<target>` (`missing` says why): HEAD, or the start
/// commit when `project` has no commit yet.
fn fallback(project: &Path, target: &str, missing: &NoUpstream) -> CloudResult<BuildSource> {
    if let Some(head) = resolve(project, "HEAD") {
        return Ok(from_head(head, &missing.why(target)));
    }
    let commit = start_commit(project)?;
    let short: String = commit.chars().take(12).collect();
    let mut note = format!(
        "the project has no commit yet, so machines start from the start commit {short}; the \
         merge queue creates origin/{target} with its first landing"
    );
    // An absent target is what the note already says; any other reason
    // (a failed fetch) is worth seeing too.
    if !matches!(missing, NoUpstream::Absent) {
        note = format!("{}; {note}", missing.why(target));
    }
    Ok(BuildSource {
        commit,
        upstream: None,
        note: Some(note),
        start: true,
    })
}

/// The start commit, written in `project` as objects only (never a ref):
/// the root members of a project with no commit yet share with the
/// target the merge queue makes from its first landing. Blocking.
///
/// # Errors
///
/// When `project` is not a repository or git fails.
pub fn start_commit(project: &Path) -> CloudResult<String> {
    start_commit_blocking(project).map_err(|err| {
        repo_error(
            project,
            format!("could not write the start commit in it: {err}"),
        )
    })
}

/// The start commit `commit` as a bundle, made in a scratch repo: git
/// bundles only what a ref points at, and the project must get no ref
/// from it. The start commit has the same id in every repo of one object
/// format, so the scratch repo takes `project`'s. Blocking.
///
/// # Errors
///
/// When git fails, or the scratch repo's start commit is not `commit`.
pub fn bundle_start(project: &Path, commit: &str) -> CloudResult<HistoryBundle> {
    let scratch = tempfile::tempdir().map_err(|err| CloudError::io("make a scratch repo", err))?;
    let format = git(project, &["rev-parse", "--show-object-format"])?;
    let format = format!("--object-format={}", format.trim());
    git(scratch.path(), &["init", "-q", &format])?;
    let made = start_commit(scratch.path())?;
    if made != commit {
        return Err(repo_error(
            project,
            format!("its start commit {commit} is {made} in a fresh repo"),
        ));
    }
    git(scratch.path(), &["update-ref", START_REF, commit])?;
    Ok(HistoryBundle {
        commit: commit.to_string(),
        upstream: None,
        bytes: bundle(scratch.path(), &[START_REF])?,
    })
}

/// The commit `name` points at in `project`, if any.
#[must_use]
pub fn resolve_commit(project: &Path, name: &str) -> Option<String> {
    resolve(project, name)
}

/// The commit `name` points at in `project`, if any.
fn resolve(project: &Path, name: &str) -> Option<String> {
    git(
        project,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("{name}^{{commit}}"),
        ],
    )
    .ok()
    .map(|commit| commit.trim().to_string())
    .filter(|commit| !commit.is_empty())
}

/// Fetch `target` from `origin` into `remote`, never asking for
/// credentials and given up after [`FETCH_TIMEOUT_SECS`].
fn fetch_target(project: &Path, target: &str, remote: &str) -> Result<(), String> {
    fetch_origin(project, &format!("+refs/heads/{target}:{remote}"))
}

/// Whether `project` has `commit`, fetched from `origin` first when it
/// hasn't: a snapshot's commit came from `origin`, and a checkout that
/// lost it (a fresh clone, a rebase, a `git gc`) can get it back there.
/// Blocking.
#[must_use]
pub fn fetch_commit(project: &Path, commit: &str) -> bool {
    if super::has_commit(project, commit) {
        return true;
    }
    if let Err(why) = fetch_origin(project, commit) {
        tracing::debug!(project = %project.display(), %commit, %why, "could not fetch the snapshot's commit");
    }
    super::has_commit(project, commit)
}

/// The folders directly under `dir` at `commit` (`repos/aura-harness`
/// and the like), sorted; none when there is no such folder or git
/// fails. Blocking.
#[must_use]
pub fn dirs_at(project: &Path, commit: &str, dir: &str) -> Vec<String> {
    let listed = git(
        project,
        &[
            "ls-tree",
            "-d",
            "--name-only",
            "-z",
            commit,
            &format!("{dir}/"),
        ],
    );
    let mut found: Vec<String> = listed
        .unwrap_or_default()
        .split('\0')
        .filter(|name| !name.is_empty())
        .map(str::to_string)
        .collect();
    found.sort();
    found
}

/// Fetch `refspec` from `origin`, never asking for credentials and given
/// up after [`FETCH_TIMEOUT_SECS`].
fn fetch_origin(project: &Path, refspec: &str) -> Result<(), String> {
    let mut command = if Command::new("timeout").arg("--version").output().is_ok() {
        let mut timed = Command::new("timeout");
        timed.arg(FETCH_TIMEOUT_SECS.to_string()).arg("git");
        timed
    } else {
        Command::new("git")
    };
    let output = command
        .arg("-C")
        .arg(project)
        .args(super::NO_REPO_PROGRAMS)
        .args(["fetch", "-q", "--no-tags", "origin", refspec])
        .env("GIT_TERMINAL_PROMPT", "0")
        .env(
            "GIT_SSH_COMMAND",
            "ssh -o BatchMode=yes -o ConnectTimeout=15",
        )
        .output()
        .map_err(|err| err.to_string())?;
    if output.status.success() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&output.stderr);
    let said = said.trim();
    Err(if said.is_empty() {
        format!("git fetch exited with {}", output.status)
    } else {
        said.chars().take(200).collect()
    })
}

/// The commit `HEAD` of the repository holding `project` points at, when
/// nothing anywhere in that repository is uncommitted (untracked files
/// included); `None` when something is.
///
/// # Errors
///
/// When `project` is not in a git repository with a commit.
pub fn clean_repo_head(project: &Path) -> CloudResult<Option<String>> {
    let top = git(project, &["rev-parse", "--show-toplevel"])?;
    let top = Path::new(top.trim());
    if !git(top, &["status", "--porcelain"])?.trim().is_empty() {
        return Ok(None);
    }
    Ok(Some(git(top, &["rev-parse", "HEAD"])?.trim().to_string()))
}
