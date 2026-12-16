//! The service's state, its loop, and what every handler shares: the
//! outbox, the clock and saving.

use super::config::NotesConfig;
use super::live::LiveNote;
use super::{Input, NotesDb, NotesPaths};

use aura_core_notes::NoteRef;
use aura_store_notes::files::{digest, save};
use aura_store_notes::index::NoteIndex;
use aura_store_notes::revisions::{RevisionReason, Revisions};
use aura_store_notes::trash::Trash;
use aura_store_notes::watch::{NoteWatcher, OwnWrites};
use aura_store_notes::Roots;
use aura_ui::events::{NotesRequest, NotesUpdate};
use aura_ui::UiCommand;
use std::collections::HashMap;
use std::sync::mpsc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::mpsc as tokio_mpsc;

/// Agents an `@` label names before the registry says more.
const BUILT_IN_AGENTS: [&str; 2] = ["sidekick", "claude"];

/// Everything the service holds.
pub(crate) struct Service {
    pub(super) paths: NotesPaths,
    pub(super) config: NotesConfig,
    pub(super) roots: Roots,
    pub(super) trash: Option<Trash>,
    pub(super) revisions: Option<Revisions>,
    pub(super) index: NoteIndex,
    pub(super) indexed: bool,
    pub(super) own: OwnWrites,
    pub(super) open: HashMap<NoteRef, LiveNote>,
    pub(super) db: Option<NotesDb>,
    pub(super) ties: super::NoteTies,
    pub(super) commands: tokio_mpsc::Sender<UiCommand>,
    pub(super) inbox: mpsc::Sender<Input>,
    watcher: Option<NoteWatcher>,
    /// The sync worker
    pub(super) sync: Option<super::sync::SyncHandle>,
    /// Stopping: updates no longer wait for room in the UI's channel
    stopping: bool,
}

/// What the service starts from.
pub(crate) struct Parts {
    pub(crate) paths: NotesPaths,
    pub(crate) db: Option<NotesDb>,
    pub(crate) commands: tokio_mpsc::Sender<UiCommand>,
    /// For the watcher: its changes come in on the service's channel
    pub(crate) inbox: mpsc::Sender<Input>,
    pub(crate) ties: super::NoteTies,
}

