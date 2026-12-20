//! The queue's `git`: a closed set of subcommands, each run with a
//! timeout and no terminal prompt.
//!
//! This is a declared exception to the "every mutating git subprocess goes
//! through the `GitExecutor`" rule (docs/invariants.md §1): the queue
//! integrates pushes the executor already made, in a worktree of its own,
//! and lands them on the target branch. It never touches an agent's
//! workspace.

use crate::credentials::Login;
use crate::error::QueueError;
use aura_core_types::commit_credit::GitPerson;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;

/// The subcommands the queue runs. `merge` merges an entry in the
/// queue's worktree, or fast-forwards a clean checkout of the target
/// branch; `push` never forces the target (it deletes a merged PR's
/// branch only with a lease on the merged commit); `show` reads the
/// target's config file; `ls-remote` reads the remote target's tip and
/// `log` a PR's commit subjects.
/// `checkout-index`, `merge-file`, `add` and `commit` only settle a merge
/// of the queue's own that conflicted in generated files
/// ([`crate::resolve`]); `commit-tree` then writes every merge the queue
/// lands from its tree, the same way on every run (`integrate/stamp.rs`).
/// `mktree` and `commit-tree` make the landing
/// lease's commits, which `push` moves `refs/aura-queue/lease` to with a
/// compare-and-swap ([`crate::lease`]), and the start commit
/// ([`crate::start_commit`]). `merge-tree` dry-runs an entry's
/// merge to warn of a conflict early ([`crate::conflict_probe`]).
/// `config`, `symbolic-ref` and `check-ref-format` read and write the
/// channel's target setting and read the remote's default branch
/// ([`crate::target`]); `remote set-head` learns it. `clone` makes the
/// check jail's source copy of the repository (`checks::jail`).
pub const ALLOWED_SUBCOMMANDS: &[&str] = &[
    "fetch",
    "worktree",
    "checkout",
    "reset",
    "clean",
    "show",
    "merge-base",
    "rev-parse",
    "rev-list",
    "ls-remote",
    "remote",
    "log",
    "diff",
    "status",
    "push",
    "update-ref",
    "merge",
    "checkout-index",
    "merge-file",
    "merge-tree",
    "mv",
    "ls-files",
    "ls-tree",
    "add",
    "commit",
    "mktree",
    "commit-tree",
    "config",
    "symbolic-ref",
    "check-ref-format",
    "clone",
];

/// What every queue `fetch` passes first. `--refmap=` stops git from also
/// updating the remote-tracking ref (`refs/remotes/<remote>/<branch>`) of
/// each branch it fetches: the queue only writes its private
/// `refs/aura-queue/*` refs. Without it, two queue fetches of one branch
/// at once (the processor's and an overlap scan's) race for that ref's
/// lock, and the loser fails ("cannot lock ref").
pub const FETCH_ARGS: [&str; 3] = ["fetch", "--no-tags", "--refmap="];

/// Committer of the queue's merge commits, and their author unless the
/// entry's credit names one ([`run_as`]).
const COMMITTER_NAME: &str = "aura merge queue";
const COMMITTER_EMAIL: &str = "merge-queue@aura.local";

/// What a finished git command printed.
#[derive(Debug, Clone)]
pub struct GitOutput {
    /// Whether it exited 0
    pub ok: bool,
    /// Its standard output, trimmed
    pub stdout: String,
    /// Its standard error, trimmed
    pub stderr: String,
}

/// Run `git <args>` in `dir` within `timeout`, whatever its exit status.
///
/// # Errors
/// The subcommand isn't allowed, git can't start, or it ran past
/// `timeout` (it is killed).
pub async fn run(dir: &Path, args: &[&str], timeout: Duration) -> Result<GitOutput, QueueError> {
    run_as(dir, args, timeout, None).await
}

/// [`run`] with `author` as the author of any commit it makes, instead
/// of the queue; the queue stays the committer.
///
/// # Errors
/// As [`run`].
pub async fn run_as(
    dir: &Path,
    args: &[&str],
    timeout: Duration,
    author: Option<&GitPerson>,
) -> Result<GitOutput, QueueError> {
    let options = Options {
        author,
        ..Options::default()
    };
    run_with(dir, args, timeout, options).await
}

/// How [`run_with`] runs a command beyond its arguments.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Options<'a> {
    /// The author of any commit it makes, instead of the queue
    pub author: Option<&'a GitPerson>,
    /// The GitHub login it authenticates with, instead of git's own
    /// credential helpers ([`crate::credentials`])
    pub login: Option<&'a Login>,
    /// Variables set last, over the queue's own
    /// ([`crate::GitIntegrator::with_git_env`])
    pub env: &'a [(String, String)],
}

