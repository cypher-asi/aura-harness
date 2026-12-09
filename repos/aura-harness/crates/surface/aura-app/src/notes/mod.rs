//! The Notes service: the session's side of the Notes app
//! (`UiEvent::Notes`, `docs/notes.md`).
//!
//! It runs on a thread of its own and owns everything Notes holds: the
//! roots, each open note's live text and save schedule, the watcher, the
//! entity index, trash and revisions, and the `note_entities` and
//! `note_chat_archive` stores. Requests from the UI, changes the watcher
//! sees and calls from the sidekick's tools arrive on one channel, so
//! they are handled one at a time, in order, and the live text is never
//! read half-changed. Answers go to the UI as `UiCommand::Notes`.
//!
//! # Invariants
//!
//! * Every file operation is blocking and runs on the service's thread,
//!   never on the event loop's.
//! * An open note's text on disk only changes through its save schedule,
//!   and only while no conflict holds it.
//! * The app's own writes come back from the watcher and are dropped by
//!   hash, so a save never reloads the note it saved.
//! * Note text is never logged.

mod browse;
mod config;
mod edit;
mod keeper;
mod live;
mod manage;
mod service;
mod sync;
mod sync_requests;
mod textcat;
mod ties;
mod turn;

pub(crate) use keeper::HubNotes;
pub(crate) use turn::{fit_turn, with_chat_note};

pub use ties::NoteTies;

#[cfg(test)]
mod tests;

use aura_store_db::notes::{NoteChatArchive, NoteEntityStore};
use aura_store_notes::watch::FileChange;
use aura_ui::events::NotesRequest;
use aura_ui::UiCommand;
use std::path::PathBuf;
use std::sync::mpsc;
use tokio::sync::mpsc as tokio_mpsc;

/// The zOS session's token Aura holds in its vault, which Notes' sync
/// signs in with.
pub(crate) fn zos_token(auth: &aura_auth::AuthManager) -> Option<String> {
    auth.vault()
        .zos_session()
        .map(|session| session.access_token)
}

/// Where Notes keeps what is its own.
#[derive(Debug, Clone)]
pub struct NotesPaths {
    /// `<data dir>/notes`: the config and revisions
    pub dir: PathBuf,
    /// `<data dir>/notes-trash`
    pub trash: PathBuf,
    /// The root made when there is none and textcat has none to offer
    /// (`~/Notes`)
    pub default_root: Option<PathBuf>,
    /// Where to look for textcat's data
    pub textcat: TextcatSource,
    /// textcat's cloud (`TEXTCAT_CLOUD_API_URL`, else its default)
    pub cloud_url: String,
}

impl NotesPaths {
    /// The paths under `data_dir`, with `~/Notes` as the default root
    /// and textcat looked for where it keeps its data.
    #[must_use]
    pub fn under(data_dir: &std::path::Path) -> Self {
        Self {
            dir: data_dir.join("notes"),
            trash: data_dir.join("notes-trash"),
            default_root: dirs::home_dir().map(|home| home.join("Notes")),
            textcat: TextcatSource::Discover,
            cloud_url: aura_store_notes::sync::http::base_url_from(|name| std::env::var(name).ok()),
        }
    }
}

/// Where textcat's data is looked for.
#[derive(Debug, Clone)]
pub enum TextcatSource {
    /// Where textcat keeps it on this computer
    Discover,
    /// In this folder (tests)
    At(PathBuf),
    /// Nowhere
    None,
}

/// The stores Notes keeps in the agent database.
#[derive(Debug, Clone)]
pub struct NotesDb {
    /// Details' fields
    pub entities: NoteEntityStore,
    /// Chats imported from textcat
    pub chats: NoteChatArchive,
}

impl NotesDb {
    /// The Notes stores of `store`.
    #[must_use]
    pub fn for_store(store: &aura_store_db::RocksStore) -> Self {
        Self {
            entities: NoteEntityStore::for_store(store),
            chats: NoteChatArchive::for_store(store),
        }
    }
}

/// What the service is handed.
pub(crate) enum Input {
    Request(NotesRequest),
    Disk(FileChange),
    Keeper(keeper::Call),
    Tie {
        agent: aura_core_types::AgentId,
        note: aura_core_notes::NoteRef,
    },
    /// The session's zOS token, or that there is none
    SignIn(Option<String>),
    Synced(sync::SyncEvent),
    Stop,
}

/// The way to the Notes service. It runs until [`NotesHandle::stop`] or
/// until the last clone of its handle is dropped, and saves what is
/// unsaved before it ends.
#[derive(Debug, Clone)]
pub struct NotesHandle {
    inner: std::sync::Arc<Inner>,
    ties: NoteTies,
}

#[derive(Debug)]
struct Inner {
    inbox: mpsc::Sender<Input>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Drop for Inner {
    fn drop(&mut self) {
        // The service holds a sender of its own for the watcher, so the
        // channel never closes by itself: the last handle says stop.
        let _ = self.inbox.send(Input::Stop);
        // Wait for it to save and let the agent database go, so a session
        // reopening the database finds it unlocked.
        if let Some(thread) = self.thread.take() {
            if thread.thread().id() != std::thread::current().id() {
                let _ = thread.join();
            }
        }
    }
}

impl NotesHandle {
    /// Start the service on a thread of its own, answering over
    /// `commands`.
    ///
    /// # Errors
    /// When the thread can't start.
    pub fn start(
        paths: NotesPaths,
        db: Option<NotesDb>,
        commands: tokio_mpsc::Sender<UiCommand>,
    ) -> std::io::Result<Self> {
        let (inbox, rx) = mpsc::channel();
        let ties = NoteTies::default();
        let parts = service::Parts {
            paths,
            db,
            commands,
            inbox: inbox.clone(),
            ties: ties.clone(),
        };
        let thread = std::thread::Builder::new()
            .name("notes".into())
            .spawn(move || service::run(parts, &rx))?;
        Ok(Self {
            inner: std::sync::Arc::new(Inner {
                inbox,
                thread: Some(thread),
            }),
            ties,
        })
    }

    /// The service of a session's hub: its files under `data_dir`, its
    /// stores in `store`. `None`, logged, when its thread can't start.
    #[must_use]
    pub fn for_hub(
        data_dir: &std::path::Path,
        store: &aura_store_db::RocksStore,
        commands: &tokio_mpsc::Sender<UiCommand>,
    ) -> Option<Self> {
        let paths = NotesPaths::under(data_dir);
        let db = Some(NotesDb::for_store(store));
        Self::start(paths, db, commands.clone())
            .map_err(|error| tracing::warn!(%error, "the Notes service didn't start"))
            .ok()
    }

    /// The session's zOS token (`None`: signed out), for sync. Never
    /// logged.
    pub fn set_sign_in(&self, token: Option<String>) {
        let _ = self.inner.inbox.send(Input::SignIn(token));
    }

    /// Hand `request` to the service.
    pub fn send(&self, request: NotesRequest) {
        // A closed channel means the service ended with the session.
        let _ = self.inner.inbox.send(Input::Request(request));
    }

    /// Tie the sidekick chat `agent` to `note`.
    pub fn tie(&self, agent: aura_core_types::AgentId, note: aura_core_notes::NoteRef) {
        let _ = self.inner.inbox.send(Input::Tie { agent, note });
    }

    /// Which chats belong to which notes.
    #[must_use]
    pub const fn ties(&self) -> &NoteTies {
        &self.ties
    }

    /// Save what is unsaved and stop.
    pub fn stop(&self) {
        let _ = self.inner.inbox.send(Input::Stop);
    }
}
