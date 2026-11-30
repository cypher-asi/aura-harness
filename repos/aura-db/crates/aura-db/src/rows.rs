//! Keyed rows: the small, mutable stores of section 1 (the registry, an
//! agent's settings, placements...), each row a sealed body under its
//! natural key, copied by one data directory (`docs/postgres-migration.md`,
//! section 8, phase 5).
//!
//! # Invariants
//!
//! - Every row is the tenant's and one writer's: each query binds both,
//!   so one data directory's copy never reads or deletes another's.
//! - [`Table`] is closed: the kind codes are stable and never reused.
//! - [`put_keyed`] and [`delete_keyed`] run in the caller's [`TenantTx`],
//!   so a pass lands whole or not at all.
//! - Bodies are opaque: the harness seals them; `digest` is its keyed
//!   hash of the plain body.

use crate::tenant::failed;
use crate::{queries, DbError, TenantTx};
use uuid::Uuid;

/// Most rows sent in one statement.
const PUT_BATCH: usize = 500;

/// Most body bytes sent in one statement (a row larger goes alone).
const PUT_BYTES: usize = 16 * 1024 * 1024;

/// The store a keyed row belongs to: a table of section 2.2.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Table {
    /// The registry's agents, keyed by agent id
    Agents,
    /// The registry's projects, keyed by project id
    Projects,
    /// The registry's settings, one row
    RegistryMeta,
    /// Each agent's runtime capability ledger, keyed by agent id
    RuntimeCapabilities,
    /// Each user's tool permission defaults, keyed by user id
    UserToolDefaults,
    /// Each agent's memories, folded from its record, keyed as stored
    AgentMemories,
    /// The channels, with their slug and project links, keyed as stored
    Channels,
    /// The channels' members and their reverse index, keyed as stored
    ChannelMembers,
    /// The channels' posts, keyed by channel and seq as stored
    ChannelPosts,
    /// The workflows, with their versions and schedules, keyed as stored
    Workflows,
    /// The workflows' runs, keyed as stored
    WorkflowRuns,
    /// The workflow runs' events, keyed by run and seq as stored
    WorkflowRunEvents,
    /// The hub's PROCESSES history, one row
    ProcessHistory,
    /// The hub's approval rules, one row
    ApprovalRules,
    /// The inbox's saved state: owed reports and queued work, one row
    OwedReports,
    /// The integrations' settings, one row
    Integrations,
    /// The integrations' keys, already sealed locally, one row
    IntegrationSecrets,
    /// Gate's attempt log, one row per line, keyed by line number
    GateAttempts,
    /// The acceptance criteria written for Gate's replays, keyed by
    /// writer and request
    GateReplayCriteria,
    /// Each agent's session checkpoints, keyed by path
    Sessions,
    /// Each agent's chat notes, keyed by path
    ChatNotes,
    /// Each repo's merge queue file as stored, keyed by a hash of the
    /// repo's common git dir
    MergeQueues,
    /// Each repo's merge history, one committed line per row, keyed by
    /// the repo's key and the line's index
    MergeHistory,
}

impl Table {
    /// Every table, in code order.
    pub const ALL: [Self; 23] = [
        Self::Agents,
        Self::Projects,
        Self::RegistryMeta,
        Self::RuntimeCapabilities,
        Self::UserToolDefaults,
        Self::AgentMemories,
        Self::Channels,
        Self::ChannelMembers,
        Self::ChannelPosts,
        Self::Workflows,
        Self::WorkflowRuns,
        Self::WorkflowRunEvents,
        Self::ProcessHistory,
        Self::ApprovalRules,
        Self::OwedReports,
        Self::Integrations,
        Self::IntegrationSecrets,
        Self::GateAttempts,
        Self::GateReplayCriteria,
        Self::Sessions,
        Self::ChatNotes,
        Self::MergeQueues,
        Self::MergeHistory,
    ];