/// [`run`] as `options` say. With a login, git asks the queue's helper
/// alone for credentials, and its output has the token replaced.
///
/// # Errors
/// As [`run`].
pub(crate) async fn run_with(
    dir: &Path,
    args: &[&str],
    timeout: Duration,
    options: Options<'_>,
) -> Result<GitOutput, QueueError> {
    let subcommand = allowed(args)?;
    let mut command = git_command(dir, args, options);
    let output = tokio::time::timeout(timeout, command.output())
        .await
        .map_err(|_| QueueError::Git {
            command: subcommand.to_string(),
            reason: format!("timed out after {}s", timeout.as_secs()),
        })?
        .map_err(|e| QueueError::Git {
            command: subcommand.to_string(),
            reason: format!("could not start git: {e}"),
        })?;
    let text = |bytes: &[u8]| {
        let text = String::from_utf8_lossy(bytes).trim().to_string();
        match options.login {
            Some(login) => login.redact(text),
            None => text,
        }
    };
    Ok(GitOutput {
        ok: output.status.success(),
        stdout: text(&output.stdout),
        stderr: text(&output.stderr),
    })
}

/// `git <args>` in `dir`, never prompting, as `options` say: the
/// queue's committer, the author, and the login's helper and token.
/// Killed when its future is dropped (a timeout).
fn git_command(dir: &Path, args: &[&str], options: Options<'_>) -> Command {
    let mut command = Command::from(std_command(dir, args, options));
    command.kill_on_drop(true);
    command
}

/// The one place the queue builds a `git` process, for [`git_command`]
/// and [`ok_blocking`] alike.
fn std_command(dir: &Path, args: &[&str], options: Options<'_>) -> std::process::Command {
    let author = options.author;
    let mut command = std::process::Command::new("git");
    for (key, value) in crate::MERGE_ACROSS_MOVES {
        command.arg("-c").arg(format!("{key}={value}"));
    }
    if let Some(login) = options.login {
        for setting in login.config() {
            command.arg("-c").arg(setting);
        }
        let (name, token) = login.env();
        command.env(name, token);
    }
    command
        .args(args)
        .current_dir(dir)
        .env("GIT_TERMINAL_PROMPT", "0")
        // Empty, so git runs no askpass program either (it would before
        // `core.askPass` and `SSH_ASKPASS`): one from the user's session
        // that never answers held a push until its timeout.
        .env("GIT_ASKPASS", "")
        .env("GIT_COMMITTER_NAME", COMMITTER_NAME)
        .env("GIT_COMMITTER_EMAIL", COMMITTER_EMAIL)
        .env(
            "GIT_AUTHOR_NAME",
            author.map_or(COMMITTER_NAME, |author| author.name.as_str()),
        )
        .env(
            "GIT_AUTHOR_EMAIL",
            author.map_or(COMMITTER_EMAIL, |author| author.email.as_str()),
        )
        .envs(options.env.iter().map(|(key, value)| (key, value)))
        .stdin(Stdio::null());
    command
}

/// [`ok`], blocking and with `env` set last: for callers on a blocking
/// thread. It has no timeout, so it is only for local plumbing that reads
/// nothing from a remote or a terminal (`mktree` with empty stdin,
/// `commit-tree`).
///
/// # Errors
/// The subcommand isn't allowed, git can't start, or it exited non-zero
/// (its stderr is the reason).
pub(crate) fn ok_blocking(
    dir: &Path,
    args: &[&str],
    env: &[(String, String)],
) -> Result<String, QueueError> {
    let subcommand = allowed(args)?;
    let options = Options {
        env,
        ..Options::default()
    };
    let output = std_command(dir, args, options)
        .output()
        .map_err(|e| QueueError::Git {
            command: subcommand.to_string(),
            reason: format!("could not start git: {e}"),
        })?;
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if output.status.success() {
        return Ok(stdout);
    }
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    Err(QueueError::Git {
        command: subcommand.to_string(),
        reason: if stderr.is_empty() { stdout } else { stderr },
    })
}

