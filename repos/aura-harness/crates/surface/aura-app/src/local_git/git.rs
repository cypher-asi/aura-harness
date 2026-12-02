//! The local git agent's `git`: a closed set of subcommands and an
//! argument guard that refuses everything that could discard, overwrite
//! or force anything, each command run with a timeout and no prompt.
//!
//! This file is a declared §1 exception (docs/invariants.md): it runs in
//! the user's own checkout, but only moves a branch by fast-forward,
//! switches branches only when git itself keeps every local change, and
//! never pushes.

use std::path::Path;
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;

/// How long one git command may run before it is killed.
pub(crate) const GIT_TIMEOUT: Duration = Duration::from_secs(120);

/// The subcommands the local git agent runs. There is no `push`,
/// `reset`, `clean`, `stash`, `checkout`, `branch` or `update-ref`.
pub(crate) const ALLOWED_SUBCOMMANDS: &[&str] = &[
    "fetch",
    "rev-parse",
    "rev-list",
    "merge-base",
    "status",
    "diff",
    "merge",
    "switch",
    "worktree",
    "remote",
];

/// Arguments refused anywhere in a command: forcing, discarding,
/// updating a checked-out branch, merging local changes, deleting, and
/// running another program.
const REFUSED_ARGS: &[&str] = &[
    "-f",
    "-C",
    "-B",
    "-D",
    "-d",
    "-m",
    "-u",
    "--discard-changes",
    "--hard",
    "--update-head-ok",
    "--merge",
    "--orphan",
    "--delete",
    "--prune",
    "--mirror",
];

/// Prefixes of arguments refused anywhere (`--force-with-lease=...`).
const REFUSED_PREFIXES: &[&str] = &["--force", "--upload-pack", "--exec", "--receive-pack"];

/// Why a git command didn't give its output.
#[derive(Debug, thiserror::Error)]
pub(crate) enum GitError {
    /// The guard refused the command before it ran.
    #[error("git {command}: refused: {reason}")]
    Refused { command: String, reason: String },
    /// It ran past [`GIT_TIMEOUT`] and was killed.
    #[error("git {command}: timed out after {secs}s")]
    TimedOut { command: String, secs: u64 },
    /// Git couldn't start.
    #[error("git {command}: could not start git: {source}")]
    Start {
        command: String,
        source: std::io::Error,
    },
    /// It exited non-zero ([`ok`] only).
    #[error("git {command} failed: {stderr}")]
    Failed { command: String, stderr: String },
}

/// What a finished git command printed.
#[derive(Debug, Clone)]
pub(crate) struct GitOutput {
    /// Whether it exited 0
    pub(crate) ok: bool,
    /// Its standard output, trimmed at the end
    pub(crate) stdout: String,
    /// Its standard error, trimmed
    pub(crate) stderr: String,
}

/// Whether the guard lets `git <args>` run; `Err` says why not.
///
/// # Errors
/// The subcommand isn't in [`ALLOWED_SUBCOMMANDS`], an argument forces,
/// discards or deletes, a `merge` isn't `--ff-only`, a `worktree` isn't
/// `list`, a `remote` isn't `get-url`, or a forced (`+`) refspec writes
/// outside `refs/remotes/`.
pub(crate) fn check_args(args: &[&str]) -> Result<(), String> {
    let Some((&subcommand, rest)) = args.split_first() else {
        return Err("no subcommand".to_string());
    };
    if !ALLOWED_SUBCOMMANDS.contains(&subcommand) {
        return Err(format!("`{subcommand}` is not a subcommand it runs"));
    }
    if let Some(arg) = rest.iter().find(|arg| is_refused(arg)) {
        return Err(format!("`{arg}` could discard or force something"));
    }
    match subcommand {
        "merge" if !rest.contains(&"--ff-only") => Err("a merge must be --ff-only".to_string()),
        "worktree" if rest != ["list", "--porcelain"] => {
            Err("only `worktree list --porcelain` runs".to_string())
        }
        "remote" if rest.first() != Some(&"get-url") => {
            Err("only `remote get-url` runs".to_string())
        }
        "fetch" => check_refspecs(rest),
        _ => Ok(()),
    }
}

