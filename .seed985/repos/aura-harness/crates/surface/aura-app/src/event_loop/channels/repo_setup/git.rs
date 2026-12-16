//! The `git` a new channel's repo set-up runs: a closed set of command
//! shapes, each run with a timeout, no prompt and no stdin.
//!
//! This file is a declared §1 exception (docs/invariants.md): the user
//! sets the repo up from the new-channel form before the channel or any
//! of its agents exists, so there is no agent kernel to route it
//! through. It only ever makes a repo where there was none (`init`,
//! `clone` into an empty folder), adds an `origin` where there was none,
//! fetches it, reads, and makes one empty first commit. For a checkout of
//! another repo it also points `origin` at a renamed repo's new URL
//! (`remote set-url`), or switches it to another repo: renames the old
//! `origin` (`remote rename`), renames a local branch in the way
//! (`branch --move`, never `-M`) and checks out the new repo's default
//! branch on a clean tree (`checkout -b`). It never pushes, forces,
//! resets or deletes anything: every commit and remote stays reachable.
//!
//! It runs no program a repository names: hooks, fsmonitor, submodule
//! recursion and the `ext::` transport are off for every command
//! ([`NO_REPO_PROGRAMS`]). On a cloud hub (`docs/aura-in-the-cloud.md`
//! P6a) the clone it makes sits next to the user's keys, and a repo's
//! code must never run there.

use std::path::Path;
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;

/// How long one git command may run before it is killed.
pub(super) const GIT_TIMEOUT: Duration = Duration::from_secs(60);
/// How long a clone may run before it is killed: a big repo takes a
/// while. It runs off the event loop, which goes on meanwhile (see the
/// module doc of `repo_setup`).
pub(super) const CLONE_TIMEOUT: Duration = Duration::from_secs(10 * 60);

/// The message of the first commit of a repo it starts.
pub(super) const INITIAL_COMMIT: &str = "Initial commit";

/// The branch a repo it starts is on.
pub(super) const INITIAL_BRANCH: &str = "main";

/// `-c` settings given before every command, so no hook, fsmonitor,
/// submodule or `ext::` helper a repository's config names ever runs.
const NO_REPO_PROGRAMS: [&str; 8] = [
    "-c",
    "core.hooksPath=/dev/null",
    "-c",
    "core.fsmonitor=false",
    "-c",
    "submodule.recurse=false",
    "-c",
    "protocol.ext.allow=never",
];

/// Why a git command didn't give its output.
#[derive(Debug, thiserror::Error)]
pub(super) enum GitError {
    /// The guard refused the command before it ran.
    #[error("git {command}: refused: not a command the repo set-up runs")]
    Refused { command: String },
    /// It ran past its timeout and was killed.
    #[error("git {command}: timed out after {secs}s")]
    TimedOut { command: String, secs: u64 },
    /// Git couldn't start.
    #[error("git {command}: could not start git: {source}")]
    Start {
        command: String,
        source: std::io::Error,
    },
    /// It exited non-zero.
    #[error("git {command} failed: {stderr}")]
    Failed { command: String, stderr: String },
}

/// What a finished git command printed.
#[derive(Debug, Clone)]
pub(super) struct GitOutput {
    /// Whether it exited 0
    pub(super) ok: bool,
    /// Its standard output, trimmed
    pub(super) stdout: String,
    /// Its standard error, trimmed
    pub(super) stderr: String,
}

/// Whether `url` is a repo address git takes as one and only one
/// argument meaning a repo: not an option, not a remote helper.
fn is_safe_url(url: &str) -> bool {
    !url.is_empty()
        && !url.starts_with('-')
        && !url.contains("::")
        && !url.chars().any(char::is_whitespace)
}

/// Whether `name` is a remote or branch name the set-up passes: plain
/// characters, never read as an option, never climbing out with `..`.
pub(super) fn is_safe_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with(['-', '.', '/'])
        && !name.contains("..")
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_./".contains(&b))
}

