//! The `task` sub-agents the nodes say are done: their final report
//! reached their parent ([`MeshFrame::SpawnsDone`]). This is the only word
//! the app archives an agent spawned on a machine on; one that merely left
//! the working set ([`CloudHub::working_spawns`]) is not done.
//!
//! Each node sends its whole set as it changes. Every report, an agent and
//! when its node let it go, is handed out once per hub, and only for an
//! agent whose record is copied as spawned on that node's machine: a node
//! speaks for nobody else.
//!
//! [`MeshFrame::SpawnsDone`]: aura_core_protocol::cloud::MeshFrame::SpawnsDone

use std::collections::{HashMap, HashSet};

use aura_core_protocol::cloud::MeshSpawnDone;
use aura_core_types::AgentId;

use super::CloudHub;

/// Most reports kept from one node.
const MAX_PER_NODE: usize = 256;

/// What the nodes said is done, and what was handed out of it.
#[derive(Default)]
pub(super) struct SpawnsDone {
    /// Each link's latest set, by placed agent hex.
    said: HashMap<String, Vec<MeshSpawnDone>>,
    /// Reports handed out: `(agent hex, answered_ms)`.
    taken: HashSet<(String, u64)>,
}

impl CloudHub {
    /// Keep the set of done sub-agents `hex`'s node sent.
    pub(super) fn note_spawns_done(&self, hex: &str, mut agents: Vec<MeshSpawnDone>) {
        agents.truncate(MAX_PER_NODE);
        self.spawns_done.lock().said.insert(hex.to_string(), agents);
    }

    /// The agents spawned on placed agents' machines whose nodes said they
    /// are done and that are `ready` to be taken (listed by the app), each
    /// report once. A report not ready yet stays for a later call.
    pub fn take_done_spawns(&self, ready: impl Fn(AgentId) -> bool) -> Vec<AgentId> {
        let said: Vec<(String, Vec<MeshSpawnDone>)> = {
            let done = self.spawns_done.lock();
            done.said
                .iter()
                .map(|(hex, agents)| (hex.clone(), agents.clone()))
                .collect()
        };
        let mut taken = Vec::new();
        for (hex, agents) in said {
            let children: HashSet<AgentId> = self.children_of(&hex).into_iter().collect();
            for report in agents {
                let Ok(agent) = AgentId::from_hex(&report.agent_id) else {
                    continue;
                };
                if !children.contains(&agent) || !ready(agent) {
                    continue;
                }
                let key = (report.agent_id, report.answered_ms);
                if self.spawns_done.lock().taken.insert(key) {
                    taken.push(agent);
                }
            }
        }
        taken
    }
}
