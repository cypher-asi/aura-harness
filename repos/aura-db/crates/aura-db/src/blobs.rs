//! Blobs: the large values of the stores, content-addressed and deduped,
//! in chunks of up to 8 MB (`docs/postgres-migration.md`, section 2.4,
//! D8).
//!
//! # Invariants
//!
//! - Every chunk is the tenant's and one writer's, and belongs to one
//!   [`Table`]: each query binds all three, so one data directory or store
//!   never reads or deletes another's.
//! - A chunk is its own statement: the caller puts each in a transaction
//!   of its own, so an interrupted copy keeps what it sent and resumes
//!   with only what is missing.
//! - Bodies are opaque: the harness compresses and seals them; `hash` and
//!   `digest` are its keyed hashes of the whole value and of the chunk.

use crate::tenant::failed;
use crate::{queries, DbError, Table, TenantTx};
use uuid::Uuid;

/// One chunk of a blob: the blob's hash, the chunk's index, the keyed hash
/// of its plain bytes, and its sealed body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlobChunk {
    pub hash: Vec<u8>,
    pub chunk: u32,
    pub digest: Vec<u8>,
    pub body: Vec<u8>,
}

/// Which chunk of which blob, and its digest: a chunk without its body.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BlobChunkId {
    pub hash: Vec<u8>,
    pub chunk: u32,
    pub digest: Vec<u8>,
}

/// The chunks `writer` has of `table`'s blobs, without bodies, by hash
/// and index.
///
/// # Errors
/// [`DbError::Query`] when the statement fails.
pub async fn blob_chunk_ids(
    tx: &mut TenantTx,
    writer: Uuid,
    table: Table,
) -> Result<Vec<BlobChunkId>, DbError> {
    let org_id = tx.tenant().org_id;
    let rows: Vec<(Vec<u8>, i32, Vec<u8>)> = sqlx::query_as(queries::BLOB_CHUNK_IDS)
        .bind(org_id)
        .bind(writer)
        .bind(table.code())
        .fetch_all(tx.conn())
        .await
        .map_err(|e| failed("read blob chunk ids", &e))?;
    Ok(rows
        .into_iter()
        .filter_map(|(hash, chunk, digest)| {
            // The column's check keeps `chunk` at 0 or more.
            let chunk = u32::try_from(chunk).ok()?;
            Some(BlobChunkId {
                hash,
                chunk,
                digest,
            })
        })
        .collect())
}

/// The sealed body of chunk `chunk` of `writer`'s blob `hash` of `table`,
/// if Postgres has it.
///
/// # Errors
/// [`DbError::Query`] when the statement fails.
pub async fn blob_chunk_body(
    tx: &mut TenantTx,
    writer: Uuid,
    table: Table,
    hash: &[u8],
    chunk: u32,
) -> Result<Option<Vec<u8>>, DbError> {
    let org_id = tx.tenant().org_id;
    sqlx::query_scalar(queries::BLOB_CHUNK_BODY)
        .bind(org_id)
        .bind(writer)
        .bind(table.code())
        .bind(hash)
        .bind(index(table, chunk)?)
        .fetch_optional(tx.conn())
        .await
        .map_err(|e| failed("read a blob chunk", &e))
}

/// Put `chunk` in `writer`'s blobs of `table`, replacing a chunk with the
/// same hash and index (a repair), in `tx`, which the caller commits.
///
/// # Errors
/// [`DbError::InvalidBatch`] for a hash or digest that isn't 32 bytes, or
/// an index past `i32::MAX`; [`DbError::Query`] when the statement fails.
pub async fn put_blob_chunk(
    tx: &mut TenantTx,
    writer: Uuid,
    table: Table,
    chunk: &BlobChunk,
) -> Result<(), DbError> {
    if chunk.hash.len() != 32 || chunk.digest.len() != 32 {
        return Err(DbError::InvalidBatch {
            agent: table.name().to_string(),
            why: format!(
                "a blob hash of {} bytes and a chunk digest of {}, not 32",
                chunk.hash.len(),
                chunk.digest.len()
            ),
        });
    }
    let tenant = tx.tenant();
    sqlx::query(queries::PUT_BLOB_CHUNK)
        .bind(tenant.org_id)
        .bind(tenant.user_id)
        .bind(writer)
        .bind(table.code())
        .bind(chunk.hash.as_slice())
        .bind(index(table, chunk.chunk)?)
        .bind(chunk.digest.as_slice())
        .bind(chunk.body.as_slice())
        .execute(tx.conn())
        .await
        .map_err(|e| failed("put a blob chunk", &e))?;
    Ok(())
}

/// Delete every chunk of `writer`'s blobs of `table` with these `hashes`,
/// in `tx`.
///
/// # Errors
/// [`DbError::Query`] when the statement fails.
pub async fn delete_blobs(
    tx: &mut TenantTx,
    writer: Uuid,
    table: Table,
    hashes: &[Vec<u8>],
) -> Result<(), DbError> {
    if hashes.is_empty() {
        return Ok(());
    }
    let org_id = tx.tenant().org_id;
    sqlx::query(queries::DELETE_BLOBS)
        .bind(org_id)
        .bind(writer)
        .bind(table.code())
        .bind(hashes)
        .execute(tx.conn())
        .await
        .map_err(|e| failed("delete blobs", &e))?;
    Ok(())
}

/// `chunk` as the column holds it.
fn index(table: Table, chunk: u32) -> Result<i32, DbError> {
    i32::try_from(chunk).map_err(|_| DbError::InvalidBatch {
        agent: table.name().to_string(),
        why: format!("a blob chunk index of {chunk}, past {}", i32::MAX),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_index_past_the_column_is_refused() {
        assert_eq!(index(Table::new(20, "sessions"), 7).unwrap(), 7);
        let err = index(Table::new(20, "sessions"), u32::MAX).unwrap_err();
        assert!(matches!(err, DbError::InvalidBatch { .. }), "{err:?}");
    }
}
