//! What came of the last try to bring an agent's cloud node up to the
//! hub's build, for its row and its chat.
//!
//! An update that fails leaves the old node working, but its turns run
//! without the commit tools. The hub keeps why, by agent, until a later
//! update succeeds (or the node turns out to need none), and keeps each
//! change for the app ([`CloudHub::take_update_notices`]),
//! also for the update tried after a turn, whose stream is closed by
//! then. The app takes the changes on its periodic refresh, as it takes
//! what the hub copied. A node held back because a turn may run there, or whose machine
//! is busy, neither failed nor succeeded: what was kept stays.

use super::CloudHub;
use parking_lot::Mutex;
use std::collections::HashMap;

/// What the app is told when an agent's update outcome changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateNotice {
    /// The agent (hex id)
    pub agent: String,
    /// Why its last update failed; `None` once one succeeded
    pub failed: Option<String>,
}

/// How a try to update an agent's node went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Outcome {
    /// Updated, or it runs the hub's build already
    Done,
    /// It could not be updated, why
    Failed(String),
}

/// The kept outcomes and where changes go.
#[derive(Debug, Default)]
pub(super) struct UpdateOutcomes {
    failures: Mutex<HashMap<String, String>>,
    /// Changes the app hasn't taken yet, oldest first
    notices: Mutex<Vec<UpdateNotice>>,
}

impl CloudHub {
    /// Keep how `agent`'s update went, and tell the app when that
    /// changed what its row shows.
    pub(super) fn record_update(&self, agent: &str, outcome: Outcome) {
        let outcomes = &self.update_outcomes;
        let failed = match outcome {
            Outcome::Done => None,
            Outcome::Failed(why) => Some(why),
        };
        let changed = {
            let mut failures = outcomes.failures.lock();
            match &failed {
                Some(why) => failures.insert(agent.to_string(), why.clone()).as_ref() != Some(why),
                None => failures.remove(agent).is_some(),
            }
        };
        if !changed {
            return;
        }
        outcomes.notices.lock().push(UpdateNotice {
            agent: agent.to_string(),
            failed,
        });
    }

    /// Why `agent`'s last node update failed, while no later one worked.
    #[must_use]
    pub fn update_failure(&self, agent: &str) -> Option<String> {
        self.update_outcomes.failures.lock().get(agent).cloned()
    }

    /// The changes to agents' update outcomes since the last call, oldest
    /// first.
    pub fn take_update_notices(&self) -> Vec<UpdateNotice> {
        std::mem::take(&mut *self.update_outcomes.notices.lock())
    }
}
