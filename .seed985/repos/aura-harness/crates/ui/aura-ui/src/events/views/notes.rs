//! What the UI and the session say about the Notes app: one type each
//! way, carried by `UiEvent::Notes` and `UiCommand::Notes`. See
//! `docs/notes.md`.
//!
//! The editor keeps the text of the note it shows and sends each change
//! as edits ([`NotesRequest::Edited`]); the session keeps its own copy,
//! saves it on textcat's schedule and merges changes made outside. What
//! the session changes in the editor's text (a merged outside change, a
//! sidekick edit, a restored revision) comes back as edits of the text
//! the editor holds ([`NotesUpdate::Changed`]), applied as one undo step.

use aura_core_notes::chats::ArchivedChat;
use aura_core_notes::listing::{
    Backlink, ContentHit, EntitySummary, Revision, TrashEntry, TreeEntry,
};
use aura_core_notes::settings::NotesSettings;
use aura_core_notes::{
    Directive, EntityKey, EntityRecord, FileBody, FileMeta, NotePath, NoteRef, RootId, TextEdit,
};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// A request of the UI about notes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotesRequest {
    /// Notes came to the front: the roots, settings, Recent and the
    /// entity lists, and on the first run the offer to open textcat's
    /// roots
    Open,
    /// What is in `folder` of `root` (its top when `None`)
    ListFolder {
        /// The root
        root: RootId,
        /// The folder
        folder: Option<NotePath>,
    },
    /// Open a note in the editor
    OpenNote(NoteRef),
    /// The editor changed `note`'s text by `edits` (of the text before)
    Edited {
        /// The note
        note: NoteRef,
        /// The edits, sorted and apart
        edits: Vec<TextEdit>,
    },
    /// The editor let `note` go: save what is unsaved
    Close(NoteRef),
    /// Save every note now (Notes left, the app quitting)
    Flush,
    /// A new note in `folder` of `root`, named by the day, or `name`
    Create {
        /// The root
        root: RootId,
        /// The folder; the root's top when `None`
        folder: Option<NotePath>,
        /// Its name (from search's `+`); the day's when `None`
        name: Option<String>,
    },
    /// A new folder
    CreateFolder {
        /// The root
        root: RootId,
        /// Where; the root's top when `None`
        parent: Option<NotePath>,
        /// Its name
        name: String,
    },
    /// Rename a note or folder in its folder
    Rename {
        /// What
        note: NoteRef,
        /// Its new name
        name: String,
    },
    /// Move a note or folder
    Move {
        /// What
        note: NoteRef,
        /// To which root
        root: RootId,
        /// Into which folder; the root's top when `None`
        folder: Option<NotePath>,
    },
    /// Move a note or folder to the trash
    Trash(NoteRef),
    /// Recently deleted
    ListTrash,
    /// Put a trashed entry back
    Restore(String),
    /// Delete a trashed entry for good
    Purge(String),
    /// Take away an empty folder
    RemoveFolder(NoteRef),
    /// Add a folder as a root
    AddRoot(PathBuf),
    /// Take a root out of Notes (its folder is left alone)
    RemoveRoot(RootId),
    /// Names, labels and contents holding `query`
    Search(String),
    /// Details of an entity
    Entity(EntityKey),
    /// Save what Details holds about an entity
    SaveEntity(EntityRecord),
    /// A note's revisions
    Revisions(NoteRef),
    /// Put a revision back in the editor (a revision of the current text
    /// is taken first)
    RestoreRevision {
        /// The note
        note: NoteRef,
        /// Which revision
        at_ms: u64,
    },
    /// Settle a conflict with the disk
    Resolve {
        /// The note
        note: NoteRef,
        /// Keep the editor's text (`true`) or take the file's
        keep_mine: bool,
    },
    /// Answer the first run's offer to open textcat's roots and import
    TextcatOffer {
        /// Whether to
        accept: bool,
    },
    /// Change the Notes area of Settings
    SetSettings(NotesSettings),
    /// A new sidekick chat about `note`: an instance of the `sidekick`
    /// agent tied to it, put on screen
    NewChat(NoteRef),
    /// "Let the sidekick edit this note"
    SetEditSwitch {
        /// The note
        note: NoteRef,
        /// On or off
        on: bool,
    },
    /// Sync `root` with textcat's cloud, in the library called `library`
    /// (the folder's name when `None`): the one of that name, or a new one
    SetSync {
        /// The root
        root: RootId,
        /// The library's name
        library: Option<String>,
    },
    /// Stop syncing `root`; its files and its cloud library stay
    StopSync(RootId),
}

/// A root as the list shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RootView {
    /// Its id
    pub id: RootId,
    /// Its name
    pub name: String,
    /// Its folder
    pub dir: PathBuf,
}

