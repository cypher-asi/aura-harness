//! [`SyncStatus`]: what the primary sync knows about the local buffer
//! (`AURA_DB_MODE=primary`, `docs/postgres-migration.md` section 4), and
//! the [`WriteGate`] it gives the local store.
//!
//! # Invariants
//!
//! - An agent is read-only here only for a reason a pass found: another
//!   writer holds its lease, Postgres is ahead of it or disagrees with
//!   it, or only Postgres has it. The next pass that syncs it clears that.
//! - A database that doesn't answer makes no agent read-only: its
//!   commits stay in the local buffer until it is back.
//! - A full buffer refuses new turns, never appends, so a running turn
//!   is never cut off and nothing committed is lost.

use aura_core_types::AgentId;
use aura_store_db::WriteGate;
use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};

/// Most entries waiting to sync before new turns stop.
pub const BUFFER_CAP: u64 = 50_000;

/// Why an agent may not be written on this device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadOnly {
    /// Another writer holds its lease in Postgres.
    HeldElsewhere,
    /// Postgres has entries this device doesn't.
    PostgresAhead { local: u64, remote: u64 },
    /// Postgres and this device disagree from this entry.
    Diverged { seq: u64 },
    /// Only Postgres has a record of it.
    OnlyInPostgres { remote: u64 },
}

impl fmt::Display for ReadOnly {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::HeldElsewhere => f.write_str("another device is writing it in Postgres"),
            Self::PostgresAhead { local, remote } => write!(
                f,
                "Postgres has its record up to entry {remote}, this device only to {local}"
            ),
            Self::Diverged { seq } => write!(
                f,
                "its record here and in Postgres disagree from entry {seq}"
            ),
            Self::OnlyInPostgres { remote } => write!(
                f,
                "only Postgres has its record ({remote} entries), not this device"
            ),
        }
    }
}

#[derive(Debug, Default)]
struct Inner {
    /// Whether the database answered the last pass; `None` before one
    online: Option<bool>,
    /// Each agent's head in Postgres, as last read or synced
    remote: HashMap<AgentId, u64>,
    read_only: HashMap<AgentId, ReadOnly>,
    /// Local entries not in Postgres, as of the last pass
    pending: u64,
}

/// The primary sync's view of the buffer, shared by the sync that sets it,
/// the store whose gate it is and the app that shows it. Cloning shares it.
#[derive(Debug, Clone)]
pub struct SyncStatus {
    inner: Arc<RwLock<Inner>>,
    cap: u64,
}

impl Default for SyncStatus {
    fn default() -> Self {
        Self::with_cap(BUFFER_CAP)
    }
}

impl SyncStatus {
    /// A status whose buffer is full at `cap` entries waiting.
    #[must_use]
    pub fn with_cap(cap: u64) -> Self {
        Self {
            inner: Arc::default(),
            cap,
        }
    }

    fn read(&self) -> RwLockReadGuard<'_, Inner> {
        self.inner.read().unwrap_or_else(PoisonError::into_inner)
    }

    fn write(&self) -> RwLockWriteGuard<'_, Inner> {
        self.inner.write().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether the database answered the last pass; `None` before one.
    #[must_use]
    pub fn is_online(&self) -> Option<bool> {
        self.read().online
    }

    /// Local entries not in Postgres yet, as of the last pass.
    #[must_use]
    pub fn pending(&self) -> u64 {
        self.read().pending
    }

    /// Why `agent` is read-only here, if it is.
    #[must_use]
    pub fn read_only(&self, agent: AgentId) -> Option<ReadOnly> {
        self.read().read_only.get(&agent).cloned()
    }

    /// The header's text while the database is offline, else `None`.
    #[must_use]
    pub fn line(&self) -> Option<String> {
        let inner = self.read();
        if inner.online != Some(false) {
            return None;
        }
        Some(match inner.pending {
            0 => "Database offline".to_string(),
            1 => "Database offline, 1 change waiting to sync".to_string(),
            n => format!("Database offline, {n} changes waiting to sync"),
        })
    }

    /// Set whether the database answered; returns whether that changed.
    pub(crate) fn set_online(&self, online: bool) -> bool {
        let mut inner = self.write();
        let changed = inner.online != Some(online);
        inner.online = Some(online);
        changed
    }

    /// Postgres's heads as just read: agents only it has become read-only.
    pub(crate) fn seen_remote(&self, heads: &[(AgentId, u64)], local: &[(AgentId, u64)]) {
        let mut inner = self.write();
        for &(agent, remote) in heads {
            inner.remote.insert(agent, remote);
            let only_remote = remote > 0 && !local.iter().any(|(known, _)| *known == agent);
            if only_remote {
                inner
                    .read_only
                    .insert(agent, ReadOnly::OnlyInPostgres { remote });
            }
        }
    }

    /// `agent` synced to `remote`: writable here again.
    pub(crate) fn synced(&self, agent: AgentId, remote: u64) {
        let mut inner = self.write();
        inner.remote.insert(agent, remote);
        inner.read_only.remove(&agent);
    }

    /// `agent` may not be written here, for `why`.
    pub(crate) fn refuse(&self, agent: AgentId, why: ReadOnly) {
        self.write().read_only.insert(agent, why);
    }

    /// Count what `local`'s heads have past Postgres's known ones.
    pub(crate) fn count_pending(&self, local: &[(AgentId, u64)]) {
        let mut inner = self.write();
        let pending = local
            .iter()
            .map(|(agent, head)| head.saturating_sub(inner.remote.get(agent).copied().unwrap_or(0)))
            .fold(0u64, u64::saturating_add);
        inner.pending = pending;
    }

    /// For tests of what shows the status: offline, with `pending`
    /// entries waiting.
    #[doc(hidden)]
    pub fn offline_for_tests(&self, pending: u64) {
        let mut inner = self.write();
        inner.online = Some(false);
        inner.pending = pending;
    }
}

