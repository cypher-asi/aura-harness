//! Exclusive advisory file locks that release when the guard drops.
//!
//! `flock` belongs to the open file description. A child that another thread
//! forks inherits a copy of every descriptor until it execs, close-on-exec or
//! not, so closing ours alone can leave the lock held for that window and make
//! the next caller fail with "busy". Unlocking explicitly releases it for all
//! copies.

use std::fs::{File, TryLockError};

/// Holds an exclusive lock on `0` until dropped.
#[derive(Debug)]
pub(super) struct FileLock(File);

impl FileLock {
    /// Locks `file` without waiting. A refused lock is never unlocked here.
    pub(super) fn try_acquire(file: File) -> Result<Self, TryLockError> {
        file.try_lock()?;
        Ok(Self(file))
    }
}

impl Drop for FileLock {
    fn drop(&mut self) {
        // Drop cannot report failure; the close that follows still releases
        // the lock once any inherited copies are closed.
        let _ = self.0.unlock();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open(path: &std::path::Path) -> File {
        File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(path)
            .unwrap()
    }

    #[test]
    fn lock_is_released_while_an_inherited_handle_is_still_open() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("lock");
        let held = FileLock::try_acquire(open(&path)).unwrap();
        assert!(matches!(
            FileLock::try_acquire(open(&path)),
            Err(TryLockError::WouldBlock)
        ));
        // `try_clone` shares the open file description, as a forked child does.
        let inherited = held.0.try_clone().unwrap();
        drop(held);
        assert!(FileLock::try_acquire(open(&path)).is_ok());
        drop(inherited);
    }
}
