//! [`WriteGate`]: who may append to an agent's record on this store.
//!
//! In `AURA_DB_MODE=primary` Postgres is the record's truth and this
//! store is its write-ahead buffer, so a commit to an agent another
//! writer holds, or that Postgres is ahead on, would split the record.
//! The app installs a gate that knows which agents those are; the
//! kernel's appends ask it before they write.
//!
//! # Invariants
//!
//! - A refused append writes nothing and fails with
//!   [`StoreError::ReadOnly`], naming the agent and why.
//! - A store without a gate appends exactly as before.
//! - The gate is asked before the append lock is taken, so it never
//!   holds up another agent's commit.
//! - The cloud mirror's `append_replica_batch` skips the gate: the
//!   machine's kernel is that agent's single writer.

use super::RocksStore;
use crate::error::StoreError;
use aura_core_types::AgentId;
use std::sync::Arc;

/// Decides whether an agent's record may be written here now.
pub trait WriteGate: Send + Sync {
    /// Why `agent_id`'s record may not be appended to now, or `None` when
    /// it may.
    fn refuse_append(&self, agent_id: AgentId) -> Option<String>;

    /// Why a new turn of `agent_id` shouldn't start now; by default
    /// whatever [`Self::refuse_append`] says. A gate may refuse turns it
    /// would still let commit, so a turn already running isn't cut off.
    fn refuse_turn(&self, agent_id: AgentId) -> Option<String> {
        self.refuse_append(agent_id)
    }
}

impl RocksStore {
    /// Install `gate` for every later append and turn check. Once per
    /// store.
    ///
    /// # Errors
    /// [`StoreError::Backend`] when a gate is installed already.
    pub fn set_write_gate(&self, gate: Arc<dyn WriteGate>) -> Result<(), StoreError> {
        self.write_gate
            .set(gate)
            .map_err(|_| StoreError::Backend("the store's write gate is set already".into()))
    }

    /// `Err(ReadOnly)` when the gate refuses `agent_id`'s append.
    pub(super) fn check_write_gate(&self, agent_id: AgentId) -> Result<(), StoreError> {
        let Some(why) = self
            .write_gate
            .get()
            .and_then(|g| g.refuse_append(agent_id))
        else {
            return Ok(());
        };
        Err(StoreError::ReadOnly { agent_id, why })
    }

    /// What the gate says about a new turn of `agent_id`.
    pub(super) fn gate_turn_refusal(&self, agent_id: AgentId) -> Option<String> {
        self.write_gate.get()?.refuse_turn(agent_id)
    }
}
