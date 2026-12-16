//! The kernel record on Postgres: each agent's append-only log and its
//! head, with the invariants `aura-store-db` keeps locally
//! (docs/postgres-migration.md, section 3.1).
//!
//! # Invariants
//!
//! - **Atomic.** [`append`] runs in the caller's [`TenantTx`], so the
//!   entries, the head move and anything else the caller writes there
//!   land together or not at all.
//! - **Ordered.** A batch must run on from the head: its seqs contiguous
//!   from `head + 1`, its hashes chained from the head's. The head row is
//!   locked (`FOR UPDATE`) across the check and the write, so concurrent
//!   appends serialize and none leaves a gap or a duplicate.
//! - **One writer.** Appends need the agent's live lease ([`Lease`]),
//!   taken with [`acquire_writer`]; a second writer is refused until the
//!   first gives it back or it lapses.
//! - **Idempotent.** Entries a batch repeats with the same hash (a retried
//!   flush) are skipped; the same seq with another hash is
//!   [`DbError::SplitBrain`], and nothing is written.
//! - **Replay.** [`scan`] returns the exact bytes appended, in seq order.
//!
//! Bodies are opaque: the harness seals them before they get here.

use crate::tenant::failed;
use crate::{queries, DbError, TenantTx};
use std::time::Duration;
use uuid::Uuid;

/// An agent's id, the 32 bytes of the harness's `AgentId`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AgentKey(pub [u8; 32]);

impl AgentKey {
    fn hex(self) -> String {
        self.0.iter().map(|b| format!("{b:02x}")).collect()
    }
}

/// One record entry as stored: its seq, hashes, kind and sealed body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordRow {
    pub seq: u64,
    pub tx_hash: Vec<u8>,
    /// The entry before's `tx_hash`; `None` for the first
    pub prev_hash: Option<Vec<u8>>,
    pub kind: i16,
    pub body: Vec<u8>,
}

/// An agent's head: its last seq (0 for none) and that entry's hash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Head {
    pub seq: u64,
    pub hash: Option<Vec<u8>>,
}

/// A stored entry's columns: seq, tx hash, prev hash, kind, body.
type EntryColumns = (i64, Vec<u8>, Option<Vec<u8>>, i16, Vec<u8>);

/// The right to append to one agent, held by one writer until it lapses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lease {
    pub agent: AgentKey,
    pub writer_id: Uuid,
}

/// Take, or renew, the lease on `agent` for `writer_id`, for `ttl`. The
/// agent's head is made the first time.
///
/// # Errors
/// [`DbError::NotWriter`] while another writer's lease is live.
pub async fn acquire_writer(
    tx: &mut TenantTx,
    agent: AgentKey,
    writer_id: Uuid,
    ttl: Duration,
) -> Result<Lease, DbError> {
    let tenant = tx.tenant();
    sqlx::query(queries::ENSURE_HEAD)
        .bind(tenant.org_id)
        .bind(tenant.user_id)
        .bind(&agent.0[..])
        .execute(tx.conn())
        .await
        .map_err(|e| failed("make the agent's head", &e))?;
    let taken: Option<i64> = sqlx::query_scalar(queries::ACQUIRE_WRITER)
        .bind(tenant.org_id)
        .bind(&agent.0[..])
        .bind(writer_id)
        .bind(ttl.as_secs_f64())
        .fetch_optional(tx.conn())
        .await
        .map_err(|e| failed("take the writer lease", &e))?;
    match taken {
        Some(_) => Ok(Lease { agent, writer_id }),
        None => Err(DbError::NotWriter { agent: agent.hex() }),
    }
}

/// Give `lease` back, so another writer may take it at once.
///
/// # Errors
/// [`DbError::Query`] when the statement fails.
pub async fn release_writer(tx: &mut TenantTx, lease: Lease) -> Result<(), DbError> {
    let org_id = tx.tenant().org_id;
    sqlx::query(queries::RELEASE_WRITER)
        .bind(org_id)
        .bind(&lease.agent.0[..])
        .bind(lease.writer_id)
        .execute(tx.conn())
        .await
        .map_err(|e| failed("release the writer lease", &e))?;
    Ok(())
}

