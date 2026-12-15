//! Agents cloud agents spawned on their machines, registered here as a
//! spawn here registers its own: under the agent that spawned it, in its
//! project, and a member of its channel. Their machine's node stays the
//! only writer of their records ([`CloudState::node_writes`]).

use super::*;
use crate::agent_registry::{RegisteredAgent, Spawned};
use crate::event_loop::channels::join_or_warn;
use crate::event_loop::titles::subtitle_of_spawn;
use aura_agent_kernel::{spawned_as, SpawnedAs};
use aura_store_db::ReadStore;

/// The role a `task` gives the agent it spawns, before its kind.
const TASK_ROLE_PREFIX: &str = "subagent:";

/// How many entries at the head of a spawned agent's record are read for
/// the prompt it was spawned with.
const FIRST_PROMPT_WITHIN: usize = 16;

/// A spawned agent not registered yet.
struct Unlisted {
    agent: AgentId,
    spawned: SpawnedAs,
    /// What it was spawned to do: the description its `task` call gave,
    /// else made from its first prompt.
    subtitle: Option<String>,
}

/// Register the agents of `spawns`, `(placed, spawned)` pairs, that are
/// not registered yet, each once its record names the agent that spawned
/// it and that agent is registered
/// ([`crate::agent_registry::AgentRegistry::adopt_spawn`]), then add each
/// to its spawner's channel. An agent spawned by one registered here
/// follows it. Reads records and writes the registry and the channel
/// store: callers on the runtime run it on a blocking thread. Returns
/// whether any agent was registered.
pub(super) fn adopt_machine_spawns(hub: &AgentHub, spawns: &[(AgentId, AgentId)]) -> bool {
    let unknown: Vec<AgentId> = {
        let registry = lock(&hub.registry);
        spawns
            .iter()
            .map(|&(_, spawned)| spawned)
            .filter(|&agent| registry.find(agent).is_none())
            .collect()
    };
    let store = hub.factory.store.as_ref();
    let mut unlisted: Vec<Unlisted> = unknown
        .into_iter()
        .filter_map(|agent| {
            let spawned = spawned_as(store, agent)?;
            let brief = || first_prompt(store, agent);
            Some(Unlisted {
                agent,
                subtitle: subtitle_of_spawn(spawned.description.as_deref(), brief),
                spawned,
            })
        })
        .collect();
    let mut adopted = false;
    loop {
        let registered = register_ready(hub, &mut unlisted);
        if registered.is_empty() {
            return adopted;
        }
        adopted = true;
        for agent in &registered {
            join_or_warn(hub, agent);
        }
    }
}

/// Register the agents of `unlisted` whose spawner is registered, taking
/// them out of it. Returns them as registered.
fn register_ready(hub: &AgentHub, unlisted: &mut Vec<Unlisted>) -> Vec<RegisteredAgent> {
    let mut registry = lock(&hub.registry);
    let mut registered = Vec::new();
    unlisted.retain(|waiting| {
        let Some(parent) = waiting
            .spawned
            .parent
            .and_then(|parent| registry.find(parent))
            .map(|parent| parent.zns_id.clone())
        else {
            return true;
        };
        let spawned = Spawned {
            agent_id: waiting.agent,
            parent: &parent,
            kind: waiting.spawned.role.strip_prefix(TASK_ROLE_PREFIX),
            name: &waiting.spawned.name,
            subtitle: waiting.subtitle.as_deref(),
        };
        match registry.adopt_spawn(&spawned) {
            Ok(agent) => {
                info!(
                    agent = %waiting.agent.to_hex(),
                    name = %agent.name,
                    %parent,
                    "Listed an agent a cloud agent spawned on its machine"
                );
                registered.push(agent);
            }
            Err(error) => warn!(
                agent = %waiting.agent.to_hex(),
                %error,
                "Could not list an agent a cloud agent spawned on its machine"
            ),
        }
        false
    });
    registered
}

/// Mark finished the agents `cloud`'s nodes said are done: their final
/// report reached their parent ([`CloudHub::take_done_spawns`]). Each is
/// taken once it is listed here, and archived by the loop once nothing
/// waits on it. An agent that only stopped working on its machine is not
/// done. Returns whether any was marked.
pub(super) fn take_done(hub: &AgentHub, cloud: &CloudHub) -> bool {
    let listed = |agent: AgentId| {
        lock(&hub.registry)
            .find(agent)
            .is_some_and(|found| !found.archived && !found.removed)
    };
    report_done(hub, &cloud.take_done_spawns(listed))
}

/// `done`, agents spawned on cloud machines, delivered their final
/// reports: mark them finished and wake the loop to archive them.
/// Returns whether there were any.
pub(in crate::event_loop) fn report_done(hub: &AgentHub, done: &[AgentId]) -> bool {
    for &agent in done {
        info!(agent = %agent.to_hex(), "A cloud machine says a spawned agent is done");
        hub.factory_flows.report_delivered(agent);
    }
    if !done.is_empty() {
        hub.spawn_finished.notify_one();
    }
    !done.is_empty()
}

/// The first prompt in `agent`'s record: what it was spawned to do.
fn first_prompt(store: &dyn ReadStore, agent: AgentId) -> Option<String> {
    store
        .scan_record(agent, 1, FIRST_PROMPT_WITHIN)
        .ok()?
        .into_iter()
        .find_map(|entry| entry.tx.prompt_payload())
        .map(|prompt| prompt.text)
}

/// Why `agent` takes no work, `/new` or move from here: it was spawned
/// on cloud agent `root`'s machine, whose node writes its record.
pub(super) fn spawned_on_machine(state: &LoopState<'_>, agent: AgentId, root: AgentId) -> String {
    let registry = lock(&state.hub.registry);
    let short = |id: AgentId| {
        registry.find(id).map_or_else(
            || id.to_hex()[..8].to_string(),
            |found| found.code.clone().unwrap_or_else(|| found.name.clone()),
        )
    };
    let (name, root) = (short(agent), short(root));
    format!(
        "{name} runs on {root}'s cloud machine: ask {root} to continue it, or bring {root} back (/local) to continue it here."
    )
}