/// Run the service until it is stopped.
pub(super) fn run(parts: Parts, rx: &mpsc::Receiver<Input>) {
    let mut service = Service::new(parts);
    loop {
        let input = match service.next_due() {
            Some(due) => rx.recv_timeout(due.saturating_duration_since(Instant::now())),
            None => rx.recv().map_err(|_| mpsc::RecvTimeoutError::Disconnected),
        };
        match input {
            Ok(Input::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Ok(Input::Request(request)) => service.request(request),
            Ok(Input::Disk(change)) => service.disk(&change),
            Ok(Input::Keeper(call)) => service.keeper(call),
            Ok(Input::Tie { agent, note }) => service.tie(agent, note),
            Ok(Input::SignIn(source)) => service.to_sync(super::sync::SyncInput::SignIn(source)),
            Ok(Input::Synced(event)) => service.synced(event),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        service.save_due(false);
    }
    service.stopping = true;
    service.watcher = None;
    service.sync = None;
    service.save_due(true);
}

impl Service {
    pub(super) fn new(parts: Parts) -> Self {
        let Parts {
            paths,
            db,
            commands,
            inbox,
            ties,
        } = parts;
        let config = NotesConfig::load(&paths.dir);
        ties.set(&config.chats, &config.edit_on);
        let trash = Trash::open(&paths.trash).map_err(log("notes trash")).ok();
        let revisions = Revisions::open(paths.dir.join("revisions"))
            .map_err(log("notes revisions"))
            .ok();
        if let Some(trash) = &trash {
            let _ = trash
                .purge_expired(now_ms())
                .map_err(log("purging notes trash"));
        }
        let roots = config.roots();
        let agents = BUILT_IN_AGENTS.iter().map(|a| (*a).to_owned());
        let mut service = Self {
            paths,
            roots,
            config,
            trash,
            revisions,
            index: NoteIndex::new(agents),
            indexed: false,
            own: OwnWrites::default(),
            open: HashMap::new(),
            db,
            ties,
            commands,
            inbox,
            watcher: None,
            sync: None,
            stopping: false,
        };
        service.start_sync();
        service
    }

    pub(super) fn request(&mut self, request: NotesRequest) {
        self.to_sync(super::sync::SyncInput::Touched);
        let result = match request {
            NotesRequest::Close(note) => {
                self.close(&note);
                Ok(())
            }
            NotesRequest::Flush => {
                self.save_due(true);
                Ok(())
            }
            NotesRequest::Search(query) => {
                self.search(query);
                Ok(())
            }
            other => self.fallible(other),
        };
        if let Err(message) = result {
            tracing::warn!(%message, "notes request refused");
            self.send(NotesUpdate::Failed { message });
        }
    }

    fn fallible(&mut self, request: NotesRequest) -> Result<(), String> {
        match request {
            NotesRequest::Open => self.open_app(),
            NotesRequest::ListFolder { root, folder } => self.list_folder(&root, folder.as_ref()),
            NotesRequest::OpenNote(note) => self.open_note(&note),
            NotesRequest::Edited { note, edits } => self.edited(&note, &edits),
            NotesRequest::Entity(key) => self.entity(key),
            NotesRequest::SaveEntity(record) => self.save_entity(&record),
            NotesRequest::Revisions(note) => self.list_revisions(note),
            NotesRequest::RestoreRevision { note, at_ms } => self.restore_revision(&note, at_ms),
            NotesRequest::Resolve { note, keep_mine } => self.resolve(&note, keep_mine),
            NotesRequest::TextcatOffer { accept } => self.answer_textcat(accept),
            NotesRequest::SetSettings(settings) => self.set_settings(settings),
            NotesRequest::SetEditSwitch { note, on } => self.set_edit_switch(note, on),
            NotesRequest::AddRoot(dir) => self.add_root(dir),
            NotesRequest::RemoveRoot(id) => self.remove_root(&id),
            NotesRequest::SetSync { root, library } => self.set_sync(&root, library.as_deref()),
            NotesRequest::StopSync(root) => self.stop_sync(&root),
            other => self.manage(other),
        }
    }

    /// Keep the config and share its ties.
    pub(super) fn config_changed(&self) -> Result<(), String> {
        self.ties.set(&self.config.chats, &self.config.edit_on);
        self.config.save(&self.paths.dir)
    }

    pub(super) fn tie(&mut self, agent: aura_core_types::AgentId, note: NoteRef) {
        self.config.chats.insert(agent.to_hex(), note.clone());
        if let Err(message) = self.config_changed() {
            self.send(NotesUpdate::Failed { message });
        }
        let agent = agent.to_hex();
        self.send(NotesUpdate::ChatStarted { note, agent });
    }

    /// Tell the UI `update`.
    pub(super) fn send(&self, update: NotesUpdate) {
        // A closed channel means the UI is gone; nobody is left to tell.
        // While stopping, an update that finds no room is dropped rather
        // than holding up the stop.
        let command = UiCommand::Notes(update);
        let _ = if self.stopping {
            self.commands.try_send(command).map_err(|_| ())
        } else {
            self.commands.blocking_send(command).map_err(|_| ())
        };
    }

    /// The roots changed: keep them, watch them, tell the UI.
    pub(super) fn roots_changed(&mut self) -> Result<(), String> {
        self.config.save(&self.paths.dir)?;
        self.roots = self.config.roots();
        self.sync_roots();
        self.start_watcher();
        self.indexed = false;
        self.send_roots();
        Ok(())
    }

    pub(super) const fn has_watcher(&self) -> bool {
        self.watcher.is_some()
    }

    pub(super) fn start_watcher(&mut self) {
        let inbox = self.inbox.clone();
        let started = NoteWatcher::start(&self.roots, move |change| {
            let _ = inbox.send(Input::Disk(change));
        });
        self.watcher = started.map_err(log("notes watcher")).ok();
    }

    /// The soonest a write of an open note is due.
    fn next_due(&self) -> Option<Instant> {
        self.open.values().filter_map(|live| live.save.due()).min()
    }

    /// Write every open note whose write is due (every unsaved one when
    /// `flush`).
    pub(super) fn save_due(&mut self, flush: bool) {
        let now = Instant::now();
        let due: Vec<(NoteRef, String)> = self
            .open
            .values_mut()
            .filter_map(|live| {
                live.write_due(now, flush)
                    .map(|text| (live.note.clone(), text))
            })
            .collect();
        for (note, text) in due {
            self.write(&note, &text);
        }
    }

    /// Write `text`, which `LiveNote::write_due` handed out, to `note`.
    pub(super) fn write(&mut self, note: &NoteRef, text: &str) {
        let Some(live) = self.open.get(note) else {
            return;
        };
        let result = save(&self.roots, note, &live.meta, text);
        let now = Instant::now();
        match result {
            Ok(written) => {
                self.own.wrote(note, written.clone());
                self.index.update(note, &written, text);
                if let Some(live) = self.open.get_mut(note) {
                    live.written(true, now);
                }
                self.typing_revision(note, text);
                self.to_sync(super::sync::SyncInput::Saved);
                self.send(NotesUpdate::Saved(note.clone()));
                self.rename_from_first_line(note, text);
            }
            Err(error) => {
                if let Some(live) = self.open.get_mut(note) {
                    live.written(false, now);
                }
                let message = error.to_string();
                self.send(NotesUpdate::SaveFailed {
                    note: note.clone(),
                    message,
                });
            }
        }
    }

    fn typing_revision(&self, note: &NoteRef, text: &str) {
        let Some(revisions) = &self.revisions else {
            return;
        };
        let now = now_ms();
        if revisions.typing_due(note, now).unwrap_or(false) {
            let _ = revisions
                .take(note, text, RevisionReason::Typing, now)
                .map_err(log("taking a revision"));
        }
    }

    /// Keep a copy of `note`'s text before something replaces it.
    pub(super) fn revision(&self, note: &NoteRef, text: &str, reason: RevisionReason) {
        if let Some(revisions) = &self.revisions {
            let _ = revisions
                .take(note, text, reason, now_ms())
                .map_err(log("taking a revision"));
        }
    }

    /// The hash of `bytes`, as the own-write filter keys them.
    pub(super) fn hash(bytes: &[u8]) -> String {
        digest(bytes)
    }
}

/// Now, in ms since the epoch.
pub(super) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
        })
}

/// Log a failure that doesn't stop Notes.
pub(super) fn log<E: std::fmt::Display>(what: &'static str) -> impl Fn(E) {
    move |error| tracing::warn!(%error, "{what} failed")
}
