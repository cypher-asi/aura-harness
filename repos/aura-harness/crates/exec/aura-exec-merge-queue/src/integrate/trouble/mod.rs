//! Telling the runner's trouble apart from an entry's fault
//! (`docs/merge-queue-reliability.md`, fix 8).
//!
//! An entry is failed only for what it did: a conflict, a check it
//! breaks, a branch that is gone. When the runner's machine, its tools or
//! the forge can't do the work, the queue holds instead and the entry
//! keeps its place, uncharged:
//!
//! - A git error is read by [`git_trouble`]: network and GitHub errors
//!   (and a remote command's timeout) hold as [`HoldKind::ForgeUnavailable`],
//!   the machine's own (git that won't start, a full disk, a stale lock, a
//!   local timeout) as [`HoldKind::Runner`]. An error it doesn't know
//!   still fails the entry: only listed markers hold, so a new kind of
//!   entry fault can't block the queue.
//! - A fetch that can't find the entry's branch asks the remote again
//!   ([`missing_branch`]); a target branch the remote lacks holds.
//! - A check that fails the way a runner does ([`check_symptom`]: it
//!   couldn't start, exit 127, a linker error, an old rustc, a full disk,
//!   a missing manifest) is settled by `settle_trouble`: once more on a clean
//!   incremental cache, then on the plain target, which decides.
//!
//! A timed-out check is never a symptom: it may be the entry's own hung
//! test, and a hung check isn't run again.

mod fetch;
mod settle;
#[cfg(test)]
mod tests;

pub(super) use settle::{Check, Settled};

use super::Stop;
use crate::checks::CheckFailure;
use crate::report::{Failure, FailureKind, Hold, HoldKind};

/// How long a queue held for its runner's trouble waits before it tries
/// again (sooner when the target moves).
const RUNNER_RETRY: chrono::Duration = chrono::Duration::minutes(10);
/// How long a queue waits before trying an unreachable forge again.
const FORGE_RETRY: chrono::Duration = chrono::Duration::minutes(5);
/// Most characters of output a hold quotes.
const EXCERPT_CHARS: usize = 2_000;

/// Git subcommands that talk to the remote: their timeout is the
/// network's, not the machine's.
const REMOTE_COMMANDS: &[&str] = &["fetch", "push", "ls-remote"];

/// What git says when the network or GitHub failed it.
const FORGE_MARKERS: &[&str] = &[
    "could not resolve host",
    "connection refused",
    "connection reset",
    "connection timed out",
    "failed to connect",
    "early eof",
    "rpc failed",
    "remote end hung up",
    "returned error: 5",
    "internal server error",
    "service unavailable",
    "bad gateway",
    "gnutls_handshake",
    "ssl_read",
    "ssl_connect",
    "ssl certificate",
    "tls handshake",
    "network is unreachable",
];

/// What git says when the runner's machine failed it.
const RUNNER_MARKERS: &[&str] = &[
    "could not start git",
    "no space left on device",
    "disk quota exceeded",
    "read-only file system",
    "cannot allocate memory",
    "out of memory",
    "too many open files",
    ".lock': file exists",
    "is corrupt",
];

/// What a check's output says when the runner, not the code, failed it.
const CHECK_MARKERS: &[(&str, &str)] = &[
    ("undefined hidden symbol", "a stale linker cache"),
    ("linker `", "the linker is missing"),
    ("terminated with signal 9", "the linker was killed"),
    ("requires rustc", "the runner's rustc is too old"),
    ("no space left on device", "the disk is full"),
    ("could not find `cargo.toml`", "a missing manifest"),
    ("failed to load manifest", "a missing manifest"),
];

/// Whose trouble an error is, when it isn't the entry's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Trouble {
    /// The network or GitHub
    Forge,
    /// The runner's machine or tools
    Runner,
}

