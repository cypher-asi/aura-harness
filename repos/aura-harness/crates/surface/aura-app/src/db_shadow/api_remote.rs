//! [`ApiRemote`]: a cloud hub's record copy through aura-api
//! (`/v1/hub/records/*`, `docs/cloud-isolation.md` I4), with its hub
//! token: the [`Remote`] a cloud hub's shadow sync writes to, so it needs
//! no `DATABASE_URL`. aura-api writes as the hub's own writer (its
//! `hub_id`), in its user's tenant, whatever writer is passed here.

use async_trait::async_trait;
use aura_db::{
    AgentKey, BlobChunk, BlobChunkId, DbError, Head, KeyedRow, Lease, RecordRow, Table, Uuid,
};
use aura_hub_client::records::{ops, Answer, Ask, Chunk, HeadOf, Keyed, Row, TableSync};
use aura_hub_client::{HubApi, HubApiError};
use aura_store_shadow::{Remote, TableChange};
use std::sync::Arc;
use std::time::Duration;

/// What failures name as where they happened.
const TARGET: &str = "aura-api";

/// The most row bytes a domain's pass sends in one request. Past it, a
/// pass goes table by table (each table still lands whole), so a large
/// first copy stays under the 4.5 MB body Vercel takes.
const ONE_REQUEST_BYTES: usize = 3 * 1024 * 1024;

/// The copy at aura-api, as the hub `api` calls it.
pub(crate) struct ApiRemote {
    api: Arc<HubApi>,
}

impl ApiRemote {
    pub(crate) fn new(api: Arc<HubApi>) -> Self {
        Self { api }
    }

    /// `changes` in one `keyed-sync`: they land together.
    async fn send_sync(&self, changes: &[&TableChange]) -> Result<(), DbError> {
        let ask = Ask {
            sync: changes.iter().map(|change| table_sync(change)).collect(),
            ..Ask::default()
        };
        self.ask(ops::KEYED_SYNC, ask).await.map(|_| ())
    }

    async fn ask(&self, op: &'static str, ask: Ask) -> Result<Answer, DbError> {
        self.api
            .records(op, &ask)
            .await
            .map_err(|e| db_error(op, &e))
    }
}

/// `agent` as aura-api names it: 64 hex.
fn hex(agent: AgentKey) -> String {
    agent.0.iter().map(|b| format!("{b:02x}")).collect()
}

fn agent_of(hex: &str) -> Option<AgentKey> {
    let bytes: Option<Vec<u8>> = (hex.len() == 64)
        .then(|| {
            (0..32)
                .map(|i| u8::from_str_radix(hex.get(i * 2..i * 2 + 2)?, 16).ok())
                .collect()
        })
        .flatten();
    bytes
        .and_then(|bytes| <[u8; 32]>::try_from(bytes).ok())
        .map(AgentKey)
}

/// aura-api's refusal of `op` as the [`DbError`] aura-db would have
/// given, so the sync tells a split brain from an outage as it does
/// against Postgres.
fn db_error(op: &'static str, error: &HubApiError) -> DbError {
    let (code, detail) = match error {
        HubApiError::Transport(why) => {
            return DbError::Connect {
                target: TARGET.to_string(),
                why: why.clone(),
            }
        }
        HubApiError::Refused { code, detail, .. } => (code.as_str(), detail),
        _ => ("", &serde_json::Value::Null),
    };
    let agent = detail["agent"].as_str().unwrap_or_default().to_string();
    let number = |field: &str| detail[field].as_u64().unwrap_or(0);
    match code {
        "NOT_WRITER" => DbError::NotWriter { agent },
        "OUT_OF_ORDER" => DbError::OutOfOrder {
            agent,
            head: number("head"),
            got: number("got"),
        },
        "CHAIN_BROKEN" => DbError::ChainBroken {
            agent,
            seq: number("seq"),
        },
        "SPLIT_BRAIN" => DbError::SplitBrain {
            agent,
            seq: number("seq"),
        },
        "INVALID_BATCH" => DbError::InvalidBatch {
            agent,
            why: detail["why"].as_str().unwrap_or_default().to_string(),
        },
        _ => DbError::Query {
            what: op,
            target: TARGET.to_string(),
            why: error.to_string(),
        },
    }
}