/// `args`' subcommand, when it is one the queue runs
/// ([`ALLOWED_SUBCOMMANDS`]).
fn allowed<'a>(args: &[&'a str]) -> Result<&'a str, QueueError> {
    let subcommand = args.first().copied().unwrap_or_default();
    if ALLOWED_SUBCOMMANDS.contains(&subcommand) {
        return Ok(subcommand);
    }
    Err(QueueError::Git {
        command: subcommand.to_string(),
        reason: "not a subcommand the merge queue runs".to_string(),
    })
}

/// [`run`], failing on a non-zero exit; returns standard output.
///
/// # Errors
/// As [`run`], or git exited non-zero (its stderr is the reason).
pub async fn ok(dir: &Path, args: &[&str], timeout: Duration) -> Result<String, QueueError> {
    ok_with(dir, args, timeout, Options::default()).await
}

/// [`ok`] as `options` say ([`run_with`]).
///
/// # Errors
/// As [`ok`].
pub(crate) async fn ok_with(
    dir: &Path,
    args: &[&str],
    timeout: Duration,
    options: Options<'_>,
) -> Result<String, QueueError> {
    let output = run_with(dir, args, timeout, options).await?;
    checked(args, output)
}

/// `output`'s standard output when git exited 0, else its failure.
pub(crate) fn checked(args: &[&str], output: GitOutput) -> Result<String, QueueError> {
    if output.ok {
        return Ok(output.stdout);
    }
    Err(QueueError::Git {
        command: args.first().copied().unwrap_or_default().to_string(),
        reason: if output.stderr.is_empty() {
            output.stdout
        } else {
            output.stderr
        },
    })
}

/// Whether `sha` is a commit the queue made: its committer is the queue
/// ([`COMMITTER_EMAIL`]), as for every merge commit it makes. False for
/// anything that isn't a full or short hex id, a commit `dir`'s
/// repository doesn't have, or a git error.
pub(crate) async fn made_by_queue(dir: &Path, sha: &str, timeout: Duration) -> bool {
    let is_id = (4..=64).contains(&sha.len()) && sha.chars().all(|c| c.is_ascii_hexdigit());
    if !is_id {
        return false;
    }
    let commit = format!("{sha}^{{commit}}");
    match run(dir, &["log", "-1", "--format=%ce", &commit, "--"], timeout).await {
        Ok(out) => out.ok && out.stdout == COMMITTER_EMAIL,
        Err(_) => false,
    }
}

/// The commit of `tip`'s first-parent history that brought `head` onto
/// it: the merge that took it in, or `head` itself when it came by a
/// fast-forward. The caller knows `tip` holds `head`
/// ([`crate::Integrator::landed`]). `None` when git can't tell (a commit
/// it lacks).
pub(crate) async fn landing_commit(
    dir: &Path,
    head: &str,
    tip: &str,
    timeout: Duration,
) -> Option<String> {
    let range = format!("{head}..{tip}");
    let listed = ok(
        dir,
        &["rev-list", "--first-parent", "--ancestry-path", &range],
        timeout,
    )
    .await
    .ok()?;
    let Some(oldest) = listed.lines().last().map(str::trim) else {
        return ok(dir, &["rev-parse", head], timeout).await.ok();
    };
    // A head that is itself on the first-parent line came by a
    // fast-forward: the oldest commit after it is only its child.
    let parent = ok(dir, &["rev-parse", &format!("{oldest}^1")], timeout)
        .await
        .ok()?;
    let head = ok(dir, &["rev-parse", head], timeout).await.ok()?;
    Some(if parent == head {
        head
    } else {
        oldest.to_string()
    })
}

/// Where `dir`'s repository keeps what all its worktrees share (its
/// common git dir), absolute.
///
/// # Errors
/// `dir` is not in a git repository.
pub async fn common_dir(dir: &Path, timeout: Duration) -> Result<std::path::PathBuf, QueueError> {
    let out = run(
        dir,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
        timeout,
    )
    .await?;
    if !out.ok || out.stdout.is_empty() {
        return Err(QueueError::NotARepo(dir.display().to_string()));
    }
    Ok(std::path::PathBuf::from(out.stdout))
}

/// The top of the main worktree of `dir`'s repository: the parent of its
/// common git dir for an ordinary repo.
///
/// # Errors
/// `dir` is not in a git repository.
pub async fn main_top(dir: &Path, timeout: Duration) -> Result<std::path::PathBuf, QueueError> {
    let common = common_dir(dir, timeout).await?;
    match common.parent() {
        Some(parent) if common.file_name().is_some_and(|name| name == ".git") => {
            Ok(parent.to_path_buf())
        }
        _ => Ok(dir.to_path_buf()),
    }
}

#[cfg(test)]
mod tests;
