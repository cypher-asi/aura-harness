//! The fallback file: atomic, owner-only writes.

use crate::error::AuthError;
use std::io;
use std::path::{Path, PathBuf};
use tracing::{debug, warn};

/// Compute the sibling tmp-file path used by [`atomic_write_private`].
///
/// We keep the tmp file next to the final path (same directory, same
/// filesystem) so `rename` is a true atomic swap on both POSIX and NTFS.
pub(super) fn tmp_path_for(path: &Path) -> PathBuf {
    let mut name = path
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_default();
    name.push(".tmp");
    path.with_file_name(name)
}

/// Save `contents` to `path` via an atomic tmp+rename dance.
pub(crate) fn save_to_path(path: &Path, contents: &str) -> Result<(), AuthError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| AuthError::CredentialIo {
            path: parent.to_path_buf(),
            source: e,
        })?;
    }

    atomic_write_private(path, contents.as_bytes()).map_err(|e| AuthError::CredentialIo {
        path: path.to_path_buf(),
        source: e,
    })?;

    debug!(?path, "Credentials saved to file (atomic)");
    Ok(())
}

pub(crate) fn load_from_path(path: &Path) -> Option<String> {
    match std::fs::read_to_string(path) {
        Ok(d) => Some(d),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => {
            warn!(?path, error = %e, "Failed to read credentials file");
            None
        }
    }
}

/// Atomically write `bytes` to `path` with restrictive permissions.
///
/// Writes to `<path>.tmp` first (creating it with platform-specific
/// private-file flags), fsyncs the data, then `rename`s the tmp file
/// over the final path. Both POSIX and NTFS guarantee `rename` within
/// a single directory is atomic: a concurrent reader sees either the
/// pre-write file or the post-write file, never a truncated prefix.
///
/// On Unix the tmp file is created `0o600` so even mid-write there is
/// no window during which group/other can read the JWT.
///
/// On Windows the tmp file is opened with `share_mode(0)` which blocks
/// any concurrent `CreateFileW` for the duration of the write, giving
/// the same "no half-written reads" property. Tightening the DACL down
/// to the owning SID requires the `windows` crate (not a current
/// workspace dep) and is tracked as a follow-up — see module docs.
pub(super) fn atomic_write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    use std::io::Write;

    let tmp = tmp_path_for(path);
    // Clear any stale tmp from a previous crashed write so the
    // OpenOptions flags below apply to a fresh inode. `NotFound` is fine.
    match std::fs::remove_file(&tmp) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }

    {
        let mut file = open_private_for_write(&tmp)?;
        file.write_all(bytes)?;
        file.flush()?;
        // Fsync so the rename below can't expose a zero-length file
        // after a power loss on filesystems that reorder metadata.
        file.sync_all()?;
    }

    // rename is atomic on the same filesystem on both POSIX and NTFS
    // (Windows MoveFileExW performs a transacted replace for same-volume
    // targets). If rename fails, the previous file is untouched.
    if let Err(e) = std::fs::rename(&tmp, path) {
        // Best-effort cleanup so we don't leave a dangling tmp file.
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(())
}

#[cfg(unix)]
pub(super) fn open_private_for_write(path: &Path) -> io::Result<std::fs::File> {
    use std::fs::OpenOptions;
    use std::os::unix::fs::OpenOptionsExt;

    OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)
}

#[cfg(windows)]
pub(super) fn open_private_for_write(path: &Path) -> io::Result<std::fs::File> {
    use std::fs::OpenOptions;
    use std::os::windows::fs::OpenOptionsExt;

    // share_mode(0) = FILE_SHARE_NONE: no other handle may open this
    // file while ours is live. This doesn't tighten the DACL (TODO:
    // follow-up w/ `windows` crate to set an owner-only DACL) but it
    // does ensure no concurrent read/write race can expose a truncated
    // JWT during the brief window before rename.
    OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .share_mode(0)
        .open(path)
}

#[cfg(not(any(unix, windows)))]
pub(super) fn open_private_for_write(path: &Path) -> io::Result<std::fs::File> {
    // Unknown target: fall back to plain create+truncate. The outer
    // atomic_write_private still gives us tmp+rename semantics.
    std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(path)
}
