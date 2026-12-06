//! The queue on disk, and the locks that keep it consistent.
//!
//! ## Invariants
//!
//! - The queue file is replaced atomically: written to a temporary file
//!   in the same directory, synced, then renamed over the old one. A
//!   crash leaves the old queue or the new one, never half of either.
//! - Every change is a read, modify, write under [`STATE_LOCK_FILE`]'s
//!   lock ([`QueueStore::update_archiving`]), so processes sharing a queue never
//!   overwrite each other's changes.
//! - While a processor holds [`ProcessorLock`], no other processor of the
//!   same repo runs, in this process or another. The lock is the
//!   operating system's ([`FileLock`]): it lasts as long as its holder
//!   and goes with it, so nothing refreshes it and no one takes it over
//!   from a live holder, however long a merge runs. It goes the moment
//!   its holder drops it, even while a process spawned meanwhile still
//!   has a copy of the lock file's descriptor.
//! - Finished entries past the newest few move to the history file
//!   under the same lock ([`QueueStore::update_archiving`]): appended and
//!   synced first, then the queue file saved without them and with the
//!   history's new mark. A crash between the two leaves them in the queue
//!   file and the history's tail uncommitted (see `history`).
//! - A queue file that cannot be read as a queue is moved aside (never
//!   deleted) and the queue starts empty, so one bad write can't stop the
//!   repo's merges for good. The empty queue reads its history mark from
//!   the history file, and the history file is only ever appended to, so
//!   a reset never loses a landed merge.
//!
//! Everything here is blocking file IO; async callers run it on a
//! blocking thread.

use crate::entry::{highest_seq_in, MergeEntry, MergeStatus};
use crate::error::QueueError;
use crate::history::{Committed, History};
use crate::lock::FileLock;
use crate::state::QueueState;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Name of the queue file in the queue directory.
pub const QUEUE_FILE: &str = "merge-queue.json";
/// Name of the processor lock in the queue directory.
pub const LOCK_FILE: &str = "merge-queue.lock";
/// Name of the lock every change to the queue file is made under.
pub const STATE_LOCK_FILE: &str = "merge-queue.state.lock";
/// Longest a change waits for another process's change to the file.
pub const STATE_LOCK_WAIT: Duration = Duration::from_secs(30);

/// A repo's queue file.
#[derive(Debug, Clone)]
pub struct QueueStore {
    dir: PathBuf,
}

impl QueueStore {
    /// The queue kept in `dir` (created on the first save).
    #[must_use]
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    fn path(&self) -> PathBuf {
        self.dir.join(QUEUE_FILE)
    }

    /// The stored queue: empty when there is none yet, or when the file
    /// was unreadable (moved aside; the second value says where). An
    /// empty queue commits the history already on disk, counted from the
    /// history file itself, so it neither hides that history nor writes
    /// over it, and numbers its entries past every id the history or the
    /// unreadable file holds, so no id is given twice.
    ///
    /// # Errors
    /// The file exists but can't be read, or can't be moved aside.
    pub fn load(&self) -> Result<(QueueState, Option<PathBuf>), QueueError> {
        let path = self.path();
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Ok((self.fresh(0), None));
            }
            Err(e) => return Err(QueueError::io(&path, e)),
        };
        match serde_json::from_str(&text) {
            Ok(state) => Ok((state, None)),
            Err(_) => {
                let aside = self.dir.join(format!(
                    "{QUEUE_FILE}.corrupt-{}",
                    chrono::Utc::now().timestamp()
                ));
                fs::rename(&path, &aside).map_err(|e| QueueError::io(&path, e))?;
                Ok((self.fresh(highest_seq_in(&text)), Some(aside)))
            }
        }
    }

    /// An empty queue whose mark is the history file's whole lines and
    /// whose ids start past the history's and `seen`. A history that
    /// can't be read is logged and taken as none: the next archive counts
    /// it again and only appends to it.
    fn fresh(&self, seen: u64) -> QueueState {
        let committed = self.history().committed().unwrap_or_else(|error| {
            tracing::warn!(%error, "Could not read the merge history; the next archive counts it again");
            Committed::default()
        });
        let highest = committed.highest_seq.max(seen);
        QueueState {
            history: committed.mark,
            next_seq: highest.saturating_add(1),
            ..QueueState::default()
        }
    }

    /// Replace the stored queue with `state`, atomically.
    ///
    /// # Errors
    /// The directory or file can't be written.
    pub fn save(&self, state: &QueueState) -> Result<(), QueueError> {
        fs::create_dir_all(&self.dir).map_err(|e| QueueError::io(&self.dir, e))?;
        let json = serde_json::to_vec_pretty(state)
            .map_err(|e| QueueError::Corrupt(format!("encoding the queue: {e}")))?;
        let tmp = self.dir.join(format!("{QUEUE_FILE}.tmp"));
        let mut file = fs::File::create(&tmp).map_err(|e| QueueError::io(&tmp, e))?;
        file.write_all(&json).map_err(|e| QueueError::io(&tmp, e))?;
        file.sync_all().map_err(|e| QueueError::io(&tmp, e))?;
        drop(file);
        let path = self.path();
        fs::rename(&tmp, &path).map_err(|e| QueueError::io(&path, e))
    }

    /// [`Self::update_archiving`] without archiving anything.
    #[cfg(test)]
    pub(crate) fn update<T>(
        &self,
        edit: impl FnOnce(&mut QueueState) -> T,
    ) -> Result<(QueueState, T), QueueError> {
        self.update_archiving(usize::MAX, edit)
    }
}

