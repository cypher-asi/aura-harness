//! [`HubRecords`]: a cloud hub's record copy, kept by aura-api for it
//! (`docs/cloud-isolation.md` I4, decision D10). The hub sends sealed
//! bodies and their digests under its hub token (scope `hub:records`);
//! aura-api writes them with aura-db in the hub's tenant, as the hub's
//! own writer ([`writer_of`]). aura-api never opens a body: only the hub
//! holds the key they are sealed with.
//!
//! # Invariants
//!
//! - Every call runs in the tenant of the hub token, so row-level
//!   security keeps it in its user's org, and with the writer derived
//!   from its `hub_id`, so a hub never reads or writes another writer's
//!   rows: not a device's copy, not aura-api's own tables.
//! - aura-api's own tables (codes 50 to 55) are never reachable here
//!   ([`table`]).
//! - A record batch keeps aura-db's checks (lease, order, chain, split
//!   brain); one `keyed-sync`, a domain's tables, lands together.

mod memory;

pub use memory::MemoryHubRecords;

use async_trait::async_trait;
use aura_db::{
    AgentKey, BlobChunk, BlobChunkId, DbError, Head, KeyedRow, Lease, PgPool, RecordRow, Table,
    Tenant, TenantTx, Uuid,
};
use std::time::Duration;

/// The codes of aura-api's own tables, which no hub reaches.
const OWN_CODES: std::ops::RangeInclusive<i16> = 50..=55;

/// The writer a hub copies as: its `hub_id`. A moved hub (a new id) is a
/// new writer, which takes an agent's lease once the old one lapses.
#[must_use]
pub const fn writer_of(hub_id: Uuid) -> Uuid {
    hub_id
}

/// The table with `code`, if aura-db assigned it and it isn't one of
/// aura-api's own.
#[must_use]
pub fn table(code: i16) -> Option<Table> {
    if OWN_CODES.contains(&code) {
        return None;
    }
    aura_db::ASSIGNED
        .iter()
        .find(|(assigned, _)| *assigned == code)
        .map(|&(code, name)| Table::new(code, name))
}

/// What one table of a `keyed-sync` puts and deletes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyedChange {
    pub table: Table,
    pub put: Vec<KeyedRow>,
    pub delete: Vec<Vec<u8>>,
}

/// The record copy of a tenant's hub.
#[async_trait]
pub trait HubRecords: Send + Sync {
    /// Take or renew `writer`'s lease on `agent` for `ttl`.
    async fn lease(
        &self,
        tenant: Tenant,
        agent: AgentKey,
        writer: Uuid,
        ttl: Duration,
    ) -> Result<Lease, DbError>;

    /// `agent`'s head.
    async fn head(&self, tenant: Tenant, agent: AgentKey) -> Result<Head, DbError>;

    /// Every agent's head.
    async fn heads(&self, tenant: Tenant) -> Result<Vec<(AgentKey, Head)>, DbError>;

    /// Up to `limit` rows of `agent` from `from`.
    async fn scan(
        &self,
        tenant: Tenant,
        agent: AgentKey,
        from: u64,
        limit: u32,
    ) -> Result<Vec<RecordRow>, DbError>;

    /// Append `rows` under `lease`; the new head seq.
    async fn append(
        &self,
        tenant: Tenant,
        lease: Lease,
        rows: &[RecordRow],
    ) -> Result<u64, DbError>;

    /// `writer`'s keys and digests of `table`.
    async fn keyed_digests(
        &self,
        tenant: Tenant,
        writer: Uuid,
        table: Table,
    ) -> Result<Vec<(Vec<u8>, Vec<u8>)>, DbError>;

    /// `writer`'s rows of `table`.
    async fn keyed_rows(
        &self,
        tenant: Tenant,
        writer: Uuid,
        table: Table,
    ) -> Result<Vec<KeyedRow>, DbError>;

    /// Every table's puts and deletes of `changes` in `writer`'s rows,
    /// together: all land or none.
    async fn sync_keyed(
        &self,
        tenant: Tenant,
        writer: Uuid,
        changes: &[KeyedChange],
    ) -> Result<(), DbError>;

    /// `writer`'s blob chunks of `table`, without bodies.
    async fn blob_ids(
        &self,
        tenant: Tenant,
        writer: Uuid,
        table: Table,
    ) -> Result<Vec<BlobChunkId>, DbError>;

    /// One chunk's body.
    async fn blob_body(
        &self,
        tenant: Tenant,
        writer: Uuid,
        table: Table,
        hash: &[u8],
        chunk: u32,
    ) -> Result<Option<Vec<u8>>, DbError>;

    /// Keep `chunk`.
    async fn put_blob(
        &self,
        tenant: Tenant,
        writer: Uuid,
        table: Table,
        chunk: &BlobChunk,
    ) -> Result<(), DbError>;

