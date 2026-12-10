//! The Notes service, driven request by request on the test's thread,
//! with its updates read back from the UI channel. Disk changes are
//! handed in as the watcher would hand them, so nothing waits on the
//! file system's events but the one test of the running thread.

mod editing;
mod managing;
mod sidekick;
mod sign_in;
mod sync;

use super::service::Service;
use super::{Input, NotesDb, NotesHandle, NotesPaths, TextcatSource};
use aura_core_notes::{NotePath, NoteRef, RootId};
use aura_store_db::RocksStore;
use aura_store_notes::watch::{ChangeKind, FileChange};
use aura_ui::events::{NotesRequest, NotesUpdate};
use aura_ui::UiCommand;
use std::path::{Path, PathBuf};
use tempfile::TempDir;
use tokio::sync::mpsc;

/// A service over temp folders: its data, a `notes` root and maybe a
/// textcat home.
pub(super) struct Fixture {
    pub(super) dir: TempDir,
    pub(super) service: Service,
    store: RocksStore,
    rx: mpsc::Receiver<UiCommand>,
    _inbox: std::sync::mpsc::Receiver<Input>,
}

pub(super) fn paths(dir: &Path, textcat: TextcatSource) -> NotesPaths {
    NotesPaths {
        dir: dir.join("data").join("notes"),
        trash: dir.join("data").join("notes-trash"),
        default_root: Some(dir.join("Notes")),
        textcat,
        api_origin: "http://127.0.0.1:9".to_owned(),
    }
}

impl Fixture {
    /// A service whose first `Open` makes the default root `Notes` (no
    /// textcat here), opened.
    pub(super) fn opened() -> Self {
        let mut fx = Self::with_textcat(TextcatSource::None);
        fx.ask(NotesRequest::Open);
        fx
    }

    pub(super) fn with_textcat(textcat: TextcatSource) -> Self {
        let dir = tempfile::tempdir().unwrap();
        Self::in_dir(dir, textcat)
    }

    pub(super) fn in_dir(dir: TempDir, textcat: TextcatSource) -> Self {
        let store = RocksStore::open(dir.path().join("db"), false).unwrap();
        let (tx, rx) = mpsc::channel(10_000);
        let (inbox, inbox_rx) = std::sync::mpsc::channel();
        let db = Some(NotesDb::for_store(&store));
        let service = Service::new(super::service::Parts {
            paths: paths(dir.path(), textcat),
            db,
            commands: tx,
            inbox,
            ties: super::NoteTies::default(),
        });
        Self {
            dir,
            service,
            store,
            rx,
            _inbox: inbox_rx,
        }
    }

    /// Handle `request`; the updates it sent.
    pub(super) fn ask(&mut self, request: NotesRequest) -> Vec<NotesUpdate> {
        self.service.request(request);
        self.sent()
    }

    /// The updates sent since the last look.
    pub(super) fn sent(&mut self) -> Vec<NotesUpdate> {
        let mut out = Vec::new();
        while let Ok(command) = self.rx.try_recv() {
            if let UiCommand::Notes(update) = command {
                out.push(update);
            }
        }
        out
    }

    /// The folder, the store closed and the service stopped.
    pub(super) fn close(self) -> TempDir {
        drop(self.service);
        drop(self.store);
        self.dir
    }

    pub(super) fn root_dir(&self) -> PathBuf {
        self.dir.path().join("Notes")
    }

    /// Write `text` at `path` in the root, and tell the service, as the
    /// watcher would.
    pub(super) fn put(&mut self, path: &str, text: &str) -> NoteRef {
        let file = self.root_dir().join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
        self.service.disk(&FileChange {
            note: note(path),
            kind: ChangeKind::Changed,
        });
        note(path)
    }

    pub(super) fn read(&self, path: &str) -> String {
        std::fs::read_to_string(self.root_dir().join(path)).unwrap()
    }
}

pub(super) fn note(path: &str) -> NoteRef {
    NoteRef::new(RootId::new("notes").unwrap(), NotePath::new(path).unwrap())
}

pub(super) fn failed(updates: &[NotesUpdate]) -> Option<&str> {
    updates.iter().find_map(|u| match u {
        NotesUpdate::Failed { message } => Some(message.as_str()),
        _ => None,
    })
}

#[test]
fn the_first_open_makes_a_default_root_and_lists_everything() {
    let mut fx = Fixture::with_textcat(TextcatSource::None);
    let sent = fx.ask(NotesRequest::Open);
    let roots = sent.iter().find_map(|u| match u {
        NotesUpdate::SetRoots(roots) => Some(roots.clone()),
        _ => None,
    });
    assert_eq!(roots.unwrap()[0].id.as_str(), "notes");
    assert!(fx.root_dir().is_dir());
    assert!(sent
        .iter()
        .any(|u| matches!(u, NotesUpdate::SetSettings(_))));
    assert!(sent.iter().any(|u| matches!(u, NotesUpdate::SetRecent(_))));
    assert!(sent
        .iter()
        .any(|u| matches!(u, NotesUpdate::SetEntities(_))));
    assert_eq!(failed(&sent), None);
}

#[tokio::test]
async fn the_service_thread_answers_over_the_ui_channel() {
    let dir = tempfile::tempdir().unwrap();
    let (tx, mut rx) = mpsc::channel(100);
    let handle = NotesHandle::start(paths(dir.path(), TextcatSource::None), None, tx).unwrap();
    handle.send(NotesRequest::Open);
    let roots = tokio::time::timeout(std::time::Duration::from_secs(10), async {
        loop {
            if let Some(UiCommand::Notes(NotesUpdate::SetRoots(roots))) = rx.recv().await {
                return roots;
            }
        }
    })
    .await
    .expect("the roots");
    assert_eq!(roots.len(), 1);
    handle.stop();
}
