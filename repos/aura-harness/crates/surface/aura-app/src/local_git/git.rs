//! The local git agent's `git`: a closed set of subcommands and an
//! argument guard that refuses everything that could discard, overwrite
//! or force anything, each command run with a timeout and no prompt.
//!
//! This file is a declared §1 exception (docs/invariants.md): it runs in
//! the user's own checkout, but only moves a branch by fast-forward or,
//! for a diverged target, after its commits are kept on a branch of
//! their own; switches branches only when git itself keeps every local
//! change; deletes only member branches whose every commit another ref
//! holds; and never pushes.

use std::path::Path;
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;

/// How long one git command may run before it is killed.
pub(crate) const GIT_TIMEOUT: Duration = Duration::from_secs(120);

/// The subcommands the local git agent runs. There is no `push`,
/// `clean` or `checkout`; `branch`, `reset` and `update-ref`
/// run only in the shapes [`check_writes`] lets through.
pub(crate) const ALLOWED_SUBCOMMANDS: &[&str] = &[
    "ls-files",
    "stash",
    "restore",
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
    "for-each-ref",
    "branch",
    "reset",
    "update-ref",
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
/// The subcommand isn't in [`ALLOWED_SUBCOMMANDS`], a `branch`, `reset`
/// or `update-ref` isn't a shape [`check_writes`] takes, an argument
/// forces, discards or deletes, a `merge` isn't `--ff-only`, a `worktree`
/// isn't `list` or `prune`, a `remote` isn't `get-url`, or a forced (`+`)
/// refspec writes outside `refs/remotes/`.
pub(crate) fn check_args(args: &[&str]) -> Result<(), String> {
    let Some((&subcommand, rest)) = args.split_first() else {
        return Err("no subcommand".to_string());
    };
    if !ALLOWED_SUBCOMMANDS.contains(&subcommand) {
        return Err(format!("`{subcommand}` is not a subcommand it runs"));
    }
    if subcommand == "restore" {
        return super::stash::check_cleanup(rest);
    }
    if subcommand == "stash" {
        return super::stash::check_command(rest);
    }
    if subcommand == "ls-files" {
        return match rest {
            ["--unmerged", "-z"] => Ok(()),
            ["-v", "--stage", "-z", "--", path] if super::stash::valid_path(path) => Ok(()),
            _ => Err("expected one literal index path".into()),
        };
    }
    if matches!(subcommand, "branch" | "reset" | "update-ref") {
        return check_writes(subcommand, rest);
    }
    if let Some(arg) = rest.iter().find(|arg| is_refused(arg)) {
        return Err(format!("`{arg}` could discard or force something"));
    }
    match subcommand {
        "merge" if !rest.contains(&"--ff-only") => Err("a merge must be --ff-only".to_string()),
        "worktree" if rest != ["list", "--porcelain"] && rest != ["prune"] => {
            Err("only `worktree list --porcelain` and `worktree prune` run".to_string())
        }
        "remote" if rest.first() != Some(&"get-url") => {
            Err("only `remote get-url` runs".to_string())
        }
        "fetch" => check_refspecs(rest),
        _ => Ok(()),
    }
}

/// The only shapes of the commands that write refs:
///
/// - `branch --no-track <name> <commit id>`: a new branch at a full
///   commit id (git refuses a name that exists, as there is no `-f`);
/// - `branch -D -- <member branch>...`: deleting member branches only
///   ([`super::sweep::is_member_branch`]), the sweep having checked that
///   another ref holds each of their commits;
/// - `reset --quiet --keep <commit id>`: git refuses it rather than drop
///   an uncommitted change;
/// - `update-ref refs/heads/<branch> <new id> <old id>`: only from the
///   tip it was read at.
fn check_writes(subcommand: &str, rest: &[&str]) -> Result<(), String> {
    let fine = match (subcommand, rest) {
        ("branch", ["--no-track", name, id]) => {
            super::review::valid_branch(name).is_ok() && is_object_id(id)
        }
        ("branch", ["-D", "--", names @ ..]) => {
            !names.is_empty()
                && names
                    .iter()
                    .all(|name| super::sweep::is_member_branch(name))
        }
        ("reset", ["--quiet", "--keep", id]) => is_object_id(id),
        ("update-ref", [reference, new, old]) => {
            reference
                .strip_prefix("refs/heads/")
                .is_some_and(|name| super::review::valid_branch(name).is_ok())
                && is_object_id(new)
                && is_object_id(old)
        }
        _ => false,
    };
    if fine {
        Ok(())
    } else {
        Err(format!(
            "`{subcommand} {}` is not a shape it runs",
            rest.join(" ")
        ))
    }
}

/// Whether `id` is a full commit id (40 or 64 lower-case hex digits).
pub(super) fn is_object_id(id: &str) -> bool {
    matches!(id.len(), 40 | 64) && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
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
    check_args(args).map_err(|reason| GitError::Refused {
        command: args.join(" "),
        reason,
    })?;
    execute(dir, args, None).await
}

/// Private-index plumbing cannot run through the general argument guard.
/// In particular `add`, `read-tree` and `update-index` never see the real index.
pub(super) async fn snapshot(dir: &Path, index: &Path, args: &[&str]) -> Result<String, String> {
    super::stash::check_private_command(args)?;
    let out = execute(dir, args, Some(index))
        .await
        .map_err(|e| e.to_string())?;
    if out.ok {
        Ok(out.stdout)
    } else {
        Err(format!("git {}: {}", args[0], out.stderr))
    }
}

async fn execute(dir: &Path, args: &[&str], index: Option<&Path>) -> Result<GitOutput, GitError> {
    let command_name = args.first().copied().unwrap_or_default().to_string();
    // Let status refresh clean index stat entries. Without that refresh,
    // reset --keep can refuse a byte-identical file restored by task repair.
    let mut command = Command::new("git");
    #[cfg(test)]
    crate::test_git::isolate_async(&mut command);
    if let Some(index) = index {
        command.env("GIT_INDEX_FILE", index);
    }
    command
        .args(args)
        .current_dir(dir)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env(
            "GIT_OPTIONAL_LOCKS",
            if args.first() == Some(&"status") {
                "1"
            } else {
                "0"
            },
        )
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
            &["worktree", "prune"],
            &["remote", "get-url", "origin"],
            &["status", "--porcelain", "-z"],
            &["for-each-ref", "--format=%(objectname) %(refname)"],
            &["branch", "--no-track", "aura/recovered-main-0123abcd", ID],
            &[
                "branch",
                "-D",
                "--",
                "aura/reviewer-0123abcd",
                "aura/agent-89abcdef",
            ],
            &["reset", "--quiet", "--keep", ID],
            &["update-ref", "refs/heads/main", ID, OLD],
        ];
        for args in allowed {
            assert_eq!(check_args(args), Ok(()), "{args:?}");
        }
    }

    const ID: &str = "0123456789abcdef0123456789abcdef01234567";
    const OLD: &str = "89abcdef0123456789abcdef0123456789abcdef";

    #[test]
    fn the_guard_takes_ref_writes_only_in_their_shapes() {
        let refused: &[&[&str]] = &[
            &["branch", "-D", "--", "main"],
            &["branch", "-D", "--", "aura/fix-login-rus220"],
            &["branch", "-D", "--", "aura/reviewer-0123abcd", "main"],
            &["branch", "-D", "--"],
            &["branch", "-D", "aura/reviewer-0123abcd"],
            &["branch", "-f", "main", ID],
            &["branch", "--no-track", "main", "origin/main"],
            &["branch", "--no-track", "-f", ID],
            &["reset", "--hard", ID],
            &["reset", "--quiet", "--keep", "origin/main"],
            &["reset", "--quiet", "--merge", ID],
            &["update-ref", "-d", "refs/heads/main"],
            &["update-ref", "refs/heads/main", ID],
            &["update-ref", "refs/remotes/origin/main", ID, OLD],
            &["update-ref", "refs/heads/main", "origin/main", OLD],
        ];
        for args in refused {
            assert!(check_args(args).is_err(), "{args:?}");
        }
    }

    #[test]
    fn the_guard_refuses_forcing_and_discarding() {
        let refused: &[&[&str]] = &[
            &["push", "origin", "main"],
            &["reset", "--hard", "origin/main"],
            &["clean", "-fdx"],
            &["stash"],
            &["stash", "store", "-m", "arbitrary", ID],
            &[
                "restore",
                "--source",
                ID,
                "--staged",
                "--worktree",
                "--",
                ".",
            ],
            &[
                "restore",
                "--source",
                "main",
                "--staged",
                "--worktree",
                "--",
                "file",
            ],
            &["restore", "--worktree", "--", "file"],
            &["read-tree", ID],
            &["add", "-u", "--", "file"],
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