    /// Delete `writer`'s blobs of `table` with these `hashes`.
    async fn delete_blobs(
        &self,
        tenant: Tenant,
        writer: Uuid,
        table: Table,
        hashes: &[Vec<u8>],
    ) -> Result<(), DbError>;
}

/// [`HubRecords`] in Postgres, through aura-db.
pub struct PgHubRecords {
    pool: PgPool,
}

impl PgHubRecords {
    /// Serve from `pool`.
    #[must_use]
    pub const fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    async fn tx(&self, tenant: Tenant) -> Result<TenantTx, DbError> {
        TenantTx::begin(&self.pool, tenant).await
    }
}

#[async_trait]
impl HubRecords for PgHubRecords {
    async fn lease(
        &self,
        tenant: Tenant,
        agent: AgentKey,
        writer: Uuid,
        ttl: Duration,
    ) -> Result<Lease, DbError> {
        let mut tx = self.tx(tenant).await?;
        let lease = aura_db::acquire_writer(&mut tx, agent, writer, ttl).await?;
        tx.commit().await?;
        Ok(lease)
    }

    async fn head(&self, tenant: Tenant, agent: AgentKey) -> Result<Head, DbError> {
        aura_db::head(&mut self.tx(tenant).await?, agent).await
    }

    async fn heads(&self, tenant: Tenant) -> Result<Vec<(AgentKey, Head)>, DbError> {
        aura_db::heads(&mut self.tx(tenant).await?).await
    }

    async fn scan(
        &self,
        tenant: Tenant,
        agent: AgentKey,
        from: u64,
        limit: u32,
    ) -> Result<Vec<RecordRow>, DbError> {
        aura_db::scan(&mut self.tx(tenant).await?, agent, from, limit).await
    }

    async fn append(
        &self,
        tenant: Tenant,
        lease: Lease,
        rows: &[RecordRow],
    ) -> Result<u64, DbError> {
        let mut tx = self.tx(tenant).await?;
        let head = aura_db::append(&mut tx, lease, rows).await?;
        tx.commit().await?;
        Ok(head)
    }

    async fn keyed_digests(
        &self,
        tenant: Tenant,
        writer: Uuid,
        table: Table,
    ) -> Result<Vec<(Vec<u8>, Vec<u8>)>, DbError> {
        aura_db::keyed_digests(&mut self.tx(tenant).await?, writer, table).await
    }

    async fn keyed_rows(
        &self,
        tenant: Tenant,
        writer: Uuid,
        table: Table,
    ) -> Result<Vec<KeyedRow>, DbError> {
        aura_db::keyed_rows(&mut self.tx(tenant).await?, writer, table).await
    }

    async fn sync_keyed(
        &self,
        tenant: Tenant,
        writer: Uuid,
        changes: &[KeyedChange],
    ) -> Result<(), DbError> {
        let mut tx = self.tx(tenant).await?;
        for change in changes {
            aura_db::put_keyed(&mut tx, writer, change.table, &change.put).await?;
            aura_db::delete_keyed(&mut tx, writer, change.table, &change.delete).await?;
        }
        tx.commit().await
    }

    async fn blob_ids(
        &self,
        tenant: Tenant,
        writer: Uuid,
        table: Table,
    ) -> Result<Vec<BlobChunkId>, DbError> {
        aura_db::blob_chunk_ids(&mut self.tx(tenant).await?, writer, table).await
    }

    async fn blob_body(
        &self,
        tenant: Tenant,
        writer: Uuid,
        table: Table,
        hash: &[u8],
        chunk: u32,
    ) -> Result<Option<Vec<u8>>, DbError> {
        aura_db::blob_chunk_body(&mut self.tx(tenant).await?, writer, table, hash, chunk).await
    }

    async fn put_blob(
        &self,
        tenant: Tenant,
        writer: Uuid,
        table: Table,
        chunk: &BlobChunk,
    ) -> Result<(), DbError> {
        let mut tx = self.tx(tenant).await?;
        aura_db::put_blob_chunk(&mut tx, writer, table, chunk).await?;
        tx.commit().await
    }

    async fn delete_blobs(
        &self,
        tenant: Tenant,
        writer: Uuid,
        table: Table,
        hashes: &[Vec<u8>],
    ) -> Result<(), DbError> {
        let mut tx = self.tx(tenant).await?;
        aura_db::delete_blobs(&mut tx, writer, table, hashes).await?;
        tx.commit().await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_assigned_tables_outside_aura_apis_own_are_reached() {
        assert_eq!(table(1).map(|t| t.name()), Some("agents"));
        for own in [50, 51, 52, 53, 54, 55] {
            assert!(table(own).is_none(), "{own}");
        }
        assert!(table(999).is_none());
        let hub = Uuid::from_u128(7);
        assert_eq!(writer_of(hub), hub);
    }
}
