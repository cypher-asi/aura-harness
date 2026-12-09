//! Opening textcat's databases without touching them: each is copied,
//! with its `-wal` file, into a temporary folder, and the copy is opened
//! read-only.

use crate::error::{io, sqlite, ImportError};
use rusqlite::types::ValueRef;
use rusqlite::{Connection, OpenFlags};
use std::path::Path;
use tempfile::TempDir;

/// A read-only copy of a database; dropping it deletes the copy.
pub(crate) struct Copy {
    pub(crate) conn: Connection,
    _dir: TempDir,
}

/// Copy `path` (and `path-wal`) aside and open the copy.
pub(crate) fn open_copy(path: &Path) -> Result<Copy, ImportError> {
    let dir = tempfile::tempdir().map_err(io("making a folder for a copy of", path))?;
    let copy = dir.path().join("db.sqlite3");
    std::fs::copy(path, &copy).map_err(io("copying", path))?;
    let mut wal = path.as_os_str().to_owned();
    wal.push("-wal");
    let wal = std::path::PathBuf::from(wal);
    if wal.is_file() {
        std::fs::copy(&wal, dir.path().join("db.sqlite3-wal")).map_err(io("copying", &wal))?;
    }
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    // Read-write on the copy, so SQLite can replay the copied WAL; the
    // original is never opened.
    let conn = Connection::open_with_flags(&copy, flags).map_err(sqlite(path))?;
    conn.pragma_update(None, "query_only", true)
        .map_err(sqlite(path))?;
    Ok(Copy { conn, _dir: dir })
}

/// The column names of `table`; empty when there is no such table.
pub(crate) fn columns(conn: &Connection, table: &str) -> Result<Vec<String>, rusqlite::Error> {
    let mut stmt = conn.prepare("SELECT name FROM pragma_table_info(?1)")?;
    let names = stmt.query_map([table], |row| row.get::<_, String>(0))?;
    names.collect()
}

/// The first of `wanted` that `have` holds.
pub(crate) fn pick<'a>(have: &[String], wanted: &[&'a str]) -> Option<&'a str> {
    wanted
        .iter()
        .copied()
        .find(|name| have.iter().any(|h| h.eq_ignore_ascii_case(name)))
}

/// A cell as text: numbers in decimal, blobs as UTF-8 when they are.
pub(crate) fn text(value: ValueRef<'_>) -> Option<String> {
    match value {
        ValueRef::Null => None,
        ValueRef::Integer(n) => Some(n.to_string()),
        ValueRef::Real(x) => Some(x.to_string()),
        ValueRef::Text(bytes) | ValueRef::Blob(bytes) => {
            std::str::from_utf8(bytes).ok().map(str::to_owned)
        }
    }
}