/// Whether the guard lets `git <args>` run: only the shapes the repo
/// set-up uses.
pub(super) fn is_allowed(args: &[&str]) -> bool {
    match args {
        ["init", "--quiet", branch] => *branch == format!("--initial-branch={INITIAL_BRANCH}"),
        ["clone", "--quiet", "--", url, "."]
        | ["remote", "add", "origin", url]
        | ["remote", "set-url", "origin", url]
        | ["ls-remote", "--quiet", "--heads", url] => is_safe_url(url),
        ["remote", "rename", "origin", name] => is_safe_name(name) && *name != "origin",
        ["branch", "--move", old, new] => is_safe_name(old) && is_safe_name(new),
        ["show-ref", "--verify", "--quiet", reference] => reference
            .strip_prefix("refs/heads/")
            .is_some_and(is_safe_name),
        ["checkout", "--quiet", "--track", "-b", branch, start] => {
            is_safe_name(branch) && start.strip_prefix("origin/") == Some(*branch)
        }
        ["remote"]
        | ["remote", "get-url", "origin"]
        | ["remote", "set-head", "origin", "--auto"]
        | ["symbolic-ref", "--quiet", "--short", "refs/remotes/origin/HEAD"]
        | ["fetch", "--quiet", "origin"]
        | ["status", "--porcelain", "--untracked-files=normal"]
        | ["rev-parse", "--show-toplevel"]
        | ["rev-parse", "--absolute-git-dir"]
        | ["config", "--get", "user.email"] => true,
        ["commit", "--quiet", "--allow-empty", "-m", message] => *message == INITIAL_COMMIT,
        _ => false,
    }
}

/// Run `git <args>` in `dir` with `env` set, within `timeout`, whatever
/// its exit status.
///
/// # Errors
/// The guard refused it ([`is_allowed`]), git can't start, or it ran out
/// of time (it is killed).
pub(super) async fn run_with(
    dir: &Path,
    args: &[&str],
    env: &[(&str, &str)],
    timeout: Duration,
) -> Result<GitOutput, GitError> {
    let command_name = args.first().copied().unwrap_or_default().to_string();
    if !is_allowed(args) {
        return Err(GitError::Refused {
            command: args.join(" "),
        });
    }
    let mut command = Command::new("git");
    #[cfg(test)]
    crate::test_git::isolate_async(&mut command);
    command
        .args(NO_REPO_PROGRAMS)
        .args(args)
        .current_dir(dir)
        .envs(env.iter().copied())
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .kill_on_drop(true);
    let output = tokio::time::timeout(timeout, command.output())
        .await
        .map_err(|_| GitError::TimedOut {
            command: command_name.clone(),
            secs: timeout.as_secs(),
        })?
        .map_err(|source| GitError::Start {
            command: command_name,
            source,
        })?;
    Ok(GitOutput {
        ok: output.status.success(),
        stdout: String::from_utf8_lossy(&output.stdout).trim().to_string(),
        stderr: String::from_utf8_lossy(&output.stderr).trim().to_string(),
    })
}

/// [`run_with`] with no extra environment and [`GIT_TIMEOUT`].
///
/// # Errors
/// As [`run_with`].
pub(super) async fn run(dir: &Path, args: &[&str]) -> Result<GitOutput, GitError> {
    run_with(dir, args, &[], GIT_TIMEOUT).await
}

/// [`run`], failing on a non-zero exit; returns standard output.
///
/// # Errors
/// As [`run`], or git exited non-zero (its stderr is the reason).
pub(super) async fn ok(dir: &Path, args: &[&str]) -> Result<String, GitError> {
    checked(args, run(dir, args).await?)
}

/// `output` of `git <args>` as its standard output, or why it failed.
///
/// # Errors
/// Git exited non-zero.
pub(super) fn checked(args: &[&str], output: GitOutput) -> Result<String, GitError> {
    if output.ok {
        return Ok(output.stdout);
    }
    Err(GitError::Failed {
        command: args.join(" "),
        stderr: output.stderr,
    })
}

#[cfg(test)]
mod tests {
    use super::is_allowed;

