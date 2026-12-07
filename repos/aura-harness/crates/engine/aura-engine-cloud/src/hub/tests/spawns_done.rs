//! The sub-agents the nodes say are done, handed to the app once each.

use super::spawns::placed_with;
use super::*;
use aura_core_protocol::cloud::MeshSpawnDone;

fn report(agent: AgentId, parent: AgentId, answered_ms: u64) -> MeshSpawnDone {
    MeshSpawnDone {
        agent_id: agent.to_hex(),
        parent: parent.to_hex(),
        answered_ms,
    }
}

#[test]
fn a_done_spawn_is_handed_out_once_and_only_by_its_own_node() {
    let (hub, _fake, _dir) = hub();
    let (root, other) = (AgentId::new([1; 32]), AgentId::new([2; 32]));
    let (child, strangers) = (AgentId::new([3; 32]), AgentId::new([4; 32]));
    {
        let mut placements = hub.placements.lock();
        placements
            .agents
            .insert(root.to_hex(), placed_with(&[child]));
        placements
            .agents
            .insert(other.to_hex(), placed_with(&[strangers]));
    }

    hub.note_spawns_done(
        &root.to_hex(),
        vec![report(child, root, 5), report(strangers, root, 5)],
    );
    assert_eq!(
        hub.take_done_spawns(|_| true),
        [child],
        "a node speaks only for its own spawns"
    );
    assert!(hub.take_done_spawns(|_| true).is_empty(), "once");

    hub.note_spawns_done(&root.to_hex(), vec![report(child, root, 9)]);
    assert_eq!(hub.take_done_spawns(|_| true), [child], "a later report");
}

#[test]
fn a_done_spawn_waits_until_the_app_lists_it() {
    let (hub, _fake, _dir) = hub();
    let (root, child) = (AgentId::new([1; 32]), AgentId::new([3; 32]));
    hub.placements
        .lock()
        .agents
        .insert(root.to_hex(), placed_with(&[child]));
    hub.note_spawns_done(&root.to_hex(), vec![report(child, root, 5)]);

    assert!(hub.take_done_spawns(|_| false).is_empty(), "not listed yet");
    assert_eq!(hub.take_done_spawns(|agent| agent == child), [child]);
}

#[test]
fn leaving_the_working_set_is_not_done() {
    let (hub, _fake, _dir) = hub();
    let (root, child) = (AgentId::new([1; 32]), AgentId::new([3; 32]));
    hub.placements
        .lock()
        .agents
        .insert(root.to_hex(), placed_with(&[child]));
    hub.note_processes(&root.to_hex(), Vec::new());
    assert!(hub.working_spawns().is_empty());
    assert!(hub.take_done_spawns(|_| true).is_empty());
}
