//! Keyed rows: the small, mutable stores of section 1 (the registry, an
//! agent's settings, placements...), each row a sealed body under its
//! natural key, copied by one data directory (`docs/postgres-migration.md`,
//! section 8, phase 5).
//!
//! # Invariants
//!
//! - Every row is the tenant's and one writer's: each query binds both,
//!   so one data directory's copy never reads or deletes another's.
//! - A [`Table`]'s code is stable and never reused: [`crate::ASSIGNED`]
//!   lists every code given out, and its tests keep them unique and fixed.
//! - [`put_keyed`] and [`delete_keyed`] run in the caller's [`TenantTx`],
//!   so a pass lands whole or not at all.
//! - Bodies are opaque: the harness seals them; `digest` is its keyed
//!   hash of the plain body.

use crate::tenant::failed;
use crate::{queries, DbError, TenantTx};
use uuid::Uuid;

/// Most rows sent in one statement.
const PUT_BATCH: usize = 500;

/// The table a keyed row belongs to: one of a store's tables (section
/// 2.2), stored as `kind`.
///
/// A store declares its own tables, in its own module, with
/// [`Table::new`]; nothing here lists them, so stores written in
/// parallel add no line to a shared list. The codes given out so far are
/// [`crate::ASSIGNED`], whose tests keep them unique and keep a landed
/// code from moving. Ordered by code, then name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Table {
    code: i16,
    name: &'static str,
}

impl Table {
    /// The table stored as `kind` `code`, named `name` in section 2.2.
    /// A code must be positive (the column's `CHECK (kind > 0)`); a
    /// constant that isn't fails to compile.
    ///
    /// # Panics
    /// When `code` is not positive: at compile time for a constant.
    #[must_use]
    pub const fn new(code: i16, name: &'static str) -> Self {
        assert!(code > 0, "a keyed_rows code must be positive");
        Self { code, name }
    }

    /// The table's stable code, stored as `kind`.
    #[must_use]
    pub const fn code(self) -> i16 {
        self.code
    }

    /// The table's name in section 2.2.
    #[must_use]
    pub const fn name(self) -> &'static str {
        self.name
    }
}

/// One keyed row: its key, the keyed hash of its plain body, and the
/// sealed body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyedRow {
    pub key: Vec<u8>,
    pub digest: Vec<u8>,
    pub body: Vec<u8>,
}

/// The keys and digests of `writer`'s rows of `table`, by key.
///
/// # Errors
/// [`DbError::Query`] when the statement fails.
pub async fn keyed_digests(
    tx: &mut TenantTx,
    writer: Uuid,
    table: Table,
) -> Result<Vec<(Vec<u8>, Vec<u8>)>, DbError> {
    let org_id = tx.tenant().org_id;
    sqlx::query_as(queries::KEYED_DIGESTS)
        .bind(org_id)
        .bind(writer)
        .bind(table.code())
        .fetch_all(tx.conn())
        .await
        .map_err(|e| failed("read keyed digests", &e))
}

/// `writer`'s rows of `table`, whole, by key.
///
/// # Errors
/// [`DbError::Query`] when the statement fails.
pub async fn keyed_rows(
    tx: &mut TenantTx,
    writer: Uuid,
    table: Table,
) -> Result<Vec<KeyedRow>, DbError> {
    let org_id = tx.tenant().org_id;
    let rows: Vec<(Vec<u8>, Vec<u8>, Vec<u8>)> = sqlx::query_as(queries::KEYED_ROWS)
        .bind(org_id)
        .bind(writer)
        .bind(table.code())
        .fetch_all(tx.conn())
        .await
        .map_err(|e| failed("read keyed rows", &e))?;
    Ok(rows
        .into_iter()
        .map(|(key, digest, body)| KeyedRow { key, digest, body })
        .collect())
}

/// Read an existing row and keep it locked through this transaction.
/// Absence does not lock the key. Use this for conditional updates only.
///
/// # Errors
/// [`DbError::Query`] when the statement fails.
pub async fn lock_keyed(
    tx: &mut TenantTx,
    writer: Uuid,
    table: Table,
    key: &[u8],
) -> Result<Option<Vec<u8>>, DbError> {
    sqlx::query_scalar(queries::LOCK_KEYED)
        .bind(tx.tenant().org_id)
        .bind(writer)
        .bind(table.code())
        .bind(key)
        .fetch_optional(tx.conn())
        .await
        .map_err(|e| failed("lock keyed row", &e))
}

/// Put `rows` in `writer`'s `table`, replacing rows with the same key,
/// in `tx`, which the caller commits.
///
/// # Errors
/// [`DbError::InvalidBatch`] for a digest that isn't 32 bytes;
/// [`DbError::Query`] when a statement fails.
pub async fn put_keyed(
    tx: &mut TenantTx,
    writer: Uuid,
    table: Table,
    rows: &[KeyedRow],
) -> Result<(), DbError> {
    if let Some(row) = rows.iter().find(|row| row.digest.len() != 32) {
        return Err(DbError::InvalidBatch {
            agent: table.name().to_string(),
            why: format!("a digest of {} bytes, not 32", row.digest.len()),
        });
    }
    let tenant = tx.tenant();
    for batch in rows.chunks(PUT_BATCH) {
        let keys: Vec<&[u8]> = batch.iter().map(|r| r.key.as_slice()).collect();
        let digests: Vec<&[u8]> = batch.iter().map(|r| r.digest.as_slice()).collect();
        let bodies: Vec<&[u8]> = batch.iter().map(|r| r.body.as_slice()).collect();
        sqlx::query(queries::PUT_KEYED)
            .bind(tenant.org_id)
            .bind(tenant.user_id)
            .bind(writer)
            .bind(table.code())
            .bind(keys)
            .bind(digests)
            .bind(bodies)
            .execute(tx.conn())
            .await
            .map_err(|e| failed("put keyed rows", &e))?;
    }
    Ok(())
}

/// Delete `writer`'s rows of `table` with these `keys`, in `tx`.
///
/// # Errors
/// [`DbError::Query`] when the statement fails.
pub async fn delete_keyed(
    tx: &mut TenantTx,
    writer: Uuid,
    table: Table,
    keys: &[Vec<u8>],
) -> Result<(), DbError> {
    if keys.is_empty() {
        return Ok(());
    }
    let org_id = tx.tenant().org_id;
    sqlx::query(queries::DELETE_KEYED)
        .bind(org_id)
        .bind(writer)
        .bind(table.code())
        .bind(keys)
        .execute(tx.conn())
        .await
        .map_err(|e| failed("delete keyed rows", &e))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables_order_by_code_and_read_back_what_they_were_given() {
        let (one, two) = (Table::new(2, "b"), Table::new(10, "a"));
        assert!(one < two, "by code, not name");
        assert_eq!((two.code(), two.name()), (10, "a"));
        assert_eq!(one, Table::new(2, "b"));
    }

    #[test]
    #[should_panic(expected = "positive")]
    fn a_code_that_isnt_positive_is_refused() {
        let _ = Table::new(0, "zero");
    }
}
