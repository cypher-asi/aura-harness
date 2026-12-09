//! # aura-store-notes-import
//!
//! Layer: store
//!
//! textcat's own data, read once for the Notes app (`docs/notes.md`):
//!
//! - `settings.json`: your roots and the editor and assistant settings;
//! - `entities.sqlite3`: the fields you wrote about people, topics,
//!   agents and files in textcat's inspector (the rest of that database
//!   is rebuilt from the notes, so it isn't read);
//! - `chats.sqlite3`: your past sidekick chats, the only copy of them,
//!   which become read-only transcripts.
//!
//! # Invariants
//!
//! * textcat's files are never written. Each database is copied (with its
//!   `-wal` file, so what textcat hasn't checkpointed yet is read too)
//!   into a temporary folder and the copy is opened read-only.
//! * Reading is tolerant: columns are looked up by name, a missing table
//!   reads as empty, and a row that can't be read is counted as skipped,
//!   never fatal. Only a file that isn't a database or JSON at all fails.
//! * The import returns data and stores nothing; the app writes it with
//!   `put_missing` and `import`, which never replace what Aura has.
//!
//! This is the only crate with SQLite (`rusqlite`, bundled).
#![forbid(unsafe_code)]

mod chats;
mod entities;
mod error;
mod settings;
mod sqlite;

pub use error::ImportError;
pub use settings::{read as read_settings, TextcatSettings};

use aura_core_notes::chats::ArchivedChat;
use aura_core_notes::EntityRecord;
use aura_store_notes::Roots;
use std::path::{Path, PathBuf};
use workspace_hack as _;

/// Where textcat keeps its data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextcatHome {
    /// `settings.json`
    pub settings: PathBuf,
    /// `entities.sqlite3`, if there is one
    pub entities: Option<PathBuf>,
    /// `chats.sqlite3`, if there is one
    pub chats: Option<PathBuf>,
}

impl TextcatHome {
    /// textcat's data in `dir`, if `dir` holds its `settings.json`. The
    /// databases are looked for beside it and in `data_dir`.
    #[must_use]
    pub fn in_dir(dir: &Path, data_dir: Option<&Path>) -> Option<Self> {
        let settings = dir.join("settings.json");
        if !settings.is_file() {
            return None;
        }
        let find = |name: &str| {
            [Some(dir), data_dir]
                .into_iter()
                .flatten()
                .map(|d| d.join(name))
                .find(|path| path.is_file())
        };
        Some(Self {
            entities: find("entities.sqlite3"),
            chats: find("chats.sqlite3"),
            settings,
        })
    }

    /// textcat's data on this computer: `~/.config/textcat` (where
    /// textcat keeps it on every platform), else the platform's config
    /// folder; the databases beside it or in the platform's data folder.
    #[must_use]
    pub fn discover() -> Option<Self> {
        let data = dirs::data_dir().map(|d| d.join("textcat"));
        let mut candidates = Vec::new();
        if let Some(home) = dirs::home_dir() {
            candidates.push(home.join(".config").join("textcat"));
        }
        if let Some(config) = dirs::config_dir() {
            candidates.push(config.join("textcat"));
        }
        candidates
            .iter()
            .find_map(|dir| Self::in_dir(dir, data.as_deref()))
    }
}

/// What an import read.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TextcatImport {
    /// The settings, roots included
    pub settings: TextcatSettings,
    /// Each entity with fields or aliases written in textcat
    pub entities: Vec<EntityRecord>,
    /// Each chat whose note is in one of the roots
    pub chats: Vec<ArchivedChat>,
    /// Rows passed over: unreadable, or a chat of a note outside every
    /// root
    pub skipped: usize,
}

/// Read textcat's data at `home`. Chats are tied to notes through
/// `roots`: those whose note is in none are skipped. `now_ms` stamps the
/// entity records.
///
/// # Errors
/// [`ImportError`] when the settings file or a database can't be read at
/// all.
pub fn import(
    home: &TextcatHome,
    roots: &Roots,
    now_ms: u64,
) -> Result<TextcatImport, ImportError> {
    let settings = settings::read(&home.settings)?;
    let mut out = TextcatImport {
        settings,
        ..TextcatImport::default()
    };
    if let Some(path) = &home.entities {
        let (entities, skipped) = entities::read(path, now_ms)?;
        out.entities = entities;
        out.skipped += skipped;
    }
    if let Some(path) = &home.chats {
        let (chats, skipped) = chats::read(path, roots)?;
        out.chats = chats;
        out.skipped += skipped;
    }
    tracing::info!(
        entities = out.entities.len(),
        chats = out.chats.len(),
        skipped = out.skipped,
        "read textcat's data"
    );
    Ok(out)
}