/// Whether `arg` is refused in any command.
fn is_refused(arg: &str) -> bool {
    REFUSED_ARGS.contains(&arg) || REFUSED_PREFIXES.iter().any(|p| arg.starts_with(p))
}

/// Refuse a forced refspec writing anywhere but a remote-tracking ref.
fn check_refspecs(rest: &[&str]) -> Result<(), String> {
    for spec in rest.iter().filter_map(|arg| arg.strip_prefix('+')) {
        let destination = spec.split_once(':').map_or("", |(_, to)| to);
        if !destination.starts_with("refs/remotes/") {
            return Err(format!(
                "a forced refspec may only write refs/remotes/: +{spec}"
            ));
        }
    }
    Ok(())
}

/// Run `git <args>` in `dir` within [`GIT_TIMEOUT`], whatever its exit
/// status.
///
/// # Errors
/// The guard refused it ([`check_args`]), git can't start, or it ran out
/// of time (it is killed).
pub(crate) async fn run(dir: &Path, args: &[&str]) -> Result<GitOutput, GitError> {
    let command_name = args.first().copied().unwrap_or_default().to_string();
    check_args(args).map_err(|reason| GitError::Refused {
        command: args.join(" "),
        reason,
    })?;
    let mut command = Command::new("git");
    command
        .args(args)
        .current_dir(dir)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .kill_on_drop(true);
    let output = tokio::time::timeout(GIT_TIMEOUT, command.output())
        .await
        .map_err(|_| GitError::TimedOut {
            command: command_name.clone(),
            secs: GIT_TIMEOUT.as_secs(),
        })?
        .map_err(|source| GitError::Start {
            command: command_name,
            source,
        })?;
    Ok(GitOutput {
        ok: output.status.success(),
        stdout: String::from_utf8_lossy(&output.stdout)
            .trim_end()
            .to_string(),
        stderr: String::from_utf8_lossy(&output.stderr).trim().to_string(),
    })
}

/// [`run`], failing on a non-zero exit; returns standard output.
///
/// # Errors
/// As [`run`], or git exited non-zero (its stderr is the reason).
pub(crate) async fn ok(dir: &Path, args: &[&str]) -> Result<String, GitError> {
    let output = run(dir, args).await?;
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
    use super::check_args;

    #[test]
    fn the_guard_lets_the_safe_commands_run() {
        let allowed: &[&[&str]] = &[
            &[
                "fetch",
                "--no-tags",
                "origin",
                "+refs/heads/main:refs/remotes/origin/main",
            ],
            &["fetch", ".", "refs/remotes/origin/main:refs/heads/main"],
            &["merge", "--ff-only", "refs/remotes/origin/main"],
            &["switch", "-c", "aura/x", "--track", "origin/aura/x"],
            &["switch", "main"],
            &["worktree", "list", "--porcelain"],
            &["remote", "get-url", "origin"],
            &["status", "--porcelain", "-z"],
        ];
        for args in allowed {
            assert_eq!(check_args(args), Ok(()), "{args:?}");
        }
    }

    #[test]
    fn the_guard_refuses_forcing_and_discarding() {
        let refused: &[&[&str]] = &[
            &["push", "origin", "main"],
            &["reset", "--hard", "origin/main"],
            &["clean", "-fdx"],
            &["stash"],
            &["checkout", "main"],
            &["switch", "-f", "main"],
            &["switch", "--force", "main"],
            &["switch", "--discard-changes", "main"],
            &["switch", "-C", "main", "origin/main"],
            &["switch", "--merge", "main"],
            &["merge", "origin/main"],
            &["merge", "--ff-only", "-m", "x", "origin/main"],
            &["fetch", "origin", "+refs/heads/main:refs/heads/main"],
            &["fetch", "--update-head-ok", "origin", "main:main"],
            &["fetch", "--force", "origin"],
            &["fetch", "--upload-pack=evil", "origin"],
            &["worktree", "remove", "x"],
            &["worktree", "add", "x"],
            &["remote", "set-url", "origin", "x"],
            &[],
        ];
        for args in refused {
            assert!(check_args(args).is_err(), "{args:?}");
        }
    }
}
