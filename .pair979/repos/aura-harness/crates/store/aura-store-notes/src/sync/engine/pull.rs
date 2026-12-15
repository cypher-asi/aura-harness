//! Step 2, pull: read the library's changes feed, in full from 0 when
//! the cursor is 0 or the last full read is over
//! [`FULL_READ_EVERY`](crate::sync::FULL_READ_EVERY) old, else from the
//! cursor.

use crate::sync::wire::FileEntry;
use crate::sync::{Base, CloudError, SyncCloud, SyncState, FULL_READ_EVERY};
use aura_core_notes::NotePath;
use std::collections::BTreeMap;

/// What the feed said.
pub(super) struct Remote {
    /// The newest entry per path
    pub(super) entries: BTreeMap<NotePath, FileEntry>,
    /// Read in full: a path not listed has no row
    pub(super) full: bool,
    /// The highest cursor read
    pub(super) cursor: u64,
}

impl Remote {
    /// The cloud's version and hash of `path` (`None` for a tombstone's
    /// hash); `None` with no row. In an incremental read, a path the feed
    /// didn't mention is still at its base.
    pub(super) fn side(
        &self,
        path: &NotePath,
        base: Option<&Base>,
    ) -> Option<(u32, Option<String>)> {
        match self.entries.get(path) {
            Some(entry) => {
                let hash = if entry.deleted {
                    None
                } else {
                    entry.sha256.clone()
                };
                Some((entry.version, hash))
            }
            None if self.full => None,
            None => base
                .filter(|base| base.version > 0)
                .map(|base| (base.version, base.sha256.clone())),
        }
    }
}

/// Read the feed of `state.library`.
pub(super) fn pull(
    cloud: &dyn SyncCloud,
    state: &SyncState,
    now_ms: u64,
) -> Result<Remote, CloudError> {
    let every = u64::try_from(FULL_READ_EVERY.as_millis()).unwrap_or(u64::MAX);
    let full = state.cursor == 0 || now_ms.saturating_sub(state.last_full_ms) > every;
    let mut since = if full { 0 } else { state.cursor };
    let mut entries: BTreeMap<NotePath, FileEntry> = BTreeMap::new();
    loop {
        let page = cloud.changes(&state.library, since)?;
        for entry in page.entries {
            keep_newest(&mut entries, entry);
        }
        // A page that doesn't move the cursor can't be followed.
        let moved = page.cursor > since;
        since = since.max(page.cursor);
        if !page.more || !moved {
            break;
        }
    }
    Ok(Remote {
        entries,
        full,
        cursor: since,
    })
}

fn keep_newest(entries: &mut BTreeMap<NotePath, FileEntry>, entry: FileEntry) {
    let Ok(path) = NotePath::new(&entry.path) else {
        tracing::debug!("a cloud entry's path isn't a note path; passed over");
        return;
    };
    if path.as_str() != entry.path {
        tracing::debug!("a cloud entry's path isn't in its plain form; passed over");
        return;
    }
    match entries.get(&path) {
        Some(kept) if kept.seq >= entry.seq => {}
        _ => {
            entries.insert(path, entry);
        }
    }
}
