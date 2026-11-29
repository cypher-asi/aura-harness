//! Keeping a cloud machine's disk from filling up.
//!
//! **What filled the disks.** Nothing on a cloud machine ever cleans its
//! workspace's `target/`, and agents build and test all day. Cargo's
//! incremental cache (`target/*/incremental/`), on for every dev build
//! and set for machines in [`crate::machine_env`] then, is the biggest part
//! and keeps growing: each crate, test binary and rustc flag set gets
//! its own session folders. On aura-harness, 48 GiB of a 68 GiB `target/`
//! was incremental state. A machine's 98 GiB disk filled,
//! `/var/lib/aura/…/db/LOG` hit ENOSPC, and the node could no longer run
//! a turn. Builds on cloud machines now run without that cache
//! (`CARGO_INCREMENTAL=0`, in [`crate::machine_env`] and forced by the
//! node on the builds it starts for machines made before), and the caches
//! older builds left are still bounded here.
//!
//! **What this does.** Before each turn the node calls [`guard`]:
//! - Under [`PRUNE_AT`] full, nothing.
//! - At or over it, it deletes the workspace's `target/*/incremental`
//!   folders, the one cache that is safe to drop. Cargo rebuilds them,
//!   and a build without them is a full build of only what changed.
//! - If the disk is still at or over [`REFUSE_AT`] after that, the turn
//!   is refused with [`DiskFull`], whose message says how full the disk
//!   is and what to delete. That's better than running out halfway
//!   through a turn and leaving the node's own database unwritable.
//! - A turn that fails anyway on a full disk is cleaned up by the hub
//!   over boxd's exec API and retried once ([`cleanup`]).
//!
//! The decision ([`decide`]) is pure, so it's tested without a disk.

use std::path::{Path, PathBuf};

pub mod cleanup;

/// Fraction full at which the incremental caches are pruned.
pub const PRUNE_AT: f64 = 0.85;
/// Fraction full at which a turn is refused, after pruning.
pub const REFUSE_AT: f64 = 0.95;

/// What to do about the disk before a turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Room enough
    Nothing,
    /// Prune the incremental caches
    Prune,
}

/// What a guard found: used and total bytes after it acted, and what it
/// freed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DiskReport {
    /// Bytes in use
    pub used: u64,
    /// Size of the disk
    pub total: u64,
    /// Bytes the pruning freed
    pub freed: u64,
}

impl DiskReport {
    /// How full the disk is, 0 to 1; 0 when the size is unknown.
    #[must_use]
    pub fn share(&self) -> f64 {
        share(self.used, self.total)
    }
}

/// The disk is too full to run a turn.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error(
    "this machine's disk is {percent}% full ({used} of {total}); turns stop at {refuse}% so the \
     node's own database can still be written. Its build caches were already cleared. Free \
     space: delete `target/` in the workspace (`cargo clean`) or other large files, then send \
     the task again."
)]
pub struct DiskFull {
    /// How full, in percent
    pub percent: u8,
    /// Bytes used, readable
    pub used: String,
    /// Disk size, readable
    pub total: String,
    /// The refusal threshold, in percent
    pub refuse: u8,
}

/// What to do at `used` of `total` bytes.
#[must_use]
pub fn decide(used: u64, total: u64) -> Action {
    if share(used, total) >= PRUNE_AT {
        Action::Prune
    } else {
        Action::Nothing
    }
}

/// Whether a disk at `used` of `total` bytes, after pruning, is too full
/// for a turn.
///
/// # Errors
/// [`DiskFull`] at or over [`REFUSE_AT`].
pub fn check(used: u64, total: u64) -> Result<(), DiskFull> {
    let share = share(used, total);
    if share < REFUSE_AT {
        return Ok(());
    }
    Err(DiskFull {
        percent: percent(share),
        used: readable(used),
        total: readable(total),
        refuse: percent(REFUSE_AT),
    })
}

/// Guard `workspace`'s disk before a turn: prune its incremental caches
/// when it is getting full, and refuse the turn when it is still too
/// full. Blocking file IO; call it off the async threads.
///
/// # Errors
/// [`DiskFull`] when the disk is still too full after pruning.
pub fn guard(workspace: &Path) -> Result<DiskReport, DiskFull> {
    let (used, total) = crate::host::disk_of(workspace);
    let mut report = DiskReport {
        used,
        total,
        freed: 0,
    };
    if decide(used, total) == Action::Prune {
        report.freed = prune_incremental(&target_dirs(workspace));
        let (used, total) = crate::host::disk_of(workspace);
        report.used = used;
        report.total = total;
        tracing::warn!(
            freed = report.freed,
            percent = percent(report.share()),
            "The machine's disk was getting full; its build caches were pruned"
        );
    }
    check(report.used, report.total)?;
    Ok(report)
}

/// The cargo target folders of `workspace`: its `target/`, and
/// `CARGO_TARGET_DIR` when this process has it set.
#[must_use]
pub fn target_dirs(workspace: &Path) -> Vec<PathBuf> {
    let mut targets = vec![workspace.join("target")];
    if let Some(dir) = std::env::var_os("CARGO_TARGET_DIR").filter(|d| !d.is_empty()) {
        let dir = PathBuf::from(dir);
        targets.push(if dir.is_absolute() {
            dir
        } else {
            workspace.join(dir)
        });
    }
    targets
}

/// Delete every `<profile>/incremental` and `<triple>/<profile>/incremental`
/// folder under the cargo target folders `targets`; the bytes freed.
#[must_use]
pub fn prune_incremental(targets: &[PathBuf]) -> u64 {
    let mut freed = 0;
    for folder in incremental_folders(targets) {
        let size = size_of(&folder);
        if std::fs::remove_dir_all(&folder).is_ok() {
            freed += size;
        }
    }
    freed
}

/// The incremental cache folders to prune: `<target>/<profile>/incremental`
/// and `<target>/<triple>/<profile>/incremental`.
fn incremental_folders(targets: &[PathBuf]) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for target in targets {
        for profile in subdirs(target) {
            push_incremental(&profile, &mut found);
            for nested in subdirs(&profile) {
                push_incremental(&nested, &mut found);
            }
        }
    }
    found.sort();
    found.dedup();
    found
}

fn push_incremental(dir: &Path, found: &mut Vec<PathBuf>) {
    let incremental = dir.join("incremental");
    if incremental.is_dir() {
        found.push(incremental);
    }
}

fn subdirs(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
                .map(|entry| entry.path())
                .collect()
        })
        .unwrap_or_default()
}

/// Bytes under `path`, not following links.
fn size_of(path: &Path) -> u64 {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return 0;
    };
    if !meta.is_dir() {
        return meta.len();
    }
    std::fs::read_dir(path).map_or(0, |entries| {
        entries
            .filter_map(Result::ok)
            .map(|entry| size_of(&entry.path()))
            .sum()
    })
}

#[allow(clippy::cast_precision_loss)]
fn share(used: u64, total: u64) -> f64 {
    if total == 0 {
        0.0
    } else {
        used as f64 / total as f64
    }
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn percent(share: f64) -> u8 {
    (share * 100.0).round().clamp(0.0, 100.0) as u8
}

/// `bytes` in GiB, or MiB under one GiB.
#[allow(clippy::cast_precision_loss)]
fn readable(bytes: u64) -> String {
    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
    let gib = bytes as f64 / GIB;
    if gib >= 1.0 {
        format!("{gib:.1} GiB")
    } else {
        format!("{:.0} MiB", gib * 1024.0)
    }
}

#[cfg(test)]
mod tests;
