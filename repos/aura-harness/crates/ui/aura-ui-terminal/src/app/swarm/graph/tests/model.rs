use super::{cloud, graph_with, split_places};
use crate::app::swarm::graph::model::{
    MachineKind, Place, RunnerSource, SlotFill, SlotState, SwarmGraph, LOCAL_NAME,
};
use crate::app::swarm::tree::NodeState;
use crate::events::{InstancePlace, InstanceState};

/// Each machine's name and the codes of its slots, in order.
fn machines(graph: &SwarmGraph) -> Vec<(String, Vec<String>)> {
    (graph.machines.iter())
        .map(|m| {
            (
                m.name.clone(),
                m.slots.iter().map(|s| s.code.clone()).collect(),
            )
        })
        .collect()
}

fn names(list: &[(&str, &[&str])]) -> Vec<(String, Vec<String>)> {
    (list.iter())
        .map(|(name, codes)| {
            let codes = codes.iter().map(|code| (*code).to_owned()).collect();
            ((*name).to_owned(), codes)
        })
        .collect()
}

/// A case: its name, where agents run, and the machines and slots it
/// gives.
type GroupCase<'a> = (
    &'a str,
    Vec<(&'a str, Place)>,
    Vec<(&'a str, &'a [&'a str])>,
);

#[test]
fn agents_group_into_the_machines_they_run_on() {
    let all = ["CO", "LE", "R1", "S1", "R2", "R3", "S2"];
    let cases: [GroupCase<'_>; 3] = [
        ("all here", vec![], vec![(LOCAL_NAME, &all)]),
        (
            "a member and its subagent on its machine",
            vec![
                ("r1", cloud("r1", Some("aura-r1-0001"))),
                ("s1", cloud("r1", Some("aura-r1-0001"))),
            ],
            vec![
                (LOCAL_NAME, &["CO", "LE", "R2", "R3", "S2"]),
                ("aura-r1-0001", &["R1", "S1"]),
            ],
        ),
        (
            "two members on two machines, one not yet named",
            split_places(),
            vec![
                (LOCAL_NAME, &["CO", "LE", "R2"]),
                ("aura-r1-0001", &["R1", "S1"]),
                ("cloud · R3", &["R3", "S2"]),
            ],
        ),
    ];
    for (case, places, want) in cases {
        let graph = graph_with(&places, None);
        assert_eq!(machines(&graph), names(&want), "{case}");
    }
}

#[test]
fn a_subagent_nests_under_its_parent_on_one_machine_and_names_a_parent_elsewhere() {
    let graph = graph_with(&split_places(), None);
    let slot = |machine: usize, code: &str| {
        graph.machines[machine]
            .slots
            .iter()
            .find(|slot| slot.code == code)
            .cloned()
            .expect("the slot")
    };
    let r1 = slot(1, "R1");
    assert_eq!((r1.depth, r1.parent_code.as_deref()), (0, Some("LE")));
    let s1 = slot(1, "S1");
    assert_eq!((s1.depth, s1.parent_code), (1, None), "same machine");
    let r3 = slot(2, "R3");
    assert_eq!(r3.parent_code.as_deref(), Some("CO"));
    let le = slot(0, "LE");
    assert_eq!(le.parent_code, None, "with the coordinator here");
    assert_eq!(graph.machines[1].key, "cloud:r1");
    assert_eq!(graph.machines[1].status.as_deref(), Some("ready"));
}

#[test]
fn edges_join_a_parents_machine_to_its_childs_once() {
    let graph = graph_with(&split_places(), None);
    assert_eq!(graph.edges, [(0, 1), (0, 2)]);
    // `r1` and `r2`, both run by `le`, on one machine: one edge.
    let shared = [
        ("r1", cloud("x", None)),
        ("s1", cloud("x", None)),
        ("r2", cloud("x", None)),
    ];
    let graph = graph_with(&shared, None);
    assert_eq!(graph.edges, [(0, 1)]);
}

fn runner(place: InstancePlace, state: InstanceState) -> RunnerSource {
    RunnerSource {
        code: "MRU1".into(),
        state,
        place,
        running: Some(("q17".into(), "aura/footer".into(), Some("R1".into()))),
        queued: 2,
    }
}

#[test]
fn a_cloud_runner_has_a_machine_of_its_own_and_a_local_one_a_slot_here() {
    let cloud_runner = InstancePlace::Cloud {
        machine: "aura-queue-1".into(),
    };
    let graph = graph_with(&[], Some(runner(cloud_runner, InstanceState::Running)));
    let last = graph.machines.last().expect("the runner's machine");
    assert_eq!(
        (last.kind, last.name.as_str()),
        (MachineKind::Runner, "aura-queue-1")
    );
    assert_eq!(last.slots[0].state, SlotState::Working);
    let line = "q17 · aura/footer · R1".to_owned();
    assert_eq!(last.slots[0].fill, SlotFill::Runner { line });

    let mut idle = runner(InstancePlace::Local, InstanceState::Idle);
    idle.running = None;
    let graph = graph_with(&[], Some(idle));
    assert_eq!(graph.machines.len(), 1, "no machine of its own");
    let slot = graph.machines[0].slots.last().expect("its slot");
    assert_eq!((slot.code.as_str(), slot.state), ("MRU1", SlotState::Idle));
    let line = "2 queued".to_owned();
    assert_eq!(slot.fill, SlotFill::Runner { line });
}

#[test]
fn this_computer_holding_no_one_shows_an_empty_slot() {
    let everyone: Vec<(&str, Place)> = ["co", "le", "r1", "s1", "r2", "r3", "s2"]
        .into_iter()
        .map(|id| (id, cloud("co", Some("aura-co"))))
        .collect();
    let graph = graph_with(&everyone, None);
    assert_eq!(graph.machines[0].name, LOCAL_NAME, "always first");
    let empty = &graph.machines[0].slots;
    assert_eq!(empty.len(), 1);
    assert_eq!(
        (&empty[0].fill, empty[0].state),
        (&SlotFill::Empty, SlotState::Empty)
    );
    assert!(graph.edges.is_empty(), "every agent on one machine");
}

#[test]
fn every_state_maps_to_its_slot_state() {
    let nodes = [
        (NodeState::Working, SlotState::Working),
        (NodeState::Starting, SlotState::Starting),
        (NodeState::Waiting, SlotState::Starting),
        (NodeState::Held, SlotState::Held),
        (NodeState::Failed, SlotState::Failed),
        (NodeState::Done, SlotState::Idle),
        (NodeState::Idle, SlotState::Idle),
    ];
    for (node, slot) in nodes {
        assert_eq!(SlotState::of_node(node), slot, "{node:?}");
    }
    let instances = [
        (InstanceState::Running, SlotState::Working),
        (InstanceState::Idle, SlotState::Idle),
        (InstanceState::Stuck, SlotState::Failed),
        (InstanceState::Stopped, SlotState::Empty),
    ];
    for (instance, slot) in instances {
        assert_eq!(SlotState::of_instance(instance), slot, "{instance:?}");
    }
    let words: Vec<&str> = [
        SlotState::Working,
        SlotState::Starting,
        SlotState::Held,
        SlotState::Failed,
        SlotState::Idle,
        SlotState::Empty,
    ]
    .map(SlotState::word)
    .to_vec();
    assert_eq!(
        words,
        ["working", "starting", "held", "failed", "idle", "empty"]
    );
}

#[test]
fn the_test_channels_agents_take_the_states_the_tree_gives_them() {
    let graph = graph_with(&[], None);
    let state = |code: &str| {
        (graph.machines[0].slots.iter())
            .find(|slot| slot.code == code)
            .map(|slot| slot.state)
    };
    assert_eq!(state("R1"), Some(SlotState::Working));
    assert_eq!(state("R3"), Some(SlotState::Held));
    assert_eq!(state("R2"), Some(SlotState::Idle), "done reads idle");
    assert_eq!(state("MR"), None, "the system member is the runner's");
}