impl QueueStore {
    /// The queue's history file.
    pub(crate) fn history(&self) -> History {
        History::new(&self.dir)
    }

    /// The entries that landed, newest first: those still in the queue
    /// file, then up to `history` of the newest in its history. Blocking
    /// file IO.
    ///
    /// # Errors
    /// The queue file or its history exists but can't be read.
    pub fn landed(&self, history: usize) -> Result<Vec<MergeEntry>, QueueError> {
        let (state, _) = self.load()?;
        let mut entries: Vec<MergeEntry> = state.entries.iter().rev().cloned().collect();
        entries.extend(self.history().newest(state.history, 0, history)?);
        entries.retain(|entry| entry.status == MergeStatus::Merged && entry.merged.is_some());
        Ok(entries)
    }

    /// Apply `edit` to the stored queue, move the finished entries past
    /// the newest `keep` to the history file, and save the queue when it
    /// changed, all under the state lock. Returns the queue after the edit
    /// and what `edit` returned. When the history can't be written the
    /// entries stay in the queue file (logged), so nothing is ever lost;
    /// the next change tries again. An edit that clears the history
    /// ([`QueueState::cleared`] changed) moves every finished entry to the
    /// history file and starts the shown history at its new end; when the
    /// history can't be written, that edit fails as a whole.
    ///
    /// # Errors
    /// The lock can't be taken in [`STATE_LOCK_WAIT`], or the queue file
    /// can't be read or written, or a clear's history can't be written;
    /// nothing is changed then.
    pub fn update_archiving<T>(
        &self,
        keep: usize,
        edit: impl FnOnce(&mut QueueState) -> T,
    ) -> Result<(QueueState, T), QueueError> {
        let _lock = FileLock::exclusive(&self.dir.join(STATE_LOCK_FILE), STATE_LOCK_WAIT)?;
        let (before, aside) = self.load()?;
        if let Some(aside) = aside {
            tracing::warn!(moved_to = %aside.display(), "The merge queue file was unreadable; started a new one");
        }
        let mut after = before.clone();
        let result = edit(&mut after);
        let clearing = after.cleared != before.cleared;
        let mut archived = after.clone();
        let taken = archived.take_archivable(if clearing { 0 } else { keep });
        if !taken.is_empty() {
            match self.history().append(archived.history, &taken) {
                Ok(mark) => {
                    archived.history = mark;
                    after = archived;
                }
                Err(error) if clearing => return Err(error),
                Err(error) => {
                    tracing::warn!(%error, kept = taken.len(), "Could not write the merge history; the entries stay in the queue file");
                }
            }
        }
        if clearing {
            let end = after.history;
            if let Some(cleared) = after.cleared.as_mut() {
                cleared.from = end;
                tracing::info!(by = %cleared.by, merges = cleared.merges, history_count = end.count, "The merge history was cleared; the file keeps every entry");
            }
        }
        if after != before {
            self.save(&after)?;
        }
        Ok((after, result))
    }
}

/// The right to process one repo's queue, for as long as it lives.
#[derive(Debug)]
pub struct ProcessorLock {
    _lock: FileLock,
}