/// Append `rows` to `lease`'s agent in `tx`, which the caller commits.
/// Returns the new head seq.
///
/// # Errors
/// [`DbError::NotWriter`], [`DbError::OutOfOrder`],
/// [`DbError::ChainBroken`], [`DbError::SplitBrain`] or
/// [`DbError::InvalidBatch`] as the module's invariants say; the caller's
/// transaction should then be dropped.
pub async fn append(tx: &mut TenantTx, lease: Lease, rows: &[RecordRow]) -> Result<u64, DbError> {
    let agent = lease.agent.hex();
    check_batch(&agent, rows)?;
    let head = lock_head(tx, lease).await?;
    let fresh = skip_repeated(tx, lease, &head, rows).await?;
    let Some(first) = fresh.first() else {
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
    insert(tx, lease, fresh).await?;
    let last = fresh.last().map_or(first, |row| row);
    let tenant = tx.tenant();
    sqlx::query(queries::MOVE_HEAD)
        .bind(tenant.org_id)
        .bind(&lease.agent.0[..])
        .bind(seq_param(&agent, last.seq)?)
        .bind(&last.tx_hash)
        .execute(tx.conn())
        .await
        .map_err(|e| failed("move the head", &e))?;
    Ok(last.seq)
}

/// `agent`'s head; seq 0 when it has none yet.
///
/// # Errors
/// [`DbError::Query`] when the statement fails.
pub async fn head(tx: &mut TenantTx, agent: AgentKey) -> Result<Head, DbError> {
    let org_id = tx.tenant().org_id;
    let row: Option<(i64, Option<Vec<u8>>)> = sqlx::query_as(queries::HEAD)
        .bind(org_id)
        .bind(&agent.0[..])
        .fetch_optional(tx.conn())
        .await
        .map_err(|e| failed("read the head", &e))?;
    Ok(row.map_or(Head { seq: 0, hash: None }, |(seq, hash)| Head {
        seq: u64::try_from(seq).unwrap_or(0),
        hash,
    }))
}

/// Up to `limit` of `agent`'s entries from `from_seq`, in seq order.
///
/// # Errors
/// [`DbError::Query`] when the statement fails.
pub async fn scan(
    tx: &mut TenantTx,
    agent: AgentKey,
    from_seq: u64,
    limit: u32,
) -> Result<Vec<RecordRow>, DbError> {
    let org_id = tx.tenant().org_id;
    let from = seq_param(&agent.hex(), from_seq)?;
    let rows: Vec<EntryColumns> = sqlx::query_as(queries::SCAN)
        .bind(org_id)
        .bind(&agent.0[..])
        .bind(from)
        .bind(i64::from(limit))
        .fetch_all(tx.conn())
        .await
        .map_err(|e| failed("scan the record", &e))?;
    Ok(rows
        .into_iter()
        .map(|(seq, tx_hash, prev_hash, kind, body)| RecordRow {
            seq: u64::try_from(seq).unwrap_or(0),
            tx_hash,
            prev_hash,
            kind,
            body,
        })
        .collect())
}

/// Every agent of the tenant's org with a head, by agent id. Agents whose
/// id isn't 32 bytes (the schema refuses those) are left out.
///
/// # Errors
/// [`DbError::Query`] when the statement fails.
pub async fn heads(tx: &mut TenantTx) -> Result<Vec<(AgentKey, Head)>, DbError> {
    let org_id = tx.tenant().org_id;
    let rows: Vec<(Vec<u8>, i64, Option<Vec<u8>>)> = sqlx::query_as(queries::HEADS)
        .bind(org_id)
        .fetch_all(tx.conn())
        .await
        .map_err(|e| failed("read the heads", &e))?;
    Ok(rows
        .into_iter()
        .filter_map(|(agent, seq, hash)| {
            let key = AgentKey(<[u8; 32]>::try_from(agent.as_slice()).ok()?);
            let seq = u64::try_from(seq).unwrap_or(0);
            Some((key, Head { seq, hash }))
        })
        .collect())
}

/// Refuse a batch that is empty, not contiguous or not chained within
/// itself, before anything is sent.
fn check_batch(agent: &str, rows: &[RecordRow]) -> Result<(), DbError> {
    if rows.is_empty() {
        return Err(DbError::InvalidBatch {
            agent: agent.to_string(),
            why: "the batch is empty".to_string(),
        });
    }
    for pair in rows.windows(2) {
        let (before, after) = (&pair[0], &pair[1]);
        if after.seq != before.seq + 1 {
            return Err(DbError::InvalidBatch {
                agent: agent.to_string(),
                why: format!("entry {} follows {}", after.seq, before.seq),
            });
        }
        if after.prev_hash.as_deref() != Some(before.tx_hash.as_slice()) {
            return Err(DbError::ChainBroken {
                agent: agent.to_string(),
                seq: after.seq,
            });
        }
    }
    Ok(())
}

/// The head, locked until `tx` ends; refused unless `lease` is live.
async fn lock_head(tx: &mut TenantTx, lease: Lease) -> Result<Head, DbError> {
    let org_id = tx.tenant().org_id;
    let row: Option<(i64, Option<Vec<u8>>, Option<bool>)> = sqlx::query_as(queries::LOCK_HEAD)
        .bind(org_id)
        .bind(&lease.agent.0[..])
        .bind(lease.writer_id)
        .fetch_optional(tx.conn())
        .await
        .map_err(|e| failed("lock the head", &e))?;
    match row {
        Some((seq, hash, Some(true))) => Ok(Head {
            seq: u64::try_from(seq).unwrap_or(0),
            hash,
        }),
        _ => Err(DbError::NotWriter {
            agent: lease.agent.hex(),
        }),
    }
}

/// `rows` without the ones already stored with the same hash; refused when
/// one is stored with another.
async fn skip_repeated<'r>(
    tx: &mut TenantTx,
    lease: Lease,
    head: &Head,
    rows: &'r [RecordRow],
) -> Result<&'r [RecordRow], DbError> {
    let agent = lease.agent.hex();
    let repeated = rows.iter().take_while(|row| row.seq <= head.seq).count();
    if repeated == 0 {
        return Ok(rows);
    }
    let (first, last) = (rows[0].seq, rows[repeated - 1].seq);
    let org_id = tx.tenant().org_id;
    let stored: Vec<(i64, Vec<u8>)> = sqlx::query_as(queries::ENTRY_HASHES)
        .bind(org_id)
        .bind(&lease.agent.0[..])
        .bind(seq_param(&agent, first)?)
        .bind(seq_param(&agent, last)?)
        .fetch_all(tx.conn())
        .await
        .map_err(|e| failed("read the stored hashes", &e))?;
    for row in &rows[..repeated] {
        let same = stored
            .iter()
            .any(|(seq, hash)| u64::try_from(*seq).ok() == Some(row.seq) && *hash == row.tx_hash);
        if !same {
            return Err(DbError::SplitBrain {
                agent,
                seq: row.seq,
            });
        }
    }
    Ok(&rows[repeated..])
}

