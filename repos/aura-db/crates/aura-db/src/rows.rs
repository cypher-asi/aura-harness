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
    /// The Processes tab's finished rows, keyed by start time and id
    ProcessHistory,
    /// The "always allow" approval rules, one row
    ApprovalRules,
    /// Gate's attempt log, one row per line, keyed by line number
    GateAttempts,
    /// The acceptance criteria written for Gate's replays, keyed by
    /// writer and request
    GateReplayCriteria,
    /// The hub's cloud placements, keyed by `<field>/<entry>`
    CloudPlacements,
    /// The hub's snapshot index, keyed by `<field>/<entry>`
    CloudSnapshots,
    /// The work saved at each cloud machine's last sleep, keyed by agent
    /// id
    CloudSavedPatches,
    /// Each repo's merge queue file as stored, keyed by a hash of the
    /// repo's common git dir
    MergeQueues,
    /// Each repo's merge history, one committed line per row, keyed by
    /// the repo's key and the line's index
    MergeHistory,
    /// Each trace run's metadata and scorecard, keyed `meta/{run}` and
    /// `summary/{run}`
    TraceRuns,
    /// Each trace run's steps, rewards and record rows, keyed
    /// `{run}/{kind}/{n}`; a record row equal to its record entry is a
    /// reference to it (D6)
    TraceSteps,
    /// The runs of each owner, keyed `{owner}/{run}`, empty bodies
    TraceIndex,
}

impl Table {
    /// Every table, in code order.
    pub const ALL: [Self; 17] = [
        Self::Agents,
        Self::Projects,
        Self::RegistryMeta,
        Self::RuntimeCapabilities,
        Self::UserToolDefaults,
        Self::ProcessHistory,
        Self::ApprovalRules,
        Self::GateAttempts,
        Self::GateReplayCriteria,
        Self::CloudPlacements,
        Self::CloudSnapshots,
        Self::CloudSavedPatches,
        Self::MergeQueues,
        Self::MergeHistory,
        Self::TraceRuns,
        Self::TraceSteps,
        Self::TraceIndex,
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
            // 6 to 12 are taken by the memories, channels and workflows
            // copies in flight (section 7.1).
            Self::ProcessHistory => 13,
            Self::ApprovalRules => 14,
            // 15 to 17 are kept for the owed reports and integrations.
            Self::GateAttempts => 18,
            Self::GateReplayCriteria => 19,
            // 20 to 24 are kept for the sessions, file checkpoints and
            // traces copies, which come before the cloud state.
            Self::CloudPlacements => 25,
            Self::CloudSnapshots => 26,
            Self::CloudSavedPatches => 27,
            // The merge queue's codes sit apart from the stores numbered
            // in order (section 7.1), which other PRs add in parallel.
            Self::MergeQueues => 40,
            Self::MergeHistory => 41,
            Self::TraceRuns => 110,
            Self::TraceSteps => 111,
            Self::TraceIndex => 112,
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
            Self::ProcessHistory => "process_history",
            Self::ApprovalRules => "approval_rules",
            Self::GateAttempts => "gate_attempts",
            Self::GateReplayCriteria => "gate_replay_criteria",
            Self::CloudPlacements => "cloud_placements",
            Self::CloudSnapshots => "cloud_snapshots",
            Self::CloudSavedPatches => "cloud_saved_patches",
            Self::MergeQueues => "merge_queues",
            Self::MergeHistory => "merge_history",
            Self::TraceRuns => "trace_runs",
            Self::TraceSteps => "trace_steps",
            Self::TraceIndex => "trace_index",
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
    use std::collections::HashSet;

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
