//! The supervisor's [`Ladder`], saved next to the hub's queue file, so a
//! restart of the app goes on where the last run of it left off: how
//! often the runner was recycled since it last moved, and when its
//! machine was last replaced. A ladder of a build from before P8 may
//! also say the queue was handed back to this computer; that is ignored.

use super::supervisor::Ladder;
use std::path::{Path, PathBuf};
use tracing::warn;

/// The file's name in the queue's folder.
const FILE: &str = "merge-queue.runner.json";

/// Where `queue_dir`'s ladder is kept.
pub(super) fn path_in(queue_dir: &Path) -> PathBuf {
    queue_dir.join(FILE)
}

/// The ladder saved at `path`; a fresh one when there is none or it
/// can't be read (logged).
pub(super) fn load(path: &Path) -> Ladder {
    match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            warn!(path = %path.display(), %error, "The merge queue runner's ladder is unreadable; starting a new one");
            Ladder::default()
        }),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ladder::default(),
        Err(error) => {
            warn!(path = %path.display(), %error, "Could not read the merge queue runner's ladder");
            Ladder::default()
        }
    }
}

/// Save `ladder` at `path`, whole or not at all: written aside, then
/// renamed over the old one. A failure is logged; the ladder goes on in
/// memory.
pub(super) fn save(path: &Path, ladder: &Ladder) {
    let write = || -> std::io::Result<()> {
        let bytes = serde_json::to_vec_pretty(ladder).map_err(std::io::Error::other)?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let aside = path.with_extension("json.tmp");
        std::fs::write(&aside, bytes)?;
        std::fs::rename(&aside, path)
    };
    if let Err(error) = write() {
        warn!(path = %path.display(), %error, "Could not save the merge queue runner's ladder");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_ladder_is_read_back_and_a_missing_or_broken_one_is_fresh() {
        let dir = tempfile::tempdir().unwrap();
        let path = path_in(dir.path());
        assert_eq!(load(&path), Ladder::default());
        let ladder = Ladder {
            recycles: 2,
            recycled_at: Some(chrono::Utc::now()),
            ..Ladder::default()
        };
        save(&path, &ladder);
        assert_eq!(load(&path), ladder);
        std::fs::write(&path, b"{not json").unwrap();
        assert_eq!(load(&path), Ladder::default());
    }
}
