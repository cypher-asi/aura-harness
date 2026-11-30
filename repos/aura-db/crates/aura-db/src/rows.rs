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
///
/// This enum is the one place a `kind` code is assigned. Every Phase 5
/// store's tables are listed here, built or not, so stores written in
/// parallel never pick the same number: a store's PR uses its variants
/// and adds none. A new table takes the next free code, in its own PR,
/// and goes in [`Table::ALL`], [`Table::code`], [`Table::name`] and the
/// pinned list in this module's tests.
///
/// Every list of tables here is one per line, sorted by code, with a
/// trailing comma, and none carries a count: a new table adds one line
/// to each and changes none.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Table {
    // One per line, sorted by code.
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
    /// Each agent's memories, folded from its record
    AgentMemories,
    /// The channels, with their slugs and project links
    Channels,
    /// The channels' members and their reverse index
    ChannelMembers,
    /// The channels' posts, by channel and seq
    ChannelPosts,
    /// The workflows, with their versions and schedules
    Workflows,
    /// The workflows' runs
    WorkflowRuns,
    /// The workflow runs' events, by run and seq
    WorkflowRunEvents,
    /// The Processes tab's finished rows, keyed by start time and id
    ProcessHistory,
    /// The "always allow" approval rules, one row
    ApprovalRules,
    /// The inbox's owed reports
    OwedReports,
    /// The integrations' settings
    Integrations,
    /// The integrations' keys, already sealed locally
    IntegrationSecrets,
    /// Gate's attempt log, one row per line, keyed by line number
    GateAttempts,
    /// The acceptance criteria written for Gate's replays, keyed by
    /// writer and request
    GateReplayCriteria,
    /// Each agent's session checkpoints
    Sessions,
    /// Each agent's chat notes
    ChatNotes,
    /// Each agent's file checkpoint manifests (the copies of the edited
    /// files stay files)
    FileCheckpoints,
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
    // One per line, sorted by code.
    pub const ALL: &'static [Self] = &[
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
        Self::FileCheckpoints,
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
        // One per line, sorted by code.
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
            Self::FileCheckpoints => 22,
            Self::CloudPlacements => 25,
            Self::CloudSnapshots => 26,
            Self::CloudSavedPatches => 27,
            // The merge queue and the traces were built apart from the
            // stores numbered in order, and a code doesn't move once
            // assigned: ranges needn't be contiguous, only unique.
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
        // One per line, sorted by code.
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
            Self::FileCheckpoints => "file_checkpoints",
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

    /// The codes assigned to every Phase 5 store (section 7.1). A store's
    /// PR that reuses or moves a code fails here: a code is stored as
    /// `kind` and never changes once it lands.
    #[test]
    fn every_store_keeps_its_assigned_code() {
        // One per line, sorted by code.
        const ASSIGNED: &[(i16, &str)] = &[
            (1, "agents"),
            (2, "projects"),
            (3, "registry_meta"),
            (4, "runtime_capabilities"),
            (5, "user_tool_defaults"),
            (6, "memories"),
            (7, "channels"),
            (8, "channel_members"),
            (9, "channel_posts"),
            (10, "workflows"),
            (11, "workflow_runs"),
            (12, "workflow_run_events"),
            (13, "process_history"),
            (14, "approval_rules"),
            (15, "owed_reports"),
            (16, "integrations"),
            (17, "integration_secrets"),
            (18, "gate_attempts"),
            (19, "gate_replay_criteria"),
            (20, "sessions"),
            (21, "chat_notes"),
            (22, "file_checkpoints"),
            (25, "cloud_placements"),
            (26, "cloud_snapshots"),
            (27, "cloud_saved_patches"),
            (40, "merge_queues"),
            (41, "merge_history"),
            (110, "trace_runs"),
            (111, "trace_steps"),
            (112, "trace_index"),
        ];
        let actual: Vec<(i16, &str)> = Table::ALL.iter().map(|t| (t.code(), t.name())).collect();
        assert_eq!(actual, ASSIGNED);
    }
}
