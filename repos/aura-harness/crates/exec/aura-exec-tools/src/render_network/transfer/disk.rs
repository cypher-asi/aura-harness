//! Free disk space before a download: it needs its known size plus 10%
//! free before it starts, so it is refused up front, not halfway.

use std::path::Path;

/// How much room a download needs over its size: 10%.
pub const HEADROOM_PERCENT: u64 = 10;

/// Free space where a path lives.
pub trait FreeSpace: Send + Sync {
    /// Bytes free to write under `path`; `None` when it can't be told.
    fn available(&self, path: &Path) -> Option<u64>;
}

/// The disks of this machine, read with `sysinfo`.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemDisk;

impl FreeSpace for SystemDisk {
    fn available(&self, path: &Path) -> Option<u64> {
        let path = path.canonicalize().ok()?;
        let disks = sysinfo::Disks::new_with_refreshed_list();
        disks
            .list()
            .iter()
            .filter(|disk| path.starts_with(disk.mount_point()))
            .max_by_key(|disk| disk.mount_point().as_os_str().len())
            .map(sysinfo::Disk::available_space)
    }
}

/// A fixed answer, for tests.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, Default)]
pub struct FixedSpace(pub Option<u64>);

impl FreeSpace for FixedSpace {
    fn available(&self, _path: &Path) -> Option<u64> {
        self.0
    }
}

/// Whether `free` bytes leave room for `needed` plus the headroom.
///
/// # Errors
/// How much is needed and free, when it doesn't fit. Free space that
/// can't be told passes: the download's byte cap still bounds it.
pub fn check_room(free: Option<u64>, needed: u64) -> Result<(), String> {
    let wanted = needed.saturating_add(needed / 100 * HEADROOM_PERCENT);
    match free {
        Some(free) if free < wanted => Err(format!(
            "the download needs {wanted} bytes free (its {needed} bytes plus 10%) and the disk \
             has {free}; free some space or download fewer frames"
        )),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_download_needs_its_size_plus_ten_percent() {
        assert!(check_room(Some(1_100), 1_000).is_ok());
        let why = check_room(Some(1_099), 1_000).unwrap_err();
        assert!(why.contains("1100 bytes free"), "{why}");
        assert!(check_room(None, u64::MAX).is_ok());
    }

    #[test]
    fn the_system_disk_knows_the_temp_folder() {
        let dir = tempfile::tempdir().unwrap();
        // Some sandboxes list no disks; then it is unknown, never zero.
        if let Some(free) = SystemDisk.available(dir.path()) {
            assert!(free > 0);
        }
    }
}
