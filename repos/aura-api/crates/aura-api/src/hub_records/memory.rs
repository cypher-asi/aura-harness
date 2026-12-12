//! [`MemoryHubRecords`]: a hub's record copy in memory, for tests that
//! run without Postgres. It keeps aura-db's rules that a hub relies on:
//! the lease, order, chain and split brain of a record; rows and blobs by
//! org, writer and table.

use super::{HubRecords, KeyedChange};
use async_trait::async_trait;
use aura_db::{
    AgentKey, BlobChunk, BlobChunkId, DbError, Head, KeyedRow, Lease, RecordRow, Table, Tenant,
    Uuid,
};
use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

type Org = Uuid;
type Scope = (Org, Uuid, i16);

#[derive(Default)]
struct Kept {
    leases: BTreeMap<(Org, [u8; 32]), (Uuid, Instant)>,
    records: BTreeMap<(Org, [u8; 32]), Vec<RecordRow>>,
    keyed: BTreeMap<Scope, BTreeMap<Vec<u8>, KeyedRow>>,
    blobs: BTreeMap<Scope, BTreeMap<(Vec<u8>, u32), BlobChunk>>,
}

/// [`HubRecords`] in memory.
#[doc(hidden)]
#[derive(Default)]
pub struct MemoryHubRecords {
    kept: Mutex<Kept>,
}

impl MemoryHubRecords {
    fn kept(&self) -> MutexGuard<'_, Kept> {
        // Every write leaves whole entries: a panic elsewhere spoils none.
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn hex(agent: AgentKey) -> String {
    agent.0.iter().map(|b| format!("{b:02x}")).collect()
}

fn head_of(rows: &[RecordRow]) -> Head {
    rows.last().map_or(Head { seq: 0, hash: None }, |row| Head {
        seq: row.seq,
        hash: Some(row.tx_hash.clone()),
    })
}

/// The rows of `rows` past what `kept` has, checking that those it has
/// are the same entries.
fn fresh<'a>(
    agent: &str,
    kept: &[RecordRow],
    rows: &'a [RecordRow],
) -> Result<&'a [RecordRow], DbError> {
    let mut skip = 0;
    for row in rows {
        let Some(have) = usize::try_from(row.seq)
            .ok()
            .and_then(|seq| seq.checked_sub(1))
            .and_then(|index| kept.get(index))
        else {
            break;
        };
        if have.tx_hash != row.tx_hash {
            return Err(DbError::SplitBrain {
                agent: agent.to_string(),
                seq: row.seq,
            });
        }
        skip += 1;
    }
    Ok(&rows[skip..])
}

#[async_trait]
impl HubRecords for MemoryHubRecords {
    async fn lease(
        &self,
        tenant: Tenant,
        agent: AgentKey,
        writer: Uuid,
        ttl: Duration,
    ) -> Result<Lease, DbError> {
        let mut kept = self.kept();
        let now = Instant::now();
        let key = (tenant.org_id, agent.0);
        if let Some((holder, until)) = kept.leases.get(&key) {
            if *holder != writer && *until > now {
                return Err(DbError::NotWriter { agent: hex(agent) });
            }
        }
        kept.leases.insert(key, (writer, now + ttl));
        Ok(Lease {
            agent,
            writer_id: writer,
        })
    }

    async fn head(&self, tenant: Tenant, agent: AgentKey) -> Result<Head, DbError> {
        let kept = self.kept();
        Ok(head_of(
            kept.records
                .get(&(tenant.org_id, agent.0))
                .map_or(&[], Vec::as_slice),
        ))
    }

    async fn heads(&self, tenant: Tenant) -> Result<Vec<(AgentKey, Head)>, DbError> {
        let kept = self.kept();
        Ok(kept
            .records
            .iter()
            .filter(|((org, _), rows)| *org == tenant.org_id && !rows.is_empty())
            .map(|((_, agent), rows)| (AgentKey(*agent), head_of(rows)))
            .collect())
    }

    async fn scan(
        &self,
        tenant: Tenant,
        agent: AgentKey,
        from: u64,
        limit: u32,
    ) -> Result<Vec<RecordRow>, DbError> {
        let kept = self.kept();
        let rows = kept.records.get(&(tenant.org_id, agent.0));
        Ok(rows
            .into_iter()
            .flatten()
            .filter(|row| row.seq >= from)
            .take(usize::try_from(limit).unwrap_or(usize::MAX))
            .cloned()
            .collect())
    }

