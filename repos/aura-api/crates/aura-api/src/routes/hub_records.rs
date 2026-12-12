//! `POST /v1/hub/records/{op}`: a cloud hub's record copy
//! ([`crate::hub_records`], `docs/cloud-isolation.md` I4). Each op takes
//! and answers `aura_hub_client::records`' wire, with the hub token
//! (scope `hub:records`). A refusal of aura-db's record rules answers 409
//! (400 for a malformed batch) with the code and what it names, so the
//! hub's sync tells them apart as it does against Postgres.

use super::hub::HubError;
use crate::error::ApiError;
use crate::hub_auth::{scopes, HubAuthError, HubCaller};
use crate::hub_records::{table, writer_of, HubRecords, KeyedChange};
use crate::state::AppState;
use aura_db::{AgentKey, BlobChunk, DbError, Head, KeyedRow, RecordRow, Table, Tenant, Uuid};
use aura_hub_client::records::{ops, Answer, Ask, Chunk, Digest, HeadOf, Keyed, Row, TableSync};
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::json;
use std::time::Duration;

/// Longest lease a hub takes.
const MAX_LEASE_SECS: u64 = 15 * 60;
/// Most rows read or appended at once.
const MAX_ROWS: u32 = 500;

/// A record op that could not be served.
#[derive(Debug, thiserror::Error)]
pub enum RecordsError {
    #[error(transparent)]
    Hub(#[from] HubError),
    #[error(transparent)]
    Db(#[from] DbError),
}

impl From<HubAuthError> for RecordsError {
    fn from(error: HubAuthError) -> Self {
        Self::Hub(error.into())
    }
}

impl From<ApiError> for RecordsError {
    fn from(error: ApiError) -> Self {
        Self::Hub(error.into())
    }
}

fn invalid(why: impl Into<String>) -> RecordsError {
    RecordsError::Hub(HubError::Invalid(why.into()))
}

impl IntoResponse for RecordsError {
    fn into_response(self) -> Response {
        let error = match self {
            Self::Hub(error) => return error.into_response(),
            Self::Db(error) => error,
        };
        let (status, detail) = match &error {
            DbError::NotWriter { agent } => (
                StatusCode::CONFLICT,
                json!({ "code": "NOT_WRITER", "agent": agent }),
            ),
            DbError::OutOfOrder { agent, head, got } => (
                StatusCode::CONFLICT,
                json!({ "code": "OUT_OF_ORDER", "agent": agent, "head": head, "got": got }),
            ),
            DbError::ChainBroken { agent, seq } => (
                StatusCode::CONFLICT,
                json!({ "code": "CHAIN_BROKEN", "agent": agent, "seq": seq }),
            ),
            DbError::SplitBrain { agent, seq } => (
                StatusCode::CONFLICT,
                json!({ "code": "SPLIT_BRAIN", "agent": agent, "seq": seq }),
            ),
            DbError::InvalidBatch { agent, why } => (
                StatusCode::BAD_REQUEST,
                json!({ "code": "INVALID_BATCH", "agent": agent, "why": why }),
            ),
            _ => return ApiError::Database(error).into_response(),
        };
        let mut detail = detail;
        detail["message"] = json!(error.to_string());
        (status, Json(json!({ "error": detail }))).into_response()
    }
}

/// One op of the hub's record copy.
pub(super) async fn op(
    State(state): State<AppState>,
    hub: HubCaller,
    Path(op): Path<String>,
    body: Bytes,
) -> Result<Response, RecordsError> {
    hub.require(scopes::RECORDS)?;
    if body.len() > state.file_limit {
        return Err(invalid(format!(
            "the body is over {} bytes",
            state.file_limit
        )));
    }
    let ask: Ask = serde_json::from_slice(&body).map_err(|e| invalid(format!("the body: {e}")))?;
    let at = At {
        records: state.records.as_ref(),
        tenant: hub.tenant,
        writer: writer_of(hub.hub_id),
    };
    let answer = match op.as_str() {
        ops::LEASE | ops::HEAD | ops::HEADS | ops::SCAN | ops::APPEND => {
            record_op(&at, &op, ask).await?
        }
        _ => table_op(&at, &op, ask).await?,
    };
    Ok(([(header::CACHE_CONTROL, "no-store")], Json(answer)).into_response())
}

/// Where an op runs: the hub's tenant, as its writer.
struct At<'a> {
    records: &'a dyn HubRecords,
    tenant: Tenant,
    writer: Uuid,
}

async fn record_op(at: &At<'_>, op: &str, ask: Ask) -> Result<Answer, RecordsError> {
    if op == ops::HEADS {
        let heads = at.records.heads(at.tenant).await?;
        return Ok(Answer {
            heads: heads
                .into_iter()
                .map(|(agent, head)| head_of(agent, head))
                .collect(),
            ..Answer::default()
        });
    }
    let agent = agent_of(ask.agent.as_deref())?;
    match op {
        ops::LEASE => {
            let secs = ask.ttl_secs.unwrap_or(60).clamp(1, MAX_LEASE_SECS);
            at.records
                .lease(at.tenant, agent, at.writer, Duration::from_secs(secs))
                .await?;
            Ok(Answer::default())
        }
        ops::HEAD => Ok(Answer {
            head: Some(head_of(agent, at.records.head(at.tenant, agent).await?)),
            ..Answer::default()
        }),
        ops::SCAN => {
            let limit = ask.limit.unwrap_or(MAX_ROWS).min(MAX_ROWS);
            let rows = at
                .records
                .scan(at.tenant, agent, ask.from.unwrap_or(1), limit)
                .await?;
            Ok(Answer {
                rows: rows.into_iter().map(row_out).collect(),
                ..Answer::default()
            })
        }
        _ => append(at, agent, ask.rows).await,
    }
}

async fn append(at: &At<'_>, agent: AgentKey, rows: Vec<Row>) -> Result<Answer, RecordsError> {
    if rows.len() > MAX_ROWS as usize {
        return Err(invalid(format!("more than {MAX_ROWS} rows")));
    }
    let lease = aura_db::Lease {
        agent,
        writer_id: at.writer,
    };
    let rows: Vec<RecordRow> = rows.into_iter().map(row_in).collect();
    let seq = at.records.append(at.tenant, lease, &rows).await?;
    let hash = rows
        .last()
        .filter(|row| row.seq == seq)
        .map(|row| row.tx_hash.clone());
    Ok(Answer {
        head: Some(head_of(agent, Head { seq, hash })),
        ..Answer::default()
    })
}

/// The table `code` names, if a hub may reach it.
fn hub_table(code: Option<i16>) -> Result<Table, RecordsError> {
    let code = code.ok_or_else(|| invalid("no table code"))?;
    table(code).ok_or_else(|| invalid(format!("table {code} isn't a hub's")))
}

/// Every table's puts and deletes of a domain's pass, in one transaction.
async fn keyed_sync(at: &At<'_>, sync: Vec<TableSync>) -> Result<Answer, RecordsError> {
    let changes = sync
        .into_iter()
        .map(|change| {
            Ok(KeyedChange {
                table: hub_table(Some(change.code))?,
                put: change.put.into_iter().map(keyed_in).collect(),
                delete: change.delete,
            })
        })
        .collect::<Result<Vec<_>, RecordsError>>()?;
    at.records
        .sync_keyed(at.tenant, at.writer, &changes)
        .await?;
    Ok(Answer::default())
}

async fn table_op(at: &At<'_>, op: &str, ask: Ask) -> Result<Answer, RecordsError> {
    if op == ops::KEYED_SYNC {
        return keyed_sync(at, ask.sync).await;
    }
    let table = hub_table(ask.code)?;
    match op {
        ops::KEYED_DIGESTS => Ok(Answer {
            digests: at
                .records
                .keyed_digests(at.tenant, at.writer, table)
                .await?
                .into_iter()
                .map(|(key, digest)| Digest { key, digest })
                .collect(),
            ..Answer::default()
        }),
        ops::KEYED_ROWS => Ok(Answer {
            keyed: at
                .records
                .keyed_rows(at.tenant, at.writer, table)
                .await?
                .into_iter()
                .map(|row| Keyed {
                    key: row.key,
                    digest: row.digest,
                    body: row.body,
                })
                .collect(),
            ..Answer::default()
        }),
        _ => blob_op(at, op, table, ask).await,
    }
}

async fn blob_op(at: &At<'_>, op: &str, table: Table, ask: Ask) -> Result<Answer, RecordsError> {
    match op {
        ops::BLOB_IDS => Ok(Answer {
            chunks: at
                .records
                .blob_ids(at.tenant, at.writer, table)
                .await?
                .into_iter()
                .map(|id| Chunk {
                    hash: id.hash,
                    chunk: id.chunk,
                    digest: id.digest,
                    body: Vec::new(),
                })
                .collect(),
            ..Answer::default()
        }),
        ops::BLOB_BODY => {
            let blob = ask.blob.ok_or_else(|| invalid("no chunk named"))?;
            let body = at
                .records
                .blob_body(at.tenant, at.writer, table, &blob.hash, blob.chunk)
                .await?;
            Ok(Answer {
                body,
                ..Answer::default()
            })
        }
        ops::BLOB_PUT => {
            let blob = ask.blob.ok_or_else(|| invalid("no chunk sent"))?;
            let chunk = BlobChunk {
                hash: blob.hash,
                chunk: blob.chunk,
                digest: blob.digest,
                body: blob.body,
            };
            at.records
                .put_blob(at.tenant, at.writer, table, &chunk)
                .await?;
            Ok(Answer::default())
        }
        ops::BLOB_DELETE => {
            at.records
                .delete_blobs(at.tenant, at.writer, table, &ask.hashes)
                .await?;
            Ok(Answer::default())
        }
        _ => Err(ApiError::NotFound("no such record op").into()),
    }
}

fn agent_of(hex: Option<&str>) -> Result<AgentKey, RecordsError> {
    let hex = hex.ok_or_else(|| invalid("no agent"))?;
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
        .ok_or_else(|| invalid("the agent is not 64 hex"))
}

fn head_of(agent: AgentKey, head: Head) -> HeadOf {
    HeadOf {
        agent: agent.0.iter().map(|b| format!("{b:02x}")).collect(),
        seq: head.seq,
        hash: head.hash,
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

fn row_out(row: RecordRow) -> Row {
    Row {
        seq: row.seq,
        tx_hash: row.tx_hash,
        prev_hash: row.prev_hash,
        kind: row.kind,
        body: row.body,
    }
}

fn keyed_in(row: Keyed) -> KeyedRow {
    KeyedRow {
        key: row.key,
        digest: row.digest,
        body: row.body,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_agent_is_64_hex() {
        let hex = "0a".repeat(32);
        assert_eq!(agent_of(Some(&hex)).unwrap(), AgentKey([10; 32]));
        for bad in [None, Some("0a"), Some(&*"zz".repeat(32))] {
            assert!(agent_of(bad).is_err(), "{bad:?}");
        }
    }
}
