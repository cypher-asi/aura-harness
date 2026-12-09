//! Atomic writes, as textcat's `atomic.rs` does them: the bytes go to a
//! temp file beside the note, are synced, then renamed over it, so a
//! crash or a failed write leaves the old file whole. Temp files are
//! named `.aura-notes-*`; the watcher and the tree skip them, and
//! textcat's `.textcat-*` ones.

use crate::error::{io, Result};
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// The prefix of Notes' temp files.
pub const TEMP_PREFIX: &str = ".aura-notes-";
/// The prefix of textcat's temp files.
pub const TEXTCAT_TEMP_PREFIX: &str = ".textcat-";

/// Whether `name` is a temp file of Notes or textcat.
#[must_use]
pub fn is_temp_name(name: &str) -> bool {
    name.starts_with(TEMP_PREFIX) || name.starts_with(TEXTCAT_TEMP_PREFIX)
}

/// A step of a write, for tests that fail one.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// After the temp file holds the bytes, before it is synced
    Written,
    /// After it is synced, before the rename
    Synced,
}

/// Write `bytes` to `path` atomically.
///
/// # Errors
/// IO failures; the file at `path` is then as it was, and no temp file is
/// left.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    write_atomic_with(path, bytes, |_| Ok(()))
}

/// [`write_atomic`], calling `fault` at each [`Step`] so a test can fail
/// it there.
#[doc(hidden)]
pub fn write_atomic_with(
    path: &Path,
    bytes: &[u8],
    fault: impl Fn(Step) -> std::io::Result<()>,
) -> Result<()> {
    let temp = temp_path(path);
    let result = write_temp(&temp, bytes, &fault).and_then(|()| {
        if let Ok(old) = std::fs::metadata(path) {
            // Keep the note's own permissions; failing to is no reason to
            // fail the write.
            let _ = std::fs::set_permissions(&temp, old.permissions());
        }
        std::fs::rename(&temp, path).map_err(io("replacing", path))?;
        sync_parent(path);
        Ok(())
    });
    if result.is_err() {
        // Best effort: the temp file may never have been made.
        let _ = std::fs::remove_file(&temp);
    }
    result
}

fn write_temp(
    temp: &Path,
    bytes: &[u8],
    fault: &impl Fn(Step) -> std::io::Result<()>,
) -> Result<()> {
    let mut file = create_new(temp)?;
    file.write_all(bytes).map_err(io("writing", temp))?;
    fault(Step::Written).map_err(io("writing", temp))?;
    file.sync_all().map_err(io("syncing", temp))?;
    fault(Step::Synced).map_err(io("syncing", temp))
}

fn create_new(temp: &Path) -> Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o644);
    }
    options.open(temp).map_err(io("creating", temp))
}

fn temp_path(path: &Path) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let name = format!("{TEMP_PREFIX}{}-{n}.tmp", std::process::id());
    path.with_file_name(name)
}

/// Sync the folder so the rename survives a crash. Not every platform can
/// open a folder for that; a failure is no reason to fail the write.
fn sync_parent(path: &Path) {
    #[cfg(unix)]
    if let Some(parent) = path.parent() {
        if let Ok(dir) = File::open(parent) {
            let _ = dir.sync_all();
        }
    }
    #[cfg(not(unix))]
    let _ = path;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_write_replaces_the_file_and_leaves_no_temp() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.md");
        std::fs::write(&path, "old").unwrap();
        write_atomic(&path, b"new").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "new");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn a_failed_write_leaves_the_old_file_whole() {
        for step in [Step::Written, Step::Synced] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("a.md");
            std::fs::write(&path, "old").unwrap();
            let fail = |at: Step| {
                if at == step {
                    Err(std::io::Error::other("disk full"))
                } else {
                    Ok(())
                }
            };
            assert!(write_atomic_with(&path, b"new", fail).is_err());
            assert_eq!(std::fs::read_to_string(&path).unwrap(), "old");
            assert_eq!(
                std::fs::read_dir(dir.path()).unwrap().count(),
                1,
                "{step:?}"
            );
        }
    }

    #[test]
    fn temp_names_are_recognised() {
        assert!(is_temp_name(".aura-notes-1-2.tmp"));
        assert!(is_temp_name(".textcat-x"));
        assert!(!is_temp_name("notes.md"));
    }
}