impl ProcessorLock {
    /// Take the lock in `dir`; `None` while a live processor, in this
    /// process or another, holds it.
    ///
    /// # Errors
    /// The lock file can't be created or locked.
    pub fn acquire(dir: &Path) -> Result<Option<Self>, QueueError> {
        Ok(FileLock::try_exclusive(&dir.join(LOCK_FILE))?.map(|lock| Self { _lock: lock }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entry::{MergeRequest, Origin, QueuedPush};

    fn one_entry() -> QueueState {
        let mut state = QueueState::default();
        state.enqueue(
            MergeRequest {
                push: QueuedPush {
                    branch: "aura/a".into(),
                    head: "h".into(),
                    remote: None,
                },
                origin: Origin::default(),
            },
            chrono::Utc::now(),
        );
        state
    }

    #[test]
    fn only_entries_merged_with_a_merge_commit_landed() {
        let dir = tempfile::tempdir().unwrap();
        let store = QueueStore::new(dir.path().join("q"));
        let mut state = one_entry();
        let mut second = one_entry().entries.remove(0);
        second.branch = "aura/b".into();
        state.entries.push(second);
        state.entries[0].status = MergeStatus::Merged;
        state.entries[0].merged = Some("m1".into());
        state.entries[1].status = MergeStatus::Failed;
        store.save(&state).unwrap();
        let landed = store.landed(10).unwrap();
        assert_eq!(landed.len(), 1);
        assert_eq!(landed[0].branch, "aura/a");
        assert_eq!(
            QueueStore::new(dir.path().join("none")).landed(10).unwrap(),
            []
        );
    }

    #[test]
    fn a_missing_queue_loads_empty() {
        let dir = tempfile::tempdir().unwrap();
        let (state, aside) = QueueStore::new(dir.path().join("q")).load().unwrap();
        assert_eq!(state, QueueState::default());
        assert_eq!(aside, None);
    }

    #[test]
    fn a_saved_queue_loads_back() {
        let dir = tempfile::tempdir().unwrap();
        let store = QueueStore::new(dir.path().join("q"));
        let state = one_entry();
        store.save(&state).unwrap();
        assert_eq!(store.load().unwrap().0, state);
        assert!(!store.dir.join(format!("{QUEUE_FILE}.tmp")).exists());
    }

    #[test]
    fn an_unreadable_queue_is_moved_aside_not_lost() {
        let dir = tempfile::tempdir().unwrap();
        let store = QueueStore::new(dir.path());
        fs::write(dir.path().join(QUEUE_FILE), "{ half a").unwrap();
        let (state, aside) = store.load().unwrap();
        assert_eq!(state, QueueState::default());
        let aside = aside.unwrap();
        assert_eq!(fs::read_to_string(aside).unwrap(), "{ half a");
    }

    #[test]
    fn updates_from_two_stores_of_one_queue_both_land() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (QueueStore::new(dir.path()), QueueStore::new(dir.path()));
        let push = |branch: &str| MergeRequest {
            push: QueuedPush {
                branch: branch.into(),
                head: "h".into(),
                remote: None,
            },
            origin: Origin::default(),
        };
        a.update(|state| state.enqueue(push("aura/a"), chrono::Utc::now()))
            .unwrap();
        let (after, _) = b
            .update(|state| state.enqueue(push("aura/b"), chrono::Utc::now()))
            .unwrap();
        let branches: Vec<&str> = after.entries.iter().map(|e| e.branch.as_str()).collect();
        assert_eq!(branches, ["aura/a", "aura/b"]);
        assert_eq!(a.load().unwrap().0, after);
    }

    #[test]
    fn an_unchanged_queue_is_not_written() {
        let dir = tempfile::tempdir().unwrap();
        let store = QueueStore::new(dir.path());
        store.update(|_| ()).unwrap();
        assert!(!dir.path().join(QUEUE_FILE).exists());
    }

    #[test]
    fn one_processor_holds_the_lock_until_it_drops_it() {
        let dir = tempfile::tempdir().unwrap();
        let first = ProcessorLock::acquire(dir.path()).unwrap();
        assert!(first.is_some());
        assert!(ProcessorLock::acquire(dir.path()).unwrap().is_none());
        drop(first);
        assert!(ProcessorLock::acquire(dir.path()).unwrap().is_some());
    }

    /// A queue of `n` merged entries and one waiting.
    fn finished(n: u64) -> impl FnOnce(&mut QueueState) {
        move |state: &mut QueueState| {
            let now = chrono::Utc::now();
            for seq in 0..n {
                let id = state
                    .enqueue(
                        MergeRequest {
                            push: QueuedPush {
                                branch: format!("aura/b{seq}"),
                                head: "h".into(),
                                remote: None,
                            },
                            origin: Origin::default(),
                        },
                        now,
                    )
                    .id()
                    .clone();
                state.claim_next(now);
                state.finish(&id, crate::state::RunOutcome::Failed("x".into()), now);
            }
        }
    }

    #[test]
    fn finished_entries_past_the_newest_move_to_the_history() {
        let dir = tempfile::tempdir().unwrap();
        let store = QueueStore::new(dir.path());
        let (state, ()) = store.update_archiving(3, finished(10)).unwrap();
        assert_eq!(state.entries.len(), 3);
        assert_eq!(state.history.count, 7);
        assert_eq!(store.load().unwrap().0, state, "saved with its mark");
        let old = store.history().newest(state.history, 0, 100).unwrap();
        let branches: Vec<&str> = old.iter().map(|e| e.branch.as_str()).collect();
        assert_eq!(
            branches,
            ["aura/b6", "aura/b5", "aura/b4", "aura/b3", "aura/b2", "aura/b1", "aura/b0"]
        );
    }

    #[test]
    fn a_queue_file_moved_aside_keeps_the_whole_history() {
        let dir = tempfile::tempdir().unwrap();
        let store = QueueStore::new(dir.path());
        let (landed, ()) = store.update_archiving(3, finished(10)).unwrap();
        assert_eq!(landed.history.count, 7);
        let history_path = dir.path().join(crate::history::HISTORY_FILE);
        let before = fs::read(&history_path).unwrap();
        fs::write(dir.path().join(QUEUE_FILE), "{ half a").unwrap();
        let (reset, aside) = store.load().unwrap();
        assert!(aside.is_some(), "moved aside");
        assert_eq!(reset.history, landed.history, "counted from the history");
        assert_eq!(reset.entries, []);
        // The queue file is gone now; the next archive starts from scratch.
        let (state, ()) = store.update_archiving(3, finished(5)).unwrap();
        assert_eq!(state.history.count, 9, "7 kept, 2 archived");
        let after = fs::read(&history_path).unwrap();
        assert!(after.starts_with(&before), "the history only grew");
        let all = store.history().newest(state.history, 0, 100).unwrap();
        assert_eq!(all.len(), 9);
        assert_eq!(all.last().unwrap().branch, "aura/b0", "the oldest is kept");
    }

    #[test]
    fn a_reset_queue_numbers_past_every_id_it_had() {
        let ids = |state: &QueueState| -> Vec<String> {
            state.entries.iter().map(|e| e.id.to_string()).collect()
        };
        // What survives of the queue file: nothing, or a torn copy.
        let cases = [
            ("{ half a", "q8"),
            (r#"{"next_seq":11,"entries":[{"id":"q10"#, "q11"),
        ];
        for (corrupt, next) in cases {
            let dir = tempfile::tempdir().unwrap();
            let store = QueueStore::new(dir.path());
            // q1 to q7 go to the history, q8 to q10 stay in the queue file.
            let (before, ()) = store.update_archiving(3, finished(10)).unwrap();
            assert_eq!(ids(&before), ["q8", "q9", "q10"]);
            fs::write(dir.path().join(QUEUE_FILE), corrupt).unwrap();
            let (after, ()) = store.update_archiving(3, finished(1)).unwrap();
            assert_eq!(ids(&after), [next], "{corrupt}");
            let history = store.history().newest(after.history, 0, 100).unwrap();
            assert!(
                history.iter().all(|e| e.id.to_string() != next),
                "{next} was given before"
            );
        }
        // A queue file deleted outright starts past its history too.
        let dir = tempfile::tempdir().unwrap();
        let store = QueueStore::new(dir.path());
        store.update_archiving(0, finished(4)).unwrap();
        fs::remove_file(dir.path().join(QUEUE_FILE)).unwrap();
        assert_eq!(store.load().unwrap().0.next_seq, 5);
    }

    #[test]
    fn a_history_that_cannot_be_written_keeps_the_entries() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join(crate::history::HISTORY_FILE)).unwrap();
        let store = QueueStore::new(dir.path());
        let (state, ()) = store.update_archiving(3, finished(10)).unwrap();
        assert_eq!(state.entries.len(), 10, "nothing lost");
        assert_eq!(state.history.count, 0);
    }
}
