//! [`ShadowSync::send_blobs`] and [`ShadowSync::prune_blobs`]: a domain's
//! blob chunks, before and after its rows.

use super::{count, opens_to, referenced, LocalBlob};
use crate::domains::stores::sessions::stored::read_piece;
use crate::domains::sync::Digested;
use crate::domains::Domain;
use crate::{ShadowError, ShadowSync};
use aura_db::{
    blob_chunk_body, blob_chunk_ids, delete_blobs, put_blob_chunk, BlobChunk, Table, TenantTx,
};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::ErrorKind;
use std::sync::Arc;

/// The zstd level chunks are packed at: quick, and most of the gain.
const LEVEL: i32 = 3;

/// The digests of the chunks Postgres has, by hash and index.
type Have = HashMap<(Vec<u8>, u32), Vec<u8>>;

impl ShadowSync {
    /// Send the chunks of `local`'s blobs that Postgres doesn't have, each
    /// in its own transaction; with `repair`, also open every copied one
    /// and send again any that isn't its piece. The chunks sent.
    ///
    /// # Errors
    /// [`ShadowError::Domain`] when a file can't be read or a chunk
    /// sealed; [`ShadowError::Db`] when Postgres fails, and then the chunks
    /// sent before stay.
    pub(crate) async fn send_blobs(
        &self,
        domain: &dyn Domain,
        local: &BTreeMap<Table, Vec<Digested>>,
        repair: bool,
    ) -> Result<u64, ShadowError> {
        let Some(source) = domain.blobs() else {
            return Ok(0);
        };
        let mut sent = 0;
        for (table, blobs) in referenced(source, local) {
            let have = self.chunk_ids(table).await?;
            for blob in blobs.values() {
                sent += self
                    .send_blob(domain.name(), table, blob, &have, repair)
                    .await?;
            }
        }
        Ok(sent)
    }

    /// Delete this writer's blobs of `domain`'s tables that no row of
    /// `local` names, in one transaction. The chunks deleted.
    ///
    /// # Errors
    /// [`ShadowError::Db`] when Postgres fails, and then nothing is
    /// deleted.
    pub(crate) async fn prune_blobs(
        &self,
        domain: &dyn Domain,
        local: &BTreeMap<Table, Vec<Digested>>,
    ) -> Result<u64, ShadowError> {
        let Some(source) = domain.blobs() else {
            return Ok(0);
        };
        let wanted = referenced(source, local);
        let mut tx = TenantTx::begin(&self.pool, self.tenant).await?;
        let mut deleted = 0;
        for &table in domain.tables() {
            let named = wanted.get(&table);
            let ids = blob_chunk_ids(&mut tx, self.writer, table).await?;
            let unnamed: Vec<_> = ids
                .iter()
                .filter(|id| {
                    <[u8; 32]>::try_from(id.hash.as_slice())
                        .map_or(true, |hash| !named.is_some_and(|n| n.contains_key(&hash)))
                })
                .collect();
            deleted += count(unnamed.len());
            let hashes: BTreeSet<Vec<u8>> = unnamed.into_iter().map(|id| id.hash.clone()).collect();
            let hashes: Vec<Vec<u8>> = hashes.into_iter().collect();
            delete_blobs(&mut tx, self.writer, table, &hashes).await?;
        }
        tx.commit().await?;
        Ok(deleted)
    }

    async fn chunk_ids(&self, table: Table) -> Result<Have, ShadowError> {
        let mut tx = TenantTx::begin(&self.pool, self.tenant).await?;
        Ok(blob_chunk_ids(&mut tx, self.writer, table)
            .await?
            .into_iter()
            .map(|id| ((id.hash, id.chunk), id.digest))
            .collect())
    }

    /// Send `blob`'s chunks that need it, stopping at the first piece
    /// that isn't what the listing hashed. The chunks sent.
    async fn send_blob(
        &self,
        domain: &'static str,
        table: Table,
        blob: &LocalBlob,
        have: &Have,
        repair: bool,
    ) -> Result<u64, ShadowError> {
        let mut sent = 0;
        for (index, piece) in blob.pieces.iter().enumerate() {
            let chunk = chunk_index(domain, index)?;
            let theirs = have.get(&(blob.hash.to_vec(), chunk));
            let needed = match theirs {
                None => true,
                Some(digest) if digest.as_slice() != piece => true,
                Some(_) => repair && !self.copied_opens(table, blob, chunk, *piece).await?,
            };
            if !needed {
                continue;
            }
            let Some(sealed) = self.sealed_chunk(domain, blob, chunk, *piece).await? else {
                tracing::debug!(
                    domain,
                    path = %blob.path.display(),
                    "a file changed since it was listed; sending it next pass"
                );
                break;
            };
            let mut tx = TenantTx::begin(&self.pool, self.tenant).await?;
            put_blob_chunk(&mut tx, self.writer, table, &sealed).await?;
            tx.commit().await?;
            sent += 1;
        }
        Ok(sent)
    }

    /// Whether the copied chunk `chunk` of `blob` opens to `piece`.
    async fn copied_opens(
        &self,
        table: Table,
        blob: &LocalBlob,
        chunk: u32,
        piece: [u8; 32],
    ) -> Result<bool, ShadowError> {
        let mut tx = TenantTx::begin(&self.pool, self.tenant).await?;
        let body = blob_chunk_body(&mut tx, self.writer, table, &blob.hash, chunk).await?;
        Ok(match body {
            Some(body) => opens_to(&self.cipher, body, piece).await,
            None => false,
        })
    }

    /// Chunk `chunk` of `blob` read from its file, packed and sealed, on
    /// the blocking pool; `None` when the file is gone or that piece isn't
    /// `piece` any more.
    async fn sealed_chunk(
        &self,
        domain: &'static str,
        blob: &LocalBlob,
        chunk: u32,
        piece: [u8; 32],
    ) -> Result<Option<BlobChunk>, ShadowError> {
        let cipher = Arc::clone(&self.cipher);
        let (path, size, hash) = (blob.path.clone(), blob.chunk, blob.hash);
        let failed = move |why: String| ShadowError::Domain { domain, why };
        tokio::task::spawn_blocking(move || {
            let plain = match read_piece(&path, size, chunk as usize) {
                Ok(plain) => plain,
                Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
                Err(e) => return Err(failed(format!("reading {}: {e}", path.display()))),
            };
            if cipher.digest(&plain) != piece {
                return Ok(None);
            }
            let packed = zstd::bulk::compress(&plain, LEVEL)
                .map_err(|e| failed(format!("packing a chunk: {e}")))?;
            let body = cipher
                .seal(&packed)
                .map_err(|e| failed(format!("sealing a chunk: {e}")))?;
            Ok(Some(BlobChunk {
                hash: hash.to_vec(),
                chunk,
                digest: piece.to_vec(),
                body,
            }))
        })
        .await
        .map_err(|e| ShadowError::Task(e.to_string()))?
    }
}

/// A piece's index as a chunk's.
fn chunk_index(domain: &'static str, index: usize) -> Result<u32, ShadowError> {
    u32::try_from(index).map_err(|_| ShadowError::Domain {
        domain,
        why: format!("a blob of more than {} chunks", u32::MAX),
    })
}