impl WriteGate for SyncStatus {
    fn refuse_append(&self, agent_id: AgentId) -> Option<String> {
        self.read_only(agent_id).map(|why| why.to_string())
    }

    fn refuse_turn(&self, agent_id: AgentId) -> Option<String> {
        if let Some(why) = self.refuse_append(agent_id) {
            return Some(why);
        }
        let pending = self.pending();
        (pending >= self.cap).then(|| {
            format!(
                "{pending} changes are waiting to sync to Postgres, as many as this device \
                 holds; new work waits until the database is back"
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: AgentId = AgentId::new([1; 32]);
    const B: AgentId = AgentId::new([2; 32]);

    #[test]
    fn nothing_is_known_or_refused_before_a_pass() {
        let status = SyncStatus::default();
        assert_eq!(status.is_online(), None);
        assert_eq!(status.line(), None);
        assert_eq!(status.refuse_turn(A), None);
    }

    #[test]
    fn pending_is_what_local_heads_have_past_postgres() {
        let status = SyncStatus::default();
        status.seen_remote(&[(A, 4)], &[(A, 10), (B, 3)]);
        status.count_pending(&[(A, 10), (B, 3)]);
        assert_eq!(status.pending(), 9);
        status.synced(A, 10);
        status.count_pending(&[(A, 10), (B, 3)]);
        assert_eq!(status.pending(), 3);
    }

    #[test]
    fn the_line_shows_only_while_offline() {
        let status = SyncStatus::default();
        status.count_pending(&[(A, 1)]);
        assert!(status.set_online(true));
        assert_eq!(status.line(), None);
        assert!(status.set_online(false));
        assert!(!status.set_online(false), "no change");
        assert_eq!(
            status.line().as_deref(),
            Some("Database offline, 1 change waiting to sync")
        );
        status.count_pending(&[(A, 3)]);
        assert_eq!(
            status.line().as_deref(),
            Some("Database offline, 3 changes waiting to sync")
        );
    }

    #[test]
    fn a_full_buffer_refuses_turns_but_not_appends() {
        let status = SyncStatus::with_cap(5);
        status.count_pending(&[(A, 4)]);
        assert_eq!(status.refuse_turn(A), None);
        status.count_pending(&[(A, 5)]);
        let why = status.refuse_turn(B).unwrap();
        assert!(why.starts_with("5 changes are waiting"), "{why}");
        assert_eq!(status.refuse_append(A), None);
    }

    #[test]
    fn read_only_agents_are_refused_until_synced() {
        let status = SyncStatus::default();
        status.refuse(A, ReadOnly::HeldElsewhere);
        status.seen_remote(&[(B, 7)], &[(A, 1)]);
        assert_eq!(
            status.read_only(B),
            Some(ReadOnly::OnlyInPostgres { remote: 7 })
        );
        let why = status.refuse_append(A).unwrap();
        assert!(why.contains("another device"), "{why}");
        assert_eq!(status.refuse_turn(A), Some(why));
        status.synced(A, 1);
        assert_eq!(status.refuse_append(A), None);
    }
}
