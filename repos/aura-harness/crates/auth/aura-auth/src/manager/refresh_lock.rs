//! The lock one link's refresh takes across processes.
//!
//! Claude (and ChatGPT) refresh tokens rotate: a refresh spends the one
//! it sends and grants a new one. A spent refresh token sent again is a
//! reuse, and the provider revokes the whole grant, the new access token
//! included. Every aura process (the terminal, the desktop app, `aura -p`,
//! each cloud hub) keeps its own [`AuthManager`](super::AuthManager) over
//! the same vault, so two of them finding a token due at once would both
//! refresh with the same refresh token. This lock, an OS file lock per
//! link under the vault root, lets one refresh at a time; the next reads
//! what it kept.
//!
//! The lock is released when its guard drops or its process dies.

use aura_exec_merge_queue::FileLock;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Longest a refresh waits for another process's refresh of the same
/// link: a token request's own timeout, with room to spare.
pub(super) const REFRESH_LOCK_WAIT: Duration = Duration::from_secs(45);

/// The lock file of link `link_id` under the vault `root`. Link ids are
/// generated (`uuid`); anything else in one is replaced, so the name
/// stays a plain file in the folder.
pub(super) fn lock_path(root: &Path, link_id: &str) -> PathBuf {
    let name: String = link_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    root.join("auth").join("locks").join(format!("{name}.lock"))
}

/// Take `path`'s lock, waiting up to `wait` for another holder, off the
/// async runtime.
///
/// # Errors
/// Still held after `wait`, or it can't be taken; the message says which.
pub(super) async fn lock(path: PathBuf, wait: Duration) -> Result<FileLock, String> {
    tokio::task::spawn_blocking(move || FileLock::exclusive(&path, wait).map_err(|e| e.to_string()))
        .await
        .map_err(|e| format!("the refresh lock task failed: {e}"))?
}
