//! Errors of the merge queue.

use std::path::Path;
use thiserror::Error;

/// Why a queue operation failed.
#[derive(Debug, Error)]
pub enum QueueError {
    /// A file or directory of the queue couldn't be read or written.
    #[error("{path}: {source}")]
    Io {
        /// What was being read or written
        path: String,
        /// The underlying error
        source: std::io::Error,
    },
    /// The queue couldn't be encoded or decoded.
    #[error("merge queue file: {0}")]
    Corrupt(String),
    /// The queue's config couldn't be read.
    #[error("merge queue config {path}: {reason}")]
    Config {
        /// The config file
        path: String,
        /// What is wrong with it
        reason: String,
    },
    /// A runner cannot establish that the intended remote is its pinned
    /// repository, and why: a GitHub lookup that failed (an expired
    /// token, the network) or an ID that differs. Not the entry's fault:
    /// the queue holds and tries again.
    #[error("could not verify the runner's push destination against its repository ID: {0}")]
    UnverifiedDestination(String),
    /// An explicit lease transfer or standby would violate its fence.
    #[error("landing lease: {0}")]
    Lease(String),
    /// A `git` command failed or isn't allowed.
    #[error("git {command}: {reason}")]
    Git {
        /// The command, without its arguments' contents beyond the subcommand
        command: String,
        /// What went wrong (stderr, exit status or timeout)
        reason: String,
    },
    /// The folder is not in a git repository.
    #[error("{0} is not in a git repository")]
    NotARepo(String),
    /// A run stayed in one step past its limit and was cut off; its
    /// entries go back in their place.
    #[error("the merge queue's run was cut off: {0}")]
    Stalled(String),
    /// Something the queue waits for took longer than its limit.
    #[error("{what} took longer than {}s", after.as_secs())]
    TimedOut {
        /// What timed out
        what: String,
        /// The limit it hit
        after: std::time::Duration,
    },
}

impl QueueError {
    pub(crate) fn io(path: &Path, source: std::io::Error) -> Self {
        Self::Io {
            path: path.display().to_string(),
            source,
        }
    }
}
