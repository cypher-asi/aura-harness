//! [`Remote`]: where the copy goes. Postgres itself ([`PgRemote`], with
//! a `DATABASE_URL`), or anything else that keeps aura-db's rows for one
//! tenant, such as aura-api's `/v1/hub/records` routes for a cloud hub
//! (`docs/cloud-isolation.md` I4), which holds no database credential.
//!
//! Each call is one transaction of its own. What the sync needs atomic
//! is: one batch of a record (aura-db's `append` checks its head, chain
//! and lease itself), and one domain's puts and deletes across its tables
//! ([`Remote::sync_keyed`]).

use async_trait::async_trait;
use aura_db::AgentKey;
use aura_db::{
    BlobChunk, BlobChunkId, DbError, Head, KeyedRow, Lease, PgPool, RecordRow, Table, Tenant,
    TenantTx, Uuid,
};
use std::time::Duration;

/// What one table of a domain's pass puts and deletes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableChange {
    pub table: Table,
    pub put: Vec<KeyedRow>,
    pub delete: Vec<Vec<u8>>,
}

/// The rows of one tenant, wherever they are kept.
#[async_trait]
pub trait Remote: Send + Sync {
    /// Take, or renew, `writer`'s lease on `agent` for `ttl`.
    async fn acquire_writer(
        &self,
        agent: AgentKey,
        writer: Uuid,
        ttl: Duration,
    ) -> Result<Lease, DbError>;

    /// `agent`'s head.
    async fn head(&self, agent: AgentKey) -> Result<Head, DbError>;

    /// Every agent's head.
    async fn heads(&self) -> Result<Vec<(AgentKey, Head)>, DbError>;

    /// Up to `limit` of `agent`'s rows from `from` on.
    async fn scan(&self, agent: AgentKey, from: u64, limit: u32)
        -> Result<Vec<RecordRow>, DbError>;

    /// Append `rows` under `lease`.
    async fn append(&self, lease: Lease, rows: &[RecordRow]) -> Result<u64, DbError>;

    /// `writer`'s keys and digests of `table`.
    async fn keyed_digests(
        &self,
        writer: Uuid,
        table: Table,
    ) -> Result<Vec<(Vec<u8>, Vec<u8>)>, DbError>;

    /// `writer`'s rows of `table`, whole.
    async fn keyed_rows(&self, writer: Uuid, table: Table) -> Result<Vec<KeyedRow>, DbError>;

    /// Every table's puts and deletes of `changes` in `writer`'s rows,
    /// together: all land or none.
    async fn sync_keyed(&self, writer: Uuid, changes: &[TableChange]) -> Result<(), DbError>;

    /// `writer`'s chunks of `table`'s blobs, without bodies.
    async fn blob_chunk_ids(&self, writer: Uuid, table: Table)
        -> Result<Vec<BlobChunkId>, DbError>;

    /// The body of chunk `chunk` of blob `hash`, if kept.
    async fn blob_chunk_body(
        &self,
        writer: Uuid,
        table: Table,
        hash: &[u8],
        chunk: u32,
    ) -> Result<Option<Vec<u8>>, DbError>;

    /// Keep `chunk`.
    async fn put_blob_chunk(
        &self,
        writer: Uuid,
        table: Table,
        chunk: &BlobChunk,
    ) -> Result<(), DbError>;

    /// Delete `writer`'s blobs of `table` with these `hashes`.
    async fn delete_blobs(
        &self,
        writer: Uuid,
        table: Table,
        hashes: &[Vec<u8>],
    ) -> Result<(), DbError>;
}

/// [`Remote`] in Postgres, as `tenant`.
pub struct PgRemote {
    pool: PgPool,
    tenant: Tenant,
}

impl PgRemote {
    /// `pool`'s database, as `tenant`.
    #[must_use]
    pub const fn new(pool: PgPool, tenant: Tenant) -> Self {
        Self { pool, tenant }
    }

    async fn tx(&self) -> Result<TenantTx, DbError> {
        TenantTx::begin(&self.pool, self.tenant).await
    }
}

#[async_trait]
impl Remote for PgRemote {
    async fn acquire_writer(
        &self,
        agent: AgentKey,
        writer: Uuid,
        ttl: Duration,
    ) -> Result<Lease, DbError> {
        let mut tx = self.tx().await?;
        let lease = aura_db::acquire_writer(&mut tx, agent, writer, ttl).await?;
        tx.commit().await?;
        Ok(lease)
    }

    async fn head(&self, agent: AgentKey) -> Result<Head, DbError> {
        aura_db::head(&mut self.tx().await?, agent).await
    }

    async fn heads(&self) -> Result<Vec<(AgentKey, Head)>, DbError> {
        aura_db::heads(&mut self.tx().await?).await
    }

    async fn scan(
        &self,
        agent: AgentKey,
        from: u64,
        limit: u32,
    ) -> Result<Vec<RecordRow>, DbError> {
        aura_db::scan(&mut self.tx().await?, agent, from, limit).await
    }

    async fn append(&self, lease: Lease, rows: &[RecordRow]) -> Result<u64, DbError> {
        let mut tx = self.tx().await?;
        let appended = aura_db::append(&mut tx, lease, rows).await?;
        tx.commit().await?;
        Ok(appended)
    }

    async fn keyed_digests(
        &self,
        writer: Uuid,
        table: Table,
    ) -> Result<Vec<(Vec<u8>, Vec<u8>)>, DbError> {
        aura_db::keyed_digests(&mut self.tx().await?, writer, table).await
    }

    async fn keyed_rows(&self, writer: Uuid, table: Table) -> Result<Vec<KeyedRow>, DbError> {
        aura_db::keyed_rows(&mut self.tx().await?, writer, table).await
    }

    async fn sync_keyed(&self, writer: Uuid, changes: &[TableChange]) -> Result<(), DbError> {
        let mut tx = self.tx().await?;
        for change in changes {
            aura_db::put_keyed(&mut tx, writer, change.table, &change.put).await?;
            aura_db::delete_keyed(&mut tx, writer, change.table, &change.delete).await?;
        }
        tx.commit().await
    }

    async fn blob_chunk_ids(
        &self,
        writer: Uuid,
        table: Table,
    ) -> Result<Vec<BlobChunkId>, DbError> {
        aura_db::blob_chunk_ids(&mut self.tx().await?, writer, table).await
    }

    async fn blob_chunk_body(
        &self,
        writer: Uuid,
        table: Table,
        hash: &[u8],
        chunk: u32,
    ) -> Result<Option<Vec<u8>>, DbError> {
        aura_db::blob_chunk_body(&mut self.tx().await?, writer, table, hash, chunk).await
    }

    async fn put_blob_chunk(
        &self,
        writer: Uuid,
        table: Table,
        chunk: &BlobChunk,
    ) -> Result<(), DbError> {
        let mut tx = self.tx().await?;
        aura_db::put_blob_chunk(&mut tx, writer, table, chunk).await?;
        tx.commit().await
    }

    async fn delete_blobs(
        &self,
        writer: Uuid,
        table: Table,
        hashes: &[Vec<u8>],
    ) -> Result<(), DbError> {
        let mut tx = self.tx().await?;
        aura_db::delete_blobs(&mut tx, writer, table, hashes).await?;
        tx.commit().await
    }
}