fn head_in(head: HeadOf) -> Head {
    Head {
        seq: head.seq,
        hash: head.hash,
    }
}

fn row_out(row: &RecordRow) -> Row {
    Row {
        seq: row.seq,
        tx_hash: row.tx_hash.clone(),
        prev_hash: row.prev_hash.clone(),
        kind: row.kind,
        body: row.body.clone(),
    }
}

fn row_in(row: Row) -> RecordRow {
    RecordRow {
        seq: row.seq,
        tx_hash: row.tx_hash,
        prev_hash: row.prev_hash,
        kind: row.kind,
        body: row.body,
    }
}

/// About how many bytes `change` sends, before base64.
fn bytes_of(change: &TableChange) -> usize {
    let put: usize = change
        .put
        .iter()
        .map(|row| row.key.len() + row.digest.len() + row.body.len())
        .sum();
    put + change.delete.iter().map(Vec::len).sum::<usize>()
}

fn table_sync(change: &TableChange) -> TableSync {
    TableSync {
        code: change.table.code(),
        put: change
            .put
            .iter()
            .map(|row| Keyed {
                key: row.key.clone(),
                digest: row.digest.clone(),
                body: row.body.clone(),
            })
            .collect(),
        delete: change.delete.clone(),
    }
}

fn table_ask(table: Table) -> Ask {
    Ask {
        code: Some(table.code()),
        ..Ask::default()
    }
}

#[async_trait]
impl Remote for ApiRemote {
    async fn acquire_writer(
        &self,
        agent: AgentKey,
        writer: Uuid,
        ttl: Duration,
    ) -> Result<Lease, DbError> {
        let ask = Ask {
            agent: Some(hex(agent)),
            ttl_secs: Some(ttl.as_secs().max(1)),
            ..Ask::default()
        };
        self.ask(ops::LEASE, ask).await?;
        Ok(Lease {
            agent,
            writer_id: writer,
        })
    }

    async fn head(&self, agent: AgentKey) -> Result<Head, DbError> {
        let ask = Ask {
            agent: Some(hex(agent)),
            ..Ask::default()
        };
        let answer = self.ask(ops::HEAD, ask).await?;
        Ok(answer.head.map_or(Head { seq: 0, hash: None }, head_in))
    }

    async fn heads(&self) -> Result<Vec<(AgentKey, Head)>, DbError> {
        let answer = self.ask(ops::HEADS, Ask::default()).await?;
        Ok(answer
            .heads
            .into_iter()
            .filter_map(|head| Some((agent_of(&head.agent)?, head_in(head))))
            .collect())
    }

    async fn scan(
        &self,
        agent: AgentKey,
        from: u64,
        limit: u32,
    ) -> Result<Vec<RecordRow>, DbError> {
        let ask = Ask {
            agent: Some(hex(agent)),
            from: Some(from),
            limit: Some(limit),
            ..Ask::default()
        };
        let answer = self.ask(ops::SCAN, ask).await?;
        Ok(answer.rows.into_iter().map(row_in).collect())
    }

    async fn append(&self, lease: Lease, rows: &[RecordRow]) -> Result<u64, DbError> {
        let ask = Ask {
            agent: Some(hex(lease.agent)),
            rows: rows.iter().map(row_out).collect(),
            ..Ask::default()
        };
        let answer = self.ask(ops::APPEND, ask).await?;
        Ok(answer.head.map_or(0, |head| head.seq))
    }

    async fn keyed_digests(
        &self,
        _writer: Uuid,
        table: Table,
    ) -> Result<Vec<(Vec<u8>, Vec<u8>)>, DbError> {
        let answer = self.ask(ops::KEYED_DIGESTS, table_ask(table)).await?;
        Ok(answer
            .digests
            .into_iter()
            .map(|digest| (digest.key, digest.digest))
            .collect())
    }

    async fn keyed_rows(&self, _writer: Uuid, table: Table) -> Result<Vec<KeyedRow>, DbError> {
        let answer = self.ask(ops::KEYED_ROWS, table_ask(table)).await?;
        Ok(answer
            .keyed
            .into_iter()
            .map(|row| KeyedRow {
                key: row.key,
                digest: row.digest,
                body: row.body,
            })
            .collect())
    }

