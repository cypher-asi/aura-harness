//! Notes: each user's synced note folders ("libraries"), the files in
//! them, and the contents kept for them (`migrations/0005_notes.sql`).
//! aura-api serves them to the desktop app's Notes sync
//! (`repos/aura-api/README.md`, "Notes").
//!
//! # Invariants
//!
//! - Every statement binds the tenant's org and user, and the tables'
//!   policies bind both too: one user never reads or writes another's
//!   notes, even in a shared org.
//! - A library's commits run one at a time ([`commit_notes`] locks its
//!   row), so its commit numbers (`seq`) become visible in order and a
//!   reader that kept the last number it saw misses nothing.
//! - A file names only an object that is stored: [`commit_notes`]
//!   share-locks the objects it uses, and [`sweep_note_objects`] skips
//!   locked rows and any object a file still names.
//! - A deletion stays as a tombstone (no hash), so every device sees it.

mod commit;
mod objects;

pub use commit::commit_notes;
pub use objects::{
    delete_note_objects, mark_note_object_stored, note_bytes_used, stored_note_objects,
    sweep_note_objects, touch_note_object, unstore_note_objects,
};

use crate::tenant::failed;
use crate::{queries, DbError, TenantTx};
use uuid::Uuid;

/// A synced folder, found by its name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteLibrary {
    pub library_id: Uuid,
    pub name: String,
    /// When it was made, in ms since the epoch.
    pub created_at_ms: i64,
}

/// A path's latest state in a library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteFile {
    pub path: String,
    /// Its contents' SHA-256 (lowercase hex); `None` for a deletion.
    pub sha256: Option<String>,
    /// Its size in bytes; 0 for a deletion.
    pub size: i64,
    /// Bumped by every commit to the path, from 1.
    pub version: i32,
    /// The library's commit number that last wrote it.
    pub seq: i64,
    /// When it was last written, in ms since the epoch.
    pub updated_at_ms: i64,
}

/// One page of a library's changes feed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotePage {
    /// Files written after the number asked for, oldest first.
    pub files: Vec<NoteFile>,
    /// Whether more follow.
    pub more: bool,
}

/// One change a device commits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteChange {
    pub path: String,
    /// The version the device last agreed on; 0 for a path it never saw.
    pub base_version: i32,
    /// The new contents' SHA-256; `None` deletes the path.
    pub sha256: Option<String>,
}

/// What a commit did with one change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoteCommit {
    /// Written as `version` at commit `seq`. A deletion of a path that
    /// never had a row is `version` 0 and `seq` 0: nothing to delete.
    Committed {
        path: String,
        version: i32,
        seq: i64,
    },
    /// The path's version isn't the change's base: another device
    /// changed it first. `current` is what the library holds.
    Conflict {
        path: String,
        current: Option<NoteFile>,
    },
    /// The change names contents that aren't stored.
    MissingObject { path: String },
}

/// What to do with one change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// Write the path as `version`.
    Write { version: i32 },
    /// A deletion of a path with no row: done, nothing written.
    Nothing,
    /// The base is stale.
    Conflict,
    /// The contents aren't stored.
    MissingObject,
}

/// What to do with `change` to a path that is `current` in its library,
/// its contents stored when `object_stored`.
///
/// The base must be the path's version (0 when it has no row); a write
/// is that version plus one.
#[must_use]
pub fn decide_commit(
    current: Option<&NoteFile>,
    change: &NoteChange,
    object_stored: bool,
) -> Decision {
    if change.sha256.is_some() && !object_stored {
        return Decision::MissingObject;
    }
    let fits = match current {
        None => change.base_version == 0,
        Some(file) => change.base_version > 0 && file.version == change.base_version,
    };
    if !fits {
        return Decision::Conflict;
    }
    if current.is_none() && change.sha256.is_none() {
        return Decision::Nothing;
    }
    Decision::Write {
        version: change.base_version.saturating_add(1),
    }
}

/// The tenant's note libraries, by name.
///
/// # Errors
/// [`DbError::Query`] when the statement fails.
pub async fn note_libraries(tx: &mut TenantTx) -> Result<Vec<NoteLibrary>, DbError> {
    let tenant = tx.tenant();
    let rows: Vec<(Uuid, String, i64)> = sqlx::query_as(queries::NOTE_LIBRARIES)
        .bind(tenant.org_id)
        .bind(tenant.user_id)
        .fetch_all(tx.conn())
        .await
        .map_err(|e| failed("read note libraries", &e))?;
    Ok(rows.into_iter().map(library).collect())
}

/// The tenant's library called `name`, made when there is none, and
/// whether it was made. Two devices linking the same name at once meet
/// on one library.
///
/// # Errors
/// [`DbError::Query`] when a statement fails (a name the table's check
/// refuses included).
pub async fn ensure_note_library(
    tx: &mut TenantTx,
    name: &str,
) -> Result<(NoteLibrary, bool), DbError> {
    let tenant = tx.tenant();
    let made: Option<Uuid> = sqlx::query_scalar(queries::INSERT_NOTE_LIBRARY)
        .bind(tenant.org_id)
        .bind(tenant.user_id)
        .bind(Uuid::now_v7())
        .bind(name)
        .fetch_optional(tx.conn())
        .await
        .map_err(|e| failed("make a note library", &e))?;
    let row: (Uuid, String, i64) = sqlx::query_as(queries::NOTE_LIBRARY_NAMED)
        .bind(tenant.org_id)
        .bind(tenant.user_id)
        .bind(name)
        .fetch_one(tx.conn())
        .await
        .map_err(|e| failed("find a note library", &e))?;
    Ok((library(row), made.is_some()))
}

/// Up to `limit` files of `library` written after commit `since`, oldest
/// first; `None` when the library isn't the tenant's.
///
/// # Errors
/// [`DbError::Query`] when a statement fails.
pub async fn note_changes(
    tx: &mut TenantTx,
    library: Uuid,
    since: i64,
    limit: i64,
) -> Result<Option<NotePage>, DbError> {
    let tenant = tx.tenant();
    let seq: Option<i64> = sqlx::query_scalar(queries::NOTE_LIBRARY_SEQ)
        .bind(tenant.org_id)
        .bind(tenant.user_id)
        .bind(library)
        .fetch_optional(tx.conn())
        .await
        .map_err(|e| failed("find a note library", &e))?;
    if seq.is_none() {
        return Ok(None);
    }
    let rows: Vec<FileRow> = sqlx::query_as(queries::NOTE_CHANGES)
        .bind(tenant.org_id)
        .bind(tenant.user_id)
        .bind(library)
        .bind(since)
        .bind(limit.saturating_add(1))
        .fetch_all(tx.conn())
        .await
        .map_err(|e| failed("read note changes", &e))?;
    let mut files: Vec<NoteFile> = rows.into_iter().map(file).collect();
    let more = i64::try_from(files.len()).is_ok_and(|len| len > limit);
    files.truncate(usize::try_from(limit).unwrap_or(0));
    Ok(Some(NotePage { files, more }))
}

/// A file as the queries read it.
pub(crate) type FileRow = (String, Option<String>, i64, i32, i64, i64);

pub(crate) fn file((path, sha256, size, version, seq, updated_at_ms): FileRow) -> NoteFile {
    NoteFile {
        path,
        sha256,
        size,
        version,
        seq,
        updated_at_ms,
    }
}

fn library((library_id, name, created_at_ms): (Uuid, String, i64)) -> NoteLibrary {
    NoteLibrary {
        library_id,
        name,
        created_at_ms,
    }
}

#[cfg(test)]
mod tests;