    /// The table's stable code, stored as `kind`.
    #[must_use]
    pub const fn code(self) -> i16 {
        match self {
            Self::Agents => 1,
            Self::Projects => 2,
            Self::RegistryMeta => 3,
            Self::RuntimeCapabilities => 4,
            Self::UserToolDefaults => 5,
            Self::AgentMemories => 6,
            Self::Channels => 7,
            Self::ChannelMembers => 8,
            Self::ChannelPosts => 9,
            Self::Workflows => 10,
            Self::WorkflowRuns => 11,
            Self::WorkflowRunEvents => 12,
            Self::ProcessHistory => 13,
            Self::ApprovalRules => 14,
            Self::OwedReports => 15,
            Self::Integrations => 16,
            Self::IntegrationSecrets => 17,
            Self::GateAttempts => 18,
            Self::GateReplayCriteria => 19,
            Self::Sessions => 20,
            Self::ChatNotes => 21,
            // The merge queue's codes sit apart from the stores numbered
            // in order (section 7.1), which other PRs add in parallel.
            Self::MergeQueues => 40,
            Self::MergeHistory => 41,
        }
    }

    /// The table's name in section 2.2.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Agents => "agents",
            Self::Projects => "projects",
            Self::RegistryMeta => "registry_meta",
            Self::RuntimeCapabilities => "runtime_capabilities",
            Self::UserToolDefaults => "user_tool_defaults",
            Self::AgentMemories => "memories",
            Self::Channels => "channels",
            Self::ChannelMembers => "channel_members",
            Self::ChannelPosts => "channel_posts",
            Self::Workflows => "workflows",
            Self::WorkflowRuns => "workflow_runs",
            Self::WorkflowRunEvents => "workflow_run_events",
            Self::ProcessHistory => "process_history",
            Self::ApprovalRules => "approval_rules",
            Self::OwedReports => "owed_reports",
            Self::Integrations => "integrations",
            Self::IntegrationSecrets => "integration_secrets",
            Self::GateAttempts => "gate_attempts",
            Self::GateReplayCriteria => "gate_replay_criteria",
            Self::Sessions => "sessions",
            Self::ChatNotes => "chat_notes",
            Self::MergeQueues => "merge_queues",
            Self::MergeHistory => "merge_history",
        }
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
    for batch in batches(rows) {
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

/// `rows` in runs of at most [`PUT_BATCH`] rows and [`PUT_BYTES`] of
/// bodies, every run holding at least one row.
fn batches(rows: &[KeyedRow]) -> Vec<&[KeyedRow]> {
    let mut runs = Vec::new();
    let (mut start, mut bytes) = (0, 0);
    for (at, row) in rows.iter().enumerate() {
        let full = at - start == PUT_BATCH || bytes + row.body.len() > PUT_BYTES;
        if at > start && full {
            runs.push(&rows[start..at]);
            (start, bytes) = (at, 0);
        }
        bytes += row.body.len();
    }
    if start < rows.len() {
        runs.push(&rows[start..]);
    }
    runs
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
    use std::collections::HashSet;

    fn sized(len: usize) -> KeyedRow {
        KeyedRow {
            key: Vec::new(),
            digest: vec![0; 32],
            body: vec![0; len],
        }
    }

    #[test]
    fn batches_are_bounded_by_rows_and_bytes() {
        let small: Vec<KeyedRow> = (0..1_001).map(|_| sized(1)).collect();
        let lens: Vec<usize> = batches(&small).iter().map(|b| b.len()).collect();
        assert_eq!(lens, [500, 500, 1]);
        let big = [
            sized(PUT_BYTES),
            sized(10),
            sized(PUT_BYTES + 1),
            sized(PUT_BYTES / 2),
        ];
        let lens: Vec<usize> = batches(&big).iter().map(|b| b.len()).collect();
        assert_eq!(lens, [1, 1, 1, 1]);
        assert!(batches(&[]).is_empty());
    }

    #[test]
    fn every_table_has_its_own_code_and_name() {
        let codes: HashSet<i16> = Table::ALL.iter().map(|t| t.code()).collect();
        let names: HashSet<&str> = Table::ALL.iter().map(|t| t.name()).collect();
        assert_eq!(codes.len(), Table::ALL.len());
        assert_eq!(names.len(), Table::ALL.len());
        assert!(Table::ALL.iter().all(|t| t.code() > 0));
        let sorted: Vec<i16> = Table::ALL.iter().map(|t| t.code()).collect();
        assert!(sorted.windows(2).all(|w| w[0] < w[1]), "ALL in code order");
    }
}
