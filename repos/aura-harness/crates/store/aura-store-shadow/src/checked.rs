//! [`CheckedHeads`]: how far each agent's copy in Postgres is known to
//! equal the local record, in this process (`AURA_DB_MODE=read`).
//!
//! # Invariants
//!
//! * An agent's checked head is set only by a sync that verified the
//!   copy's prefix entry by entry first (in this process) and then sent
//!   the rest itself, so every entry at or below it is in both stores,
//!   equal. The record is append-only, so it stays equal.
//! * Any doubt drops the agent: a failed sync, a failed verification, or
//!   a row that doesn't read back. It is verified again before it is
//!   trusted again.

use crate::{Finding, ShadowError, ShadowSync};
use aura_core_types::AgentId;
use std::collections::HashMap;
use std::sync::{Arc, PoisonError, RwLock};

/// Each trusted agent's checked head, shared by the sync that sets it and
/// the reader that reads below it. Cloning shares the map.
#[derive(Debug, Clone, Default)]
pub struct CheckedHeads(Arc<RwLock<HashMap<AgentId, u64>>>);

impl CheckedHeads {
    /// The highest seq of `agent`'s record known to be the same in
    /// Postgres; `None` while it isn't trusted.
    #[must_use]
    pub fn get(&self, agent: AgentId) -> Option<u64> {
        let map = self.0.read().unwrap_or_else(PoisonError::into_inner);
        map.get(&agent).copied()
    }

    /// Trust `agent`'s copy up to `seq`.
    pub(crate) fn set(&self, agent: AgentId, seq: u64) {
        let mut map = self.0.write().unwrap_or_else(PoisonError::into_inner);
        map.insert(agent, seq);
    }

    /// Stop trusting `agent`'s copy until it is verified again.
    pub fn forget(&self, agent: AgentId) {
        let mut map = self.0.write().unwrap_or_else(PoisonError::into_inner);
        map.remove(&agent);
    }
}

impl ShadowSync {
    /// [`Self::sync_agent`] for a reader: an agent not trusted yet is
    /// verified first, and refused unless Postgres holds a correct prefix
    /// of it; after a sync, it is trusted up to Postgres's head. Any
    /// failure stops trusting it.
    ///
    /// # Errors
    /// As [`Self::sync_agent`], and [`ShadowError::Diverged`] or
    /// [`ShadowError::Ahead`] from the verification.
    pub(crate) async fn sync_trusting(
        &self,
        agent: AgentId,
        checked: &CheckedHeads,
    ) -> Result<crate::AgentReport, ShadowError> {
        let synced = self.verify_then_sync(agent, checked).await;
        match &synced {
            Ok(report) => checked.set(agent, report.remote_head),
            Err(_) => checked.forget(agent),
        }
        synced
    }

    async fn verify_then_sync(
        &self,
        agent: AgentId,
        checked: &CheckedHeads,
    ) -> Result<crate::AgentReport, ShadowError> {
        if checked.get(agent).is_none() {
            let found = self.verify_agent(agent).await?;
            match found.finding() {
                Finding::Match | Finding::Behind => {}
                Finding::Mismatch(seq) => return Err(ShadowError::Diverged { agent, seq }),
                Finding::Ahead => {
                    return Err(ShadowError::Ahead {
                        agent,
                        local: found.local_head,
                        remote: found.remote_head,
                    })
                }
            }
        }
        self.sync_agent(agent).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_head_is_shared_by_clones_until_forgotten() {
        let (heads, agent) = (CheckedHeads::default(), AgentId::new([1; 32]));
        let reader = heads.clone();
        assert_eq!(reader.get(agent), None);
        heads.set(agent, 7);
        assert_eq!(reader.get(agent), Some(7));
        reader.forget(agent);
        assert_eq!(heads.get(agent), None);
    }
}
