//! The watcher: changes made to notes outside the app (textcat, another
//! editor, git, an agent's file tools) as they happen, as textcat-watch
//! reports them. The app's own writes come back as events too; the
//! session drops them by comparing the file's hash with its last write's
//! ([`OwnWrites`]), so a write never reloads the note it came from.

use crate::atomic::is_temp_name;
use crate::error::{NotesStoreError, Result};
use crate::roots::Roots;
use aura_core_notes::NoteRef;
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::collections::HashMap;
use std::path::Path;
use tokio::sync::mpsc::UnboundedSender;

/// What happened to a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeKind {
    /// It was made or changed: read it again
    Changed,
    /// It is gone (deleted, or moved away)
    Removed,
}

/// A file in a root changed outside the app (or by the app's own write).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileChange {
    /// Which file
    pub note: NoteRef,
    /// What happened
    pub kind: ChangeKind,
}

/// Watches every root; dropping it stops watching.
pub struct NoteWatcher {
    _watcher: RecommendedWatcher,
}

impl std::fmt::Debug for NoteWatcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("NoteWatcher")
    }
}

impl NoteWatcher {
    /// Watch every root in `roots`, sending each change to `changes`.
    /// Hidden files and temp files are left out. A root that can't be
    /// watched is skipped with a warning, so one missing folder doesn't
    /// stop the others.
    ///
    /// # Errors
    /// When the platform's watcher can't start.
    pub fn start(roots: &Roots, changes: UnboundedSender<FileChange>) -> Result<Self> {
        let located = roots.clone();
        let handler = move |event: notify::Result<Event>| {
            let Ok(event) = event else {
                return;
            };
            for change in changes_of(&located, &event) {
                // A closed channel means the session is gone; nothing waits.
                let _ = changes.send(change);
            }
        };
        let mut watcher =
            notify::recommended_watcher(handler).map_err(|source| NotesStoreError::Watch {
                path: std::path::PathBuf::new(),
                source,
            })?;
        for root in roots.all() {
            if let Err(err) = watcher.watch(&root.dir, RecursiveMode::Recursive) {
                tracing::warn!(root = %root.id, error = %err, "a notes root can't be watched");
            }
        }
        Ok(Self { _watcher: watcher })
    }
}

/// The changes `event` makes to notes in `roots`.
#[must_use]
pub fn changes_of(roots: &Roots, event: &Event) -> Vec<FileChange> {
    if matches!(event.kind, EventKind::Access(_) | EventKind::Other) {
        return Vec::new();
    }
    event
        .paths
        .iter()
        .filter(|path| !is_hidden(path))
        .filter_map(|path| {
            let note = roots.locate(path)?;
            let kind = if path.exists() {
                ChangeKind::Changed
            } else {
                ChangeKind::Removed
            };
            Some(FileChange { note, kind })
        })
        .collect()
}

fn is_hidden(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_none_or(|name| name.starts_with('.') || is_temp_name(name))
}

/// The hash of the app's last write to each note.
#[derive(Debug, Clone, Default)]
pub struct OwnWrites {
    last: HashMap<NoteRef, String>,
}

impl OwnWrites {
    /// The app wrote `digest` to `note`.
    pub fn wrote(&mut self, note: &NoteRef, digest: String) {
        self.last.insert(note.clone(), digest);
    }

    /// Whether `note` holding `digest` is the app's own last write, and
    /// so not a change from outside.
    #[must_use]
    pub fn is_own(&self, note: &NoteRef, digest: &str) -> bool {
        self.last.get(note).is_some_and(|own| own == digest)
    }

    /// Forget `note` (closed, renamed or trashed).
    pub fn forget(&mut self, note: &NoteRef) {
        self.last.remove(note);
    }
}
