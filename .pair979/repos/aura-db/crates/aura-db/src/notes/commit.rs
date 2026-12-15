//! [`commit_notes`]: a device's changes to one library, all or nothing.

use super::{decide_commit, file, Decision, FileRow, NoteChange, NoteCommit, NoteFile};
use crate::tenant::failed;
use crate::{queries, DbError, TenantTx};
use std::collections::{BTreeMap, HashMap};
use std::time::{SystemTime, UNIX_EPOCH};
use uuid::Uuid;

/// Commit `changes` to `library`, in order, each decided by
/// [`decide_commit`] against what the library holds then (earlier changes
/// of the batch included). `None` when the library isn't the tenant's.
///
/// The library's row is locked until `tx` ends, so commits to it run one
/// at a time; the objects the changes name are share-locked, so no sweep
/// removes them before `tx` commits. Nothing is written until the caller
/// commits `tx`.
///
/// # Errors
/// [`DbError::Query`] when a statement fails.
pub async fn commit_notes(
    tx: &mut TenantTx,
    library: Uuid,
    changes: &[NoteChange],
) -> Result<Option<Vec<NoteCommit>>, DbError> {
    let Some(seq) = lock_library(tx, library).await? else {
        return Ok(None);
    };
    let paths: Vec<&str> = changes.iter().map(|c| c.path.as_str()).collect();
    let current = files_at(tx, library, &paths).await?;
    let hashes: Vec<&str> = changes.iter().filter_map(|c| c.sha256.as_deref()).collect();
    let stored = lock_stored(tx, &hashes).await?;
    let mut batch = Batch {
        seq,
        current,
        stored,
        written: BTreeMap::new(),
    };
    let results = changes.iter().map(|change| batch.apply(change)).collect();
    if !batch.written.is_empty() {
        put_files(tx, library, batch.written.values()).await?;
        move_library(tx, library, batch.seq).await?;
    }
    Ok(Some(results))
}

/// A commit in progress: what the library holds as each change lands.
struct Batch {
    /// The library's last commit number so far.
    seq: i64,
    /// The batch's paths as they are now.
    current: HashMap<String, NoteFile>,
    /// The stored objects the batch names, with their sizes.
    stored: HashMap<String, i64>,
    /// What the batch writes, one row per path (its last state).
    written: BTreeMap<String, NoteFile>,
}

impl Batch {
    fn apply(&mut self, change: &NoteChange) -> NoteCommit {
        let size = change
            .sha256
            .as_ref()
            .and_then(|h| self.stored.get(h))
            .copied();
        let path = change.path.clone();
        match decide_commit(self.current.get(&path), change, size.is_some()) {
            Decision::Write { version } => {
                self.seq += 1;
                let new = NoteFile {
                    path: path.clone(),
                    sha256: change.sha256.clone(),
                    size: size.unwrap_or(0),
                    version,
                    seq: self.seq,
                    updated_at_ms: now_ms(),
                };
                self.current.insert(path.clone(), new.clone());
                self.written.insert(path.clone(), new);
                NoteCommit::Committed {
                    path,
                    version,
                    seq: self.seq,
                }
            }
            Decision::Nothing => NoteCommit::Committed {
                path,
                version: 0,
                seq: 0,
            },
            Decision::Conflict => NoteCommit::Conflict {
                current: self.current.get(&path).cloned(),
                path,
            },
            Decision::MissingObject => NoteCommit::MissingObject { path },
        }
    }
}

async fn lock_library(tx: &mut TenantTx, library: Uuid) -> Result<Option<i64>, DbError> {
    let tenant = tx.tenant();
    sqlx::query_scalar(queries::LOCK_NOTE_LIBRARY)
        .bind(tenant.org_id)
        .bind(tenant.user_id)
        .bind(library)
        .fetch_optional(tx.conn())
        .await
        .map_err(|e| failed("lock a note library", &e))
}

async fn files_at(
    tx: &mut TenantTx,
    library: Uuid,
    paths: &[&str],
) -> Result<HashMap<String, NoteFile>, DbError> {
    let tenant = tx.tenant();
    let rows: Vec<FileRow> = sqlx::query_as(queries::NOTE_FILES_AT)
        .bind(tenant.org_id)
        .bind(tenant.user_id)
        .bind(library)
        .bind(paths)
        .fetch_all(tx.conn())
        .await
        .map_err(|e| failed("read note files", &e))?;
    Ok(rows
        .into_iter()
        .map(|row| {
            let file = file(row);
            (file.path.clone(), file)
        })
        .collect())
}

async fn lock_stored(tx: &mut TenantTx, hashes: &[&str]) -> Result<HashMap<String, i64>, DbError> {
    if hashes.is_empty() {
        return Ok(HashMap::new());
    }
    let tenant = tx.tenant();
    let rows: Vec<(String, i64)> = sqlx::query_as(queries::LOCK_STORED_NOTE_OBJECTS)
        .bind(tenant.org_id)
        .bind(tenant.user_id)
        .bind(hashes)
        .fetch_all(tx.conn())
        .await
        .map_err(|e| failed("lock note objects", &e))?;
    Ok(rows.into_iter().collect())
}

async fn put_files(
    tx: &mut TenantTx,
    library: Uuid,
    files: impl Iterator<Item = &NoteFile>,
) -> Result<(), DbError> {
    let (mut paths, mut versions, mut hashes, mut sizes, mut seqs) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for file in files {
        paths.push(file.path.as_str());
        versions.push(file.version);
        hashes.push(file.sha256.as_deref());
        sizes.push(file.size);
        seqs.push(file.seq);
    }
    let tenant = tx.tenant();
    sqlx::query(queries::PUT_NOTE_FILES)
        .bind(tenant.org_id)
        .bind(tenant.user_id)
        .bind(library)
        .bind(paths)
        .bind(versions)
        .bind(hashes)
        .bind(sizes)
        .bind(seqs)
        .execute(tx.conn())
        .await
        .map_err(|e| failed("write note files", &e))?;
    Ok(())
}

async fn move_library(tx: &mut TenantTx, library: Uuid, seq: i64) -> Result<(), DbError> {
    let tenant = tx.tenant();
    sqlx::query(queries::MOVE_NOTE_LIBRARY)
        .bind(tenant.org_id)
        .bind(tenant.user_id)
        .bind(library)
        .bind(seq)
        .execute(tx.conn())
        .await
        .map_err(|e| failed("move a note library's commit number", &e))?;
    Ok(())
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
        })
}
