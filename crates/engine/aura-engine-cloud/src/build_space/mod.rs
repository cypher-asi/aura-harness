//! Build files filling a cloud machine's disk, and making room again.
//!
//! Agents build and test in `/workspace/target` over and over. Once the
//! disk is full the node can't write its own store, so no turn starts and
//! the agent can't clean up itself. Two ways out share the rules here:
//!
//! - the node, before each turn, when free space is low
//!   ([`clean_if_low`]);
//! - the hub, over boxd's exec API, when a turn failed on a full disk
//!   ([`cleanup_script`]): that works without the node's store.
//!
//! ## Invariants
//!
//! - Only build files under the workspace's `target/` are deleted: each
//!   `target/<profile>/incremental`, and stale files in
//!   `target/<profile>/deps` (the node) or `target/debug/deps` when space
//!   is still low (the hub). Never sources, `.git` or the node's data.
//! - Symlinks are never followed: a `target`, profile or `deps` that is
//!   a symlink is left alone, so nothing outside `target/` is reached.

mod clean;
mod script;
#[cfg(test)]
mod tests;

use std::path::Path;
use std::time::Duration;

use aura_core_protocol::cloud::HostStats;

pub use clean::{clean_if_low, clean_target};
pub use script::{cleanup_script, parse_cleanup};

/// A gigabyte, as disk sizes are sold (10^9 bytes).
pub const GB: u64 = 1_000_000_000;

/// How old a file in `target/<profile>/deps` is before it counts as
/// stale: a few days, so the current build's own files stay.
pub const STALE_DEPS_AFTER: Duration = Duration::from_secs(3 * 24 * 60 * 60);

/// What free space counts as low.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LowDisk {
    /// Low below this many free bytes
    pub min_free_bytes: u64,
    /// Low below this percent of the disk free
    pub min_free_percent: u64,
}

impl LowDisk {
    /// Below 10 GB or 15% free.
    pub const DEFAULT: Self = Self {
        min_free_bytes: 10 * GB,
        min_free_percent: 15,
    };

    /// Whether `space` is low by these limits. An unknown disk (size 0)
    /// never is.
    #[must_use]
    pub const fn is_low(&self, space: DiskSpace) -> bool {
        if space.total_bytes == 0 {
            return false;
        }
        space.free_bytes < self.min_free_bytes
            || space.free_bytes.saturating_mul(100)
                < space.total_bytes.saturating_mul(self.min_free_percent)
    }
}

/// Free and total bytes of a disk.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DiskSpace {
    /// Bytes free for use
    pub free_bytes: u64,
    /// The disk's size; 0 when unknown
    pub total_bytes: u64,
}

impl DiskSpace {
    /// The space of the filesystem holding `path`. Blocking.
    #[must_use]
    pub fn of_path(path: &Path) -> Self {
        let (used, total) = crate::host::disk_for(path);
        Self {
            free_bytes: total.saturating_sub(used),
            total_bytes: total,
        }
    }

    /// The space a host sample reports.
    #[must_use]
    pub const fn of_host(stats: &HostStats) -> Self {
        Self {
            free_bytes: stats.disk_total_bytes.saturating_sub(stats.disk_used_bytes),
            total_bytes: stats.disk_total_bytes,
        }
    }

    /// Whether it is low ([`LowDisk::DEFAULT`]).
    #[must_use]
    pub const fn is_low(self) -> bool {
        LowDisk::DEFAULT.is_low(self)
    }

    /// What a warning says of it: "6.2 GB free of 98 GB".
    #[must_use]
    pub fn describe(self) -> String {
        format!("{} free of {}", gb(self.free_bytes), gb(self.total_bytes))
    }
}

/// Whether `text`, an error, says a disk was full.
#[must_use]
pub fn is_disk_full(text: &str) -> bool {
    text.to_ascii_lowercase()
        .contains("no space left on device")
}

/// `bytes` in GB, one decimal under 10 ("6.2 GB"), whole above ("41 GB").
#[must_use]
pub fn gb(bytes: u64) -> String {
    let tenths = bytes / (GB / 10);
    if tenths >= 100 {
        format!("{} GB", bytes.saturating_add(GB / 2) / GB)
    } else {
        format!("{}.{} GB", tenths / 10, tenths % 10)
    }
}

/// What a cleanup of build files made room for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Freed {
    /// Bytes the disk has free now that it hadn't before
    pub freed_bytes: u64,
    /// Bytes free now
    pub free_bytes: u64,
    /// The disk's size
    pub total_bytes: u64,
}

impl Freed {
    /// From the space before and after a cleanup.
    #[must_use]
    pub const fn between(before: DiskSpace, after: DiskSpace) -> Self {
        Self {
            freed_bytes: after.free_bytes.saturating_sub(before.free_bytes),
            free_bytes: after.free_bytes,
            total_bytes: after.total_bytes,
        }
    }

    /// What a chat says of it: "Freed 41 GB of build files (target/);
    /// 52 GB free of 98 GB now."
    #[must_use]
    pub fn note(&self) -> String {
        let now = DiskSpace {
            free_bytes: self.free_bytes,
            total_bytes: self.total_bytes,
        };
        format!(
            "Freed {} of build files (target/); {} now.",
            gb(self.freed_bytes),
            now.describe()
        )
    }
}