    async fn sync_keyed(&self, _writer: Uuid, changes: &[TableChange]) -> Result<(), DbError> {
        let changes: Vec<&TableChange> = changes
            .iter()
            .filter(|change| !change.put.is_empty() || !change.delete.is_empty())
            .collect();
        if changes.is_empty() {
            return Ok(());
        }
        let size: usize = changes.iter().map(|change| bytes_of(change)).sum();
        if size <= ONE_REQUEST_BYTES {
            return self.send_sync(&changes).await;
        }
        tracing::debug!(size, "a large pass goes to aura-api table by table");
        for change in changes {
            self.send_sync(&[change]).await?;
        }
        Ok(())
    }

    async fn blob_chunk_ids(
        &self,
        _writer: Uuid,
        table: Table,
    ) -> Result<Vec<BlobChunkId>, DbError> {
        let answer = self.ask(ops::BLOB_IDS, table_ask(table)).await?;
        Ok(answer
            .chunks
            .into_iter()
            .map(|chunk| BlobChunkId {
                hash: chunk.hash,
                chunk: chunk.chunk,
                digest: chunk.digest,
            })
            .collect())
    }

    async fn blob_chunk_body(
        &self,
        _writer: Uuid,
        table: Table,
        hash: &[u8],
        chunk: u32,
    ) -> Result<Option<Vec<u8>>, DbError> {
        let ask = Ask {
            blob: Some(Chunk {
                hash: hash.to_vec(),
                chunk,
                digest: Vec::new(),
                body: Vec::new(),
            }),
            ..table_ask(table)
        };
        Ok(self.ask(ops::BLOB_BODY, ask).await?.body)
    }

    async fn put_blob_chunk(
        &self,
        _writer: Uuid,
        table: Table,
        chunk: &BlobChunk,
    ) -> Result<(), DbError> {
        let ask = Ask {
            blob: Some(Chunk {
                hash: chunk.hash.clone(),
                chunk: chunk.chunk,
                digest: chunk.digest.clone(),
                body: chunk.body.clone(),
            }),
            ..table_ask(table)
        };
        self.ask(ops::BLOB_PUT, ask).await.map(|_| ())
    }

    async fn delete_blobs(
        &self,
        _writer: Uuid,
        table: Table,
        hashes: &[Vec<u8>],
    ) -> Result<(), DbError> {
        if hashes.is_empty() {
            return Ok(());
        }
        let ask = Ask {
            hashes: hashes.to_vec(),
            ..table_ask(table)
        };
        self.ask(ops::BLOB_DELETE, ask).await.map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn refused(code: &str, detail: serde_json::Value) -> HubApiError {
        HubApiError::Refused {
            status: 409,
            code: code.to_string(),
            message: String::new(),
            detail,
        }
    }

    #[test]
    fn aura_apis_refusals_read_as_aura_dbs() {
        let split = db_error(
            "append",
            &refused("SPLIT_BRAIN", json!({ "agent": "a", "seq": 7 })),
        );
        assert!(
            matches!(split, DbError::SplitBrain { seq: 7, .. }),
            "{split}"
        );
        let order = db_error(
            "append",
            &refused("OUT_OF_ORDER", json!({ "agent": "a", "head": 2, "got": 4 })),
        );
        assert!(
            matches!(
                order,
                DbError::OutOfOrder {
                    head: 2,
                    got: 4,
                    ..
                }
            ),
            "{order}"
        );
        let lease = db_error("lease", &refused("NOT_WRITER", json!({ "agent": "a" })));
        assert!(matches!(lease, DbError::NotWriter { .. }), "{lease}");
        let down = db_error("head", &HubApiError::Transport("timed out".into()));
        assert!(matches!(down, DbError::Connect { .. }), "{down}");
        let other = db_error("head", &refused("HUB_GRANT_NOT_LIVE", json!({})));
        assert!(
            matches!(other, DbError::Query { what: "head", .. }),
            "{other}"
        );
    }

    #[test]
    fn agents_round_trip_as_hex() {
        let agent = AgentKey([0xab; 32]);
        assert_eq!(agent_of(&hex(agent)), Some(agent));
        assert_eq!(agent_of("ab"), None);
    }
}
