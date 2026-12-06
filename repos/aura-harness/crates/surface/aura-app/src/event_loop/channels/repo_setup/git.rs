//! The `git` a new channel's repo set-up runs: a closed set of command
//! shapes, each run with a timeout, no prompt and no stdin.
//!
//! This file is a declared §1 exception (docs/invariants.md): the user
//! sets the repo up from the new-channel form before the channel or any
//! of its agents exists, so there is no agent kernel to route it
//! through. It only ever makes a repo where there was none (`init`,
//! `clone` into an empty folder), adds an `origin` where there was none,
//! fetches it, reads, and makes one empty first commit. It never pushes,
//! forces, resets or deletes anything.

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

/// Whether the guard lets `git <args>` run: only the shapes the repo
/// set-up uses.
pub(super) fn is_allowed(args: &[&str]) -> bool {
    match args {
        ["init", "--quiet", branch] => *branch == format!("--initial-branch={INITIAL_BRANCH}"),
        ["clone", "--quiet", "--", url, "."] | ["remote", "add", "origin", url] => is_safe_url(url),
        ["remote", "get-url", "origin"]
        | ["fetch", "--quiet", "origin"]
        | ["rev-parse", "--show-toplevel"]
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
    command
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

    #[test]
    fn the_guard_lets_only_the_set_up_commands_run() {
        let allowed: &[&[&str]] = &[
            &["init", "--quiet", "--initial-branch=main"],
            &["clone", "--quiet", "--", "https://github.com/o/r.git", "."],
            &["remote", "add", "origin", "git@github.com:o/r.git"],
            &["remote", "get-url", "origin"],
            &["fetch", "--quiet", "origin"],
            &["rev-parse", "--show-toplevel"],
            &["config", "--get", "user.email"],
            &["commit", "--quiet", "--allow-empty", "-m", "Initial commit"],
        ];
        for args in allowed {
            assert!(is_allowed(args), "{args:?}");
        }
        let refused: &[&[&str]] = &[
            &[],
            &["push", "origin", "main"],
            &["init", "--quiet", "--initial-branch=dev"],
            &["clone", "--quiet", "--", "--upload-pack=x", "."],
            &["clone", "--quiet", "--", "ext::sh", "."],
            &["clone", "--quiet", "--", "https://x/r", "/elsewhere"],
            &["remote", "add", "origin", "-x"],
            &["remote", "remove", "origin"],
            &["fetch", "--quiet", "other"],
            &["config", "user.email", "x@y"],
            &["commit", "--quiet", "--allow-empty", "-m", "other"],
            &["commit", "-a", "-m", "Initial commit"],
            &["reset", "--hard"],
        ];
        for args in refused {
            assert!(!is_allowed(args), "{args:?}");
        }
    }
}