/// Insert `rows` in one statement.
async fn insert(tx: &mut TenantTx, lease: Lease, rows: &[RecordRow]) -> Result<(), DbError> {
    let agent = lease.agent.hex();
    let seqs = rows
        .iter()
        .map(|row| seq_param(&agent, row.seq))
        .collect::<Result<Vec<_>, _>>()?;
    let hashes: Vec<&[u8]> = rows.iter().map(|row| row.tx_hash.as_slice()).collect();
    let prevs: Vec<Option<&[u8]>> = rows.iter().map(|row| row.prev_hash.as_deref()).collect();
    let kinds: Vec<i16> = rows.iter().map(|row| row.kind).collect();
    let bodies: Vec<&[u8]> = rows.iter().map(|row| row.body.as_slice()).collect();
    let tenant = tx.tenant();
    sqlx::query(queries::INSERT_ENTRIES)
        .bind(tenant.org_id)
        .bind(tenant.user_id)
        .bind(&lease.agent.0[..])
        .bind(seqs)
        .bind(hashes)
        .bind(prevs)
        .bind(kinds)
        .bind(bodies)
        .execute(tx.conn())
        .await
        .map_err(|e| failed("insert the entries", &e))?;
    Ok(())
}

/// `seq` as Postgres's `bigint`.
fn seq_param(agent: &str, seq: u64) -> Result<i64, DbError> {
    i64::try_from(seq).map_err(|_| DbError::InvalidBatch {
        agent: agent.to_string(),
        why: format!("seq {seq} is past bigint"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(seq: u64, prev: Option<u8>) -> RecordRow {
        RecordRow {
            seq,
            tx_hash: vec![u8::try_from(seq).unwrap_or(0); 32],
            prev_hash: prev.map(|p| vec![p; 32]),
            kind: 1,
            body: vec![9],
        }
    }

    #[test]
    fn a_batch_must_be_contiguous_and_chained_within_itself() {
        assert!(check_batch("a", &[row(1, None), row(2, Some(1)), row(3, Some(2))]).is_ok());
        assert!(matches!(
            check_batch("a", &[]),
            Err(DbError::InvalidBatch { .. })
        ));
        assert!(matches!(
            check_batch("a", &[row(1, None), row(3, Some(1))]),
            Err(DbError::InvalidBatch { .. })
        ));
        assert!(matches!(
            check_batch("a", &[row(1, None), row(2, Some(7))]),
            Err(DbError::ChainBroken { seq: 2, .. })
        ));
    }

    #[test]
    fn an_agent_key_prints_as_hex() {
        assert_eq!(AgentKey([0xab; 32]).hex(), "ab".repeat(32));
    }
}