    /// Every command shape the set-up runs.
    const ALLOWED: &[&[&str]] = &[
        &["init", "--quiet", "--initial-branch=main"],
        &["clone", "--quiet", "--", "https://github.com/o/r.git", "."],
        &["remote", "add", "origin", "git@github.com:o/r.git"],
        &["remote", "get-url", "origin"],
        &["fetch", "--quiet", "origin"],
        &["rev-parse", "--show-toplevel"],
        &["config", "--get", "user.email"],
        &["commit", "--quiet", "--allow-empty", "-m", "Initial commit"],
        &["remote"],
        &["remote", "set-url", "origin", "https://github.com/o/r.git"],
        &["remote", "rename", "origin", "zero-id"],
        &["remote", "set-head", "origin", "--auto"],
        &["ls-remote", "--quiet", "--heads", "origin"],
        &["ls-remote", "--quiet", "--heads", "https://github.com/o/r"],
        &["status", "--porcelain", "--untracked-files=normal"],
        &["rev-parse", "--absolute-git-dir"],
        &[
            "symbolic-ref",
            "--quiet",
            "--short",
            "refs/remotes/origin/HEAD",
        ],
        &["show-ref", "--verify", "--quiet", "refs/heads/main"],
        &["branch", "--move", "main", "zero-id-main"],
        &[
            "checkout",
            "--quiet",
            "--track",
            "-b",
            "main",
            "origin/main",
        ],
        &[
            "checkout",
            "--quiet",
            "--track",
            "-b",
            "dev/x",
            "origin/dev/x",
        ],
    ];

    /// Shapes it never runs: pushes, deletes, forces, unsafe names.
    const REFUSED: &[&[&str]] = &[
        &[],
        &["push", "origin", "main"],
        &["init", "--quiet", "--initial-branch=dev"],
        &["clone", "--quiet", "--", "--upload-pack=x", "."],
        &["clone", "--quiet", "--", "ext::sh", "."],
        &["clone", "--quiet", "--", "https://x/r", "/elsewhere"],
        &["remote", "add", "origin", "-x"],
        &["remote", "remove", "origin"],
        &["remote", "set-url", "origin", "ext::sh"],
        &["remote", "rename", "origin", "-f"],
        &["remote", "rename", "origin", "origin"],
        &["remote", "rename", "zero-id", "origin"],
        &["ls-remote", "--quiet", "--heads", "--upload-pack=x"],
        &["fetch", "--quiet", "other"],
        &["config", "user.email", "x@y"],
        &["commit", "--quiet", "--allow-empty", "-m", "other"],
        &["commit", "-a", "-m", "Initial commit"],
        &["reset", "--hard"],
        &["branch", "-M", "main", "old"],
        &["branch", "--move", "main", "-f"],
        &["branch", "--move", "main", "../x"],
        &["branch", "--delete", "main"],
        &["show-ref", "--verify", "--quiet", "refs/tags/v1"],
        &[
            "checkout",
            "--quiet",
            "--track",
            "-b",
            "main",
            "zero-id/main",
        ],
        &["checkout", "--force", "main"],
        &["checkout", "--", "."],
    ];

    #[test]
    fn the_guard_lets_the_set_up_commands_run() {
        for args in ALLOWED {
            assert!(is_allowed(args), "{args:?}");
        }
    }

    #[test]
    fn the_guard_refuses_every_other_command() {
        for args in REFUSED {
            assert!(!is_allowed(args), "{args:?}");
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_hook_in_the_repo_never_runs() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path();
        super::ok(repo, &["init", "--quiet", "--initial-branch=main"])
            .await
            .unwrap();
        let ran = repo.join("hook-ran");
        let hook = repo.join(".git/hooks/pre-commit");
        let script = format!("#!/bin/sh\ntouch '{}'\n", ran.display());
        std::fs::write(&hook, script).unwrap();
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
        super::ok(
            repo,
            &["commit", "--quiet", "--allow-empty", "-m", "Initial commit"],
        )
        .await
        .unwrap();
        assert!(!ran.exists(), "the repo's pre-commit hook ran");
    }
}
