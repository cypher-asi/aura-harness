//! [`ShadowSync::verify_blobs`]: compare a domain's copied blob chunks
//! with the blobs its local rows name, opening every chunk. Only reads.

use super::{chunk_name, count, opens_to, referenced};
use crate::domains::sync::Digested;
use crate::domains::Domain;
use crate::{DomainCheck, ShadowError, ShadowSync};
use aura_db::{blob_chunk_body, blob_chunk_ids, BlobChunkId, Table, TenantTx};
use std::collections::{BTreeMap, HashMap};

impl ShadowSync {
    /// Fold `domain`'s chunks into `check`: a chunk a local blob names
    /// matches when it opens to that piece, is to sync when Postgres
    /// hasn't got it, and is bad otherwise; a copied chunk no local row
    /// names is to sync (the next pass deletes it) when it opens to the
    /// value its digest names, else bad.
    ///
    /// # Errors
    /// [`ShadowError::Db`] when Postgres can't be read.
    pub(crate) async fn verify_blobs(
        &self,
        check: &mut DomainCheck,
        domain: &dyn Domain,
        local: &BTreeMap<Table, Vec<Digested>>,
        tx: &mut TenantTx,
    ) -> Result<(), ShadowError> {
        let Some(source) = domain.blobs() else {
            return Ok(());
        };
        let wanted = referenced(source, local);
        for &table in domain.tables() {
            let ids = blob_chunk_ids(tx, self.writer, table).await?;
            check.remote_rows += count(ids.len());
            let mut theirs: HashMap<(Vec<u8>, u32), BlobChunkId> = ids
                .into_iter()
                .map(|id| ((id.hash.clone(), id.chunk), id))
                .collect();
            for blob in wanted.get(&table).into_iter().flat_map(BTreeMap::values) {
                for (index, piece) in blob.pieces.iter().enumerate() {
                    check.local_rows += 1;
                    let Ok(chunk) = u32::try_from(index) else {
                        break;
                    };
                    match theirs.remove(&(blob.hash.to_vec(), chunk)) {
                        None => check.to_sync += 1,
                        Some(id) if id.digest.as_slice() != piece => {
                            self.stale_or_bad_chunk(check, tx, table, &id).await?;
                        }
                        Some(id) => {
                            if self.chunk_opens_to(tx, table, &id, *piece).await? {
                                check.matching += 1;
                            } else {
                                note_bad(check, &id);
                            }
                        }
                    }
                }
            }
            for id in theirs.into_values() {
                self.stale_or_bad_chunk(check, tx, table, &id).await?;
            }
        }
        Ok(())
    }

    /// A copied chunk no local blob holds as it is: behind if it opens to
    /// the bytes its digest names, else bad.
    async fn stale_or_bad_chunk(
        &self,
        check: &mut DomainCheck,
        tx: &mut TenantTx,
        table: Table,
        id: &BlobChunkId,
    ) -> Result<(), ShadowError> {
        let consistent = match <[u8; 32]>::try_from(id.digest.as_slice()) {
            Ok(digest) => self.chunk_opens_to(tx, table, id, digest).await?,
            Err(_) => false,
        };
        if consistent {
            check.to_sync += 1;
        } else {
            note_bad(check, id);
        }
        Ok(())
    }

    async fn chunk_opens_to(
        &self,
        tx: &mut TenantTx,
        table: Table,
        id: &BlobChunkId,
        digest: [u8; 32],
    ) -> Result<bool, ShadowError> {
        let body = blob_chunk_body(tx, self.writer, table, &id.hash, id.chunk).await?;
        Ok(match body {
            Some(body) => opens_to(&self.cipher, body, digest).await,
            None => false,
        })
    }
}

fn note_bad(check: &mut DomainCheck, id: &BlobChunkId) {
    check.bad += 1;
    if check.first_bad.is_none() {
        check.first_bad = Some(chunk_name(&id.hash, id.chunk));
    }
}
