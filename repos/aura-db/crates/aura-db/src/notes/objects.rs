//! Note objects: which contents the tenant holds, and when they can go.
//!
//! An object row is made (or touched) before its bytes are sent to Blob
//! and marked stored after, so a row that isn't stored reads as missing
//! and the device sends it again. A touched row is out of a sweep's reach
//! for its grace period, which outlasts any upload.

use crate::tenant::failed;
use crate::{queries, DbError, TenantTx};
use std::time::Duration;

/// The stored objects among `hashes`, with their sizes.
///
/// # Errors
/// [`DbError::Query`] when the statement fails.
pub async fn stored_note_objects(
    tx: &mut TenantTx,
    hashes: &[String],
) -> Result<Vec<(String, i64)>, DbError> {
    if hashes.is_empty() {
        return Ok(Vec::new());
    }
    let tenant = tx.tenant();
    sqlx::query_as(queries::STORED_NOTE_OBJECTS)
        .bind(tenant.org_id)
        .bind(tenant.user_id)
        .bind(hashes)
        .fetch_all(tx.conn())
        .await
        .map_err(|e| failed("read note objects", &e))
}

/// Make the object `sha256` of `size` bytes, or move its touch to now;
/// whether it is stored already.
///
/// # Errors
/// [`DbError::Query`] when the statement fails.
pub async fn touch_note_object(
    tx: &mut TenantTx,
    sha256: &str,
    size: i64,
) -> Result<bool, DbError> {
    let tenant = tx.tenant();
    sqlx::query_scalar(queries::TOUCH_NOTE_OBJECT)
        .bind(tenant.org_id)
        .bind(tenant.user_id)
        .bind(sha256)
        .bind(size)
        .fetch_one(tx.conn())
        .await
        .map_err(|e| failed("touch a note object", &e))
}

/// Mark the object `sha256` stored: its bytes are in Blob.
///
/// # Errors
/// [`DbError::Query`] when the statement fails.
pub async fn mark_note_object_stored(tx: &mut TenantTx, sha256: &str) -> Result<(), DbError> {
    let tenant = tx.tenant();
    sqlx::query(queries::MARK_NOTE_OBJECT_STORED)
        .bind(tenant.org_id)
        .bind(tenant.user_id)
        .bind(sha256)
        .execute(tx.conn())
        .await
        .map_err(|e| failed("mark a note object stored", &e))?;
    Ok(())
}

/// The bytes of the tenant's stored objects.
///
/// # Errors
/// [`DbError::Query`] when the statement fails.
pub async fn note_bytes_used(tx: &mut TenantTx) -> Result<i64, DbError> {
    let tenant = tx.tenant();
    sqlx::query_scalar(queries::NOTE_BYTES_USED)
        .bind(tenant.org_id)
        .bind(tenant.user_id)
        .fetch_one(tx.conn())
        .await
        .map_err(|e| failed("count note bytes", &e))
}

/// Up to `limit` objects no file names that weren't touched for `grace`,
/// locked until `tx` ends; objects another transaction holds are passed
/// over. The caller removes their bytes, then [`delete_note_objects`]
/// them in the same `tx`.
///
/// # Errors
/// [`DbError::Query`] when the statement fails.
pub async fn sweep_note_objects(
    tx: &mut TenantTx,
    grace: Duration,
    limit: i64,
) -> Result<Vec<String>, DbError> {
    let tenant = tx.tenant();
    sqlx::query_scalar(queries::SWEEP_NOTE_OBJECTS)
        .bind(tenant.org_id)
        .bind(tenant.user_id)
        .bind(grace.as_secs_f64())
        .bind(limit)
        .fetch_all(tx.conn())
        .await
        .map_err(|e| failed("find unused note objects", &e))
}

/// Mark the objects `hashes` not stored: their bytes may be gone (a
/// removal that failed partway), so they read as missing and a device
/// sends them again. A sweep still finds them while no file names them.
///
/// # Errors
/// [`DbError::Query`] when the statement fails.
pub async fn unstore_note_objects(tx: &mut TenantTx, hashes: &[String]) -> Result<(), DbError> {
    if hashes.is_empty() {
        return Ok(());
    }
    let tenant = tx.tenant();
    sqlx::query(queries::UNSTORE_NOTE_OBJECTS)
        .bind(tenant.org_id)
        .bind(tenant.user_id)
        .bind(hashes)
        .execute(tx.conn())
        .await
        .map_err(|e| failed("unmark note objects", &e))?;
    Ok(())
}

/// Forget the objects `hashes`.
///
/// # Errors
/// [`DbError::Query`] when the statement fails.
pub async fn delete_note_objects(tx: &mut TenantTx, hashes: &[String]) -> Result<(), DbError> {
    if hashes.is_empty() {
        return Ok(());
    }
    let tenant = tx.tenant();
    sqlx::query(queries::DELETE_NOTE_OBJECTS)
        .bind(tenant.org_id)
        .bind(tenant.user_id)
        .bind(hashes)
        .execute(tx.conn())
        .await
        .map_err(|e| failed("forget note objects", &e))?;
    Ok(())
}