/// A note opened in the editor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenedNoteView {
    /// The note
    pub note: NoteRef,
    /// Its meta (read-only, line endings)
    pub meta: FileMeta,
    /// Its text, or that it is binary
    pub body: FileBody,
    /// Whether the sidekick may edit it
    pub edit_switch: bool,
    /// Its sidekick chats, as agent ids in hex
    pub chats: Vec<String>,
    /// Its chats imported from textcat
    pub archived_chats: Vec<ArchivedChat>,
}

/// What a search found.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotesSearch {
    /// The query, as asked
    pub query: String,
    /// Notes whose name matches, best first
    pub names: Vec<NoteRef>,
    /// Entities whose label matches, best first
    pub entities: Vec<EntitySummary>,
    /// Notes whose text holds it
    pub contents: Vec<ContentHit>,
}

/// Details of an entity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntityDetail {
    /// Its key
    pub key: EntityKey,
    /// How much it is mentioned; `None` when no note does
    pub summary: Option<EntitySummary>,
    /// What the user wrote about it
    pub record: Option<EntityRecord>,
    /// Every mention
    pub backlinks: Vec<Backlink>,
    /// Directives to it, for an agent
    pub directives: Vec<(NoteRef, Directive)>,
}

/// The session's word to the UI about notes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotesUpdate {
    /// Every root, in order
    SetRoots(Vec<RootView>),
    /// The Notes area of Settings
    SetSettings(NotesSettings),
    /// What is in a folder
    Folder {
        /// The root
        root: RootId,
        /// The folder; the top when `None`
        folder: Option<NotePath>,
        /// Folders first, then files
        entries: Vec<TreeEntry>,
    },
    /// The most recently changed notes, newest first
    SetRecent(Vec<(NoteRef, TreeEntry)>),
    /// People, topics and agents
    SetEntities(Vec<EntitySummary>),
    /// A note opened
    Opened(Box<OpenedNoteView>),
    /// The session changed an open note's text by `edits` (of the text
    /// the editor holds): a merged outside change, a sidekick edit or a
    /// restored revision
    Changed {
        /// The note
        note: NoteRef,
        /// The edits, sorted and apart
        edits: Vec<TextEdit>,
        /// Who changed it
        by: ChangeSource,
    },
    /// `note` is on disk as the editor has it
    Saved(NoteRef),
    /// `note` couldn't be saved; it stays unsaved
    SaveFailed {
        /// The note
        note: NoteRef,
        /// Why
        message: String,
    },
    /// `note` changed on disk where the editor changed it too: writes
    /// stop until [`NotesRequest::Resolve`]
    Conflict {
        /// The note
        note: NoteRef,
        /// The file's text
        theirs: String,
    },
    /// `note` is gone from disk
    Removed(NoteRef),
    /// A note or folder moved (renamed, moved, or renamed from its first
    /// line)
    Moved {
        /// Where it was
        from: NoteRef,
        /// Where it is
        to: NoteRef,
    },
    /// A note was made: open it
    Created(NoteRef),
    /// Recently deleted, newest first
    SetTrash(Vec<TrashEntry>),
    /// What a search found
    Search(Box<NotesSearch>),
    /// Details of an entity
    Entity(Box<EntityDetail>),
    /// A note's revisions, newest first
    SetRevisions {
        /// The note
        note: NoteRef,
        /// Its revisions
        revisions: Vec<Revision>,
    },
    /// First run: textcat's roots were found; open them and import?
    TextcatOffer {
        /// textcat's roots
        roots: Vec<PathBuf>,
    },
    /// A sidekick chat about `note` started, as agent `agent` (hex)
    ChatStarted {
        /// The note
        note: NoteRef,
        /// The chat's agent
        agent: String,
    },
    /// `note`'s edit switch
    EditSwitch {
        /// The note
        note: NoteRef,
        /// On or off
        on: bool,
    },
    /// A root's sync
    Sync(RootSync),
    /// A request was refused
    Failed {
        /// Why, for the user
        message: String,
    },
}

/// A root's sync with textcat's cloud.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RootSync {
    /// The root
    pub root: RootId,
    /// Its library's name, while it syncs
    pub library: Option<String>,
    /// How it goes
    pub state: SyncStatus,
}

/// How a root's sync goes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncStatus {
    /// Not synced (the default)
    Off,
    /// Finding or making its library
    Linking,
    /// A pass is running
    Syncing,
    /// The last pass finished, at this time (ms since the epoch)
    Synced {
        /// When
        at_ms: u64,
    },
    /// The cloud can't be reached; it tries again
    Offline,
    /// Not signed in to zOS, or the sign-in lapsed: sync waits for one
    SignedOut,
    /// Its library was deleted in the cloud; it stopped
    LibraryGone,
    /// Its folder is missing; it waits for it
    MissingFolder,
    /// The last pass failed, for this reason; it tries again
    Failed {
        /// Why, for the user
        message: String,
    },
}

/// Who changed a note's text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeSource {
    /// A change on disk, merged
    Disk,
    /// The sidekick's `edit_note`
    Sidekick,
    /// A revision put back
    Revision,
    /// The conflict settled for the file
    Resolved,
}