impl Trouble {
    /// The hold for this trouble, saying `reason`.
    pub(crate) fn hold(self, reason: String) -> Hold {
        match self {
            Self::Forge => forge_hold(reason),
            Self::Runner => runner_hold(reason, None, None),
        }
    }
}

/// Whose trouble git's error `said` for subcommand `command` is; `None`
/// when it may be the entry's.
pub(crate) fn git_trouble(command: &str, said: &str) -> Option<Trouble> {
    let lower = said.to_ascii_lowercase();
    if lower.contains("timed out after") {
        return Some(if REMOTE_COMMANDS.contains(&command) {
            Trouble::Forge
        } else {
            Trouble::Runner
        });
    }
    if FORGE_MARKERS.iter().any(|marker| lower.contains(marker)) {
        return Some(Trouble::Forge);
    }
    RUNNER_MARKERS
        .iter()
        .any(|marker| lower.contains(marker))
        .then_some(Trouble::Runner)
}

/// What about `failure` looks like the runner's trouble, in a few words;
/// `None` when it reads as the check's own verdict.
pub(crate) fn check_symptom(failure: &CheckFailure) -> Option<String> {
    if failure.timed_out {
        return None;
    }
    if !failure.exited {
        return Some("it could not start or be waited for".to_string());
    }
    let lower = failure.reason.to_ascii_lowercase();
    if lower.starts_with("ended with exit 127") {
        return Some("exit 127: a command was not found".to_string());
    }
    CHECK_MARKERS
        .iter()
        .find(|(marker, _)| lower.contains(marker))
        .map(|(_, symptom)| (*symptom).to_string())
}

/// The hold of a queue whose runner can't do the work, held at the
/// target's tip `target_tip` (a new tip ends it early), with what the
/// runner printed.
pub(crate) fn runner_hold(
    reason: String,
    target_tip: Option<String>,
    excerpt: Option<String>,
) -> Hold {
    let now = chrono::Utc::now();
    Hold {
        reason,
        kind: HoldKind::Runner,
        since: now,
        retry_at: now + RUNNER_RETRY,
        target_tip,
        tests: Vec::new(),
        excerpt: excerpt
            .map(|text| last_chars(&text, EXCERPT_CHARS))
            .filter(|text| !text.trim().is_empty()),
        suspects: Vec::new(),
    }
}

/// The hold of a queue that can't reach the forge.
pub(crate) fn forge_hold(reason: String) -> Hold {
    let now = chrono::Utc::now();
    Hold {
        reason,
        kind: HoldKind::ForgeUnavailable,
        since: now,
        retry_at: now + FORGE_RETRY,
        target_tip: None,
        tests: Vec::new(),
        excerpt: None,
        suspects: Vec::new(),
    }
}

/// How a fetch that couldn't find `branch` on `remote` stops, given what
/// `ls-remote` of it listed (`listed`) and what the fetch said (`said`):
/// a branch the remote still lists is the runner's fetch failing, one it
/// doesn't is gone.
pub(super) fn missing_branch(branch: &str, remote: &str, listed: &str, said: &str) -> Stop {
    if listed.trim().is_empty() {
        return Stop::Fail(Box::new(Failure::new(
            FailureKind::Other,
            format!("branch {branch} is gone from {remote}; push it again to retry"),
        )));
    }
    Stop::Hold(Box::new(runner_hold(
        format!("the runner could not fetch {branch}, which {remote} still lists"),
        None,
        Some(said.to_string()),
    )))
}

/// Whether git's fetch error `said` is that `remote_ref` is missing.
pub(crate) fn lacks_ref(said: &str, remote_ref: &str) -> bool {
    said.lines().any(|line| {
        line.contains("couldn't find remote ref") && line.trim_end().ends_with(remote_ref)
    })
}

/// The last `max` characters of `text`.
fn last_chars(text: &str, max: usize) -> String {
    let count = text.chars().count();
    text.chars().skip(count.saturating_sub(max)).collect()
}
