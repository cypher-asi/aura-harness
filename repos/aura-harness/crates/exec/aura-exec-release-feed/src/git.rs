//! Running `git` with a time limit and a cap on what it prints.

use std::path::Path;
use std::process::Stdio;
use std::time::Duration;
use tokio::io::AsyncReadExt;
use tokio::process::Command;

/// The subcommands the release feed runs: reads, and `fetch` of the
/// target into its private ref (`ReleaseFeed::fetch_target`). Anything
/// else is refused before git starts.
pub(crate) const ALLOWED_SUBCOMMANDS: &[&str] =
    &["log", "show", "diff", "rev-list", "cat-file", "fetch"];

/// Most bytes of a command's output kept; the rest is read and dropped.
pub(crate) const MAX_OUTPUT: usize = 1 << 20;

/// Why a git command failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum GitError {
    /// It could not be started.
    #[error("git {command}: {reason}")]
    Spawn {
        /// Its subcommand
        command: String,
        /// Why
        reason: String,
    },
    /// It ran past its time limit and was killed.
    #[error("git {command} took longer than {secs} s")]
    TimedOut {
        /// Its subcommand
        command: String,
        /// The limit
        secs: u64,
    },
    /// It exited with a failure.
    #[error("git {command} failed: {stderr}")]
    Failed {
        /// Its subcommand
        command: String,
        /// The start of what it printed to stderr
        stderr: String,
    },
}

/// The standard output of `git args` run in `top`, as text, cut to
/// [`MAX_OUTPUT`] bytes.
///
/// # Errors
/// It couldn't start, ran past `limit` or failed.
pub(crate) async fn run(top: &Path, args: &[&str], limit: Duration) -> Result<String, GitError> {
    let command = args.first().copied().unwrap_or_default().to_string();
    if !ALLOWED_SUBCOMMANDS.contains(&command.as_str()) {
        return Err(GitError::Spawn {
            command,
            reason: "not a subcommand the release feed runs".to_string(),
        });
    }
    // Agents can write the repository's `.git`: a fetch would run its
    // `reference-transaction` hook here.
    let mut child = Command::new("git")
        .args(["-c", "core.fsmonitor=false"])
        .args(["-c", "core.hooksPath=/dev/null"])
        .args(args)
        .current_dir(top)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|error| GitError::Spawn {
            command: command.clone(),
            reason: error.to_string(),
        })?;
    let (Some(mut stdout), Some(mut stderr)) = (child.stdout.take(), child.stderr.take()) else {
        return Err(GitError::Spawn {
            command,
            reason: "no output pipes".to_string(),
        });
    };
    let finished = async {
        let (out, err) = tokio::join!(read_capped(&mut stdout), read_capped(&mut stderr));
        (child.wait().await, out, err)
    };
    let Ok((status, out, err)) = tokio::time::timeout(limit, finished).await else {
        return Err(GitError::TimedOut {
            command,
            secs: limit.as_secs(),
        });
    };
    let succeeded = status.is_ok_and(|status| status.success());
    if !succeeded {
        let stderr: String = String::from_utf8_lossy(&err).chars().take(400).collect();
        return Err(GitError::Failed {
            command,
            stderr: stderr.trim().to_string(),
        });
    }
    Ok(String::from_utf8_lossy(&out).into_owned())
}

/// Everything `pipe` gives, keeping the first [`MAX_OUTPUT`] bytes.
async fn read_capped(pipe: &mut (impl AsyncReadExt + Unpin)) -> Vec<u8> {
    let mut kept = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        match pipe.read(&mut chunk).await {
            Ok(0) | Err(_) => return kept,
            Ok(n) => {
                let room = MAX_OUTPUT.saturating_sub(kept.len());
                kept.extend_from_slice(chunk.get(..n.min(room)).unwrap_or_default());
            }
        }
    }
}