    async fn append(
        &self,
        tenant: Tenant,
        lease: Lease,
        rows: &[RecordRow],
    ) -> Result<u64, DbError> {
        let agent = hex(lease.agent);
        let mut kept = self.kept();
        let key = (tenant.org_id, lease.agent.0);
        let holds = kept
            .leases
            .get(&key)
            .is_some_and(|(writer, until)| *writer == lease.writer_id && *until > Instant::now());
        if !holds {
            return Err(DbError::NotWriter { agent });
        }
        let record = kept.records.entry(key).or_default();
        let head = head_of(record);
        let new = fresh(&agent, record, rows)?;
        let Some(first) = new.first() else {
            return Ok(head.seq);
        };
        if first.seq != head.seq + 1 {
            return Err(DbError::OutOfOrder {
                agent,
                head: head.seq,
                got: first.seq,
            });
        }
        if first.prev_hash != head.hash {
            return Err(DbError::ChainBroken {
                agent,
                seq: first.seq,
            });
        }
        record.extend(new.iter().cloned());
        Ok(head_of(record).seq)
    }

    async fn keyed_digests(
        &self,
        tenant: Tenant,
        writer: Uuid,
        table: Table,
    ) -> Result<Vec<(Vec<u8>, Vec<u8>)>, DbError> {
        let kept = self.kept();
        Ok(kept
            .keyed
            .get(&(tenant.org_id, writer, table.code()))
            .into_iter()
            .flat_map(BTreeMap::values)
            .map(|row| (row.key.clone(), row.digest.clone()))
            .collect())
    }

    async fn keyed_rows(
        &self,
        tenant: Tenant,
        writer: Uuid,
        table: Table,
    ) -> Result<Vec<KeyedRow>, DbError> {
        let kept = self.kept();
        Ok(kept
            .keyed
            .get(&(tenant.org_id, writer, table.code()))
            .into_iter()
            .flat_map(BTreeMap::values)
            .cloned()
            .collect())
    }

    async fn sync_keyed(
        &self,
        tenant: Tenant,
        writer: Uuid,
        changes: &[KeyedChange],
    ) -> Result<(), DbError> {
        let mut kept = self.kept();
        for change in changes {
            let rows = kept
                .keyed
                .entry((tenant.org_id, writer, change.table.code()))
                .or_default();
            for row in &change.put {
                rows.insert(row.key.clone(), row.clone());
            }
            for key in &change.delete {
                rows.remove(key);
            }
        }
        Ok(())
    }

    async fn blob_ids(
        &self,
        tenant: Tenant,
        writer: Uuid,
        table: Table,
    ) -> Result<Vec<BlobChunkId>, DbError> {
        let kept = self.kept();
        Ok(kept
            .blobs
            .get(&(tenant.org_id, writer, table.code()))
            .into_iter()
            .flat_map(BTreeMap::values)
            .map(|chunk| BlobChunkId {
                hash: chunk.hash.clone(),
                chunk: chunk.chunk,
                digest: chunk.digest.clone(),
            })
            .collect())
    }

    async fn blob_body(
        &self,
        tenant: Tenant,
        writer: Uuid,
        table: Table,
        hash: &[u8],
        chunk: u32,
    ) -> Result<Option<Vec<u8>>, DbError> {
        let kept = self.kept();
        Ok(kept
            .blobs
            .get(&(tenant.org_id, writer, table.code()))
            .and_then(|chunks| chunks.get(&(hash.to_vec(), chunk)))
            .map(|chunk| chunk.body.clone()))
    }

    async fn put_blob(
        &self,
        tenant: Tenant,
        writer: Uuid,
        table: Table,
        chunk: &BlobChunk,
    ) -> Result<(), DbError> {
        self.kept()
            .blobs
            .entry((tenant.org_id, writer, table.code()))
            .or_default()
            .insert((chunk.hash.clone(), chunk.chunk), chunk.clone());
        Ok(())
    }

    async fn delete_blobs(
        &self,
        tenant: Tenant,
        writer: Uuid,
        table: Table,
        hashes: &[Vec<u8>],
    ) -> Result<(), DbError> {
        if let Some(chunks) = self
            .kept()
            .blobs
            .get_mut(&(tenant.org_id, writer, table.code()))
        {
            chunks.retain(|(hash, _), _| !hashes.contains(hash));
        }
        Ok(())
    }
}
