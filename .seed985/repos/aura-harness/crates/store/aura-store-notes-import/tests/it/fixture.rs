//! A textcat home: `settings.json`, `entities.sqlite3` and
//! `chats.sqlite3`, and one root of notes.

use aura_core_notes::RootId;
use aura_store_notes::{Root, Roots};
use rusqlite::Connection;
use std::path::{Path, PathBuf};
use tempfile::TempDir;

pub struct Textcat {
    pub dir: TempDir,
    /// Held open, as a running textcat holds it, so its WAL stays
    _chats: Option<Connection>,
}

impl Textcat {
    pub fn home(&self) -> PathBuf {
        self.dir.path().join("config")
    }

    pub fn notes(&self) -> PathBuf {
        self.dir.path().join("notes")
    }

    pub fn roots(&self) -> Roots {
        Roots::new(vec![Root::new(RootId::new("notes").unwrap(), self.notes())])
    }
}

/// A textcat home with one root holding `a.md`, three entities (one with
/// no fields) and two chats (one of a note outside the root). The chats
/// database is in WAL mode with its last chat not checkpointed.
pub fn textcat() -> Textcat {
    let dir = tempfile::tempdir().unwrap();
    let mut fx = Textcat { dir, _chats: None };
    std::fs::create_dir_all(fx.home()).unwrap();
    std::fs::create_dir_all(fx.notes()).unwrap();
    std::fs::write(fx.notes().join("a.md"), "# A\n@Ana #plan").unwrap();
    write_settings(&fx);
    write_entities(&fx.home().join("entities.sqlite3"));
    fx._chats = Some(write_chats(&fx.home().join("chats.sqlite3"), &fx.notes()));
    fx
}

fn write_settings(fx: &Textcat) {
    let settings = serde_json::json!({
        "version": 2,
        "theme": "light",
        "workspace": {"roots": [fx.notes()], "expanded": [], "last_open_file": fx.notes().join("a.md")},
        "editor": {"markdown_mode": "live", "font_size": 16, "tab_size": 4},
        "ai": {"model": "claude-sonnet-4-5", "file_control": false, "max_tokens": 4096},
        "sync": {"links": [], "device_id": "device-1"}
    });
    std::fs::write(fx.home().join("settings.json"), settings.to_string()).unwrap();
}

fn write_entities(path: &Path) {
    let db = Connection::open(path).unwrap();
    db.execute_batch(
        "CREATE TABLE entity (id INTEGER PRIMARY KEY, kind TEXT, label TEXT, canonical_label TEXT, metadata TEXT);
         CREATE TABLE alias (entity_id INTEGER, alias TEXT);
         CREATE TABLE file (path TEXT, digest TEXT);
         INSERT INTO entity VALUES (1, 'Person', 'Ana Lopez', 'ana lopez', '{\"role\":\"design lead\",\"team\":7,\"empty\":\"\"}');
         INSERT INTO entity VALUES (2, 'Topic', 'plan', 'plan', '{}');
         INSERT INTO entity VALUES (3, 'Agent', 'claude', 'claude', NULL);
         INSERT INTO entity VALUES (4, 'Mystery', 'x', 'x', '{\"a\":\"b\"}');
         INSERT INTO alias VALUES (2, 'planning');",
    )
    .unwrap();
}

fn write_chats(path: &Path, notes: &Path) -> Connection {
    let db = Connection::open(path).unwrap();
    db.pragma_update(None, "journal_mode", "wal").unwrap();
    db.pragma_update(None, "wal_autocheckpoint", 0).unwrap();
    db.execute_batch(
        "CREATE TABLE chat (id TEXT PRIMARY KEY, document_path TEXT, title TEXT, model TEXT);
         CREATE TABLE turn (chat_id TEXT, position INTEGER, role TEXT, text TEXT, attached_name TEXT, tools TEXT);",
    )
    .unwrap();
    let inside = notes.join("a.md").display().to_string();
    db.execute(
        "INSERT INTO chat VALUES ('c1', ?1, 'About A', 'claude-haiku-4-5')",
        [&inside],
    )
    .unwrap();
    db.execute(
        "INSERT INTO chat VALUES ('c2', '/elsewhere/b.md', 'Elsewhere', NULL)",
        [],
    )
    .unwrap();
    db.execute_batch(
        "INSERT INTO turn VALUES ('c1', 2, 'assistant', 'Hello', NULL, '[]');
         INSERT INTO turn VALUES ('c1', 1, 'user', 'Hi', 'a.md', NULL);",
    )
    .unwrap();
    db
}
