//! The node's own cleanup of its workspace's `target/`, run before a turn
//! while free space is low.

use std::fs;
use std::path::Path;
use std::time::SystemTime;

use super::{DiskSpace, Freed, STALE_DEPS_AFTER};

/// Delete the build files under `target` that are safe to lose: each
/// `<profile>/incremental`, and the files in `<profile>/deps` last
/// changed more than [`STALE_DEPS_AFTER`] before `now`. Symlinks are
/// never followed, `target` itself included. Returns how many entries
/// went. A failure on one entry is logged and the rest go on. Blocking.
pub fn clean_target(target: &Path, now: SystemTime) -> usize {
    if !is_real_dir(target) {
        return 0;
    }
    let Ok(profiles) = fs::read_dir(target) else {
        return 0;
    };
    let mut removed = 0;
    for profile in profiles.flatten() {
        // `file_type` doesn't follow symlinks: a linked profile is skipped.
        if !profile.file_type().is_ok_and(|kind| kind.is_dir()) {
            continue;
        }
        let profile = profile.path();
        let incremental = profile.join("incremental");
        if is_real_dir(&incremental) {
            match fs::remove_dir_all(&incremental) {
                Ok(()) => removed += 1,
                Err(error) => {
                    tracing::debug!(path = %incremental.display(), %error, "could not delete build files");
                }
            }
        }
        removed += clean_stale_deps(&profile.join("deps"), now);
    }
    removed
}

/// Delete the regular files in `deps` older than [`STALE_DEPS_AFTER`].
fn clean_stale_deps(deps: &Path, now: SystemTime) -> usize {
    if !is_real_dir(deps) {
        return 0;
    }
    let Ok(entries) = fs::read_dir(deps) else {
        return 0;
    };
    let mut removed = 0;
    for entry in entries.flatten() {
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let stale = meta
            .modified()
            .ok()
            .and_then(|at| now.duration_since(at).ok())
            .is_some_and(|age| age > STALE_DEPS_AFTER);
        // `DirEntry::metadata` doesn't follow symlinks either.
        if meta.file_type().is_file() && stale {
            match fs::remove_file(entry.path()) {
                Ok(()) => removed += 1,
                Err(error) => {
                    tracing::debug!(path = %entry.path().display(), %error, "could not delete a stale build file");
                }
            }
        }
    }
    removed
}

/// Whether `path` is a directory and not a symlink to one.
fn is_real_dir(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_dir())
}

/// When `measure` says the disk holding `workspace` is low, clean its
/// `target/` ([`clean_target`]) and say what that freed. `None` when
/// space isn't low or nothing was deleted. Blocking.
pub fn clean_if_low(workspace: &Path, measure: impl Fn(&Path) -> DiskSpace) -> Option<Freed> {
    let before = measure(workspace);
    if !before.is_low() {
        return None;
    }
    let removed = clean_target(&workspace.join("target"), SystemTime::now());
    tracing::info!(
        workspace = %workspace.display(),
        removed,
        free_bytes = before.free_bytes,
        "low on disk; cleaned build files"
    );
    (removed > 0).then(|| Freed::between(before, measure(workspace)))
}
