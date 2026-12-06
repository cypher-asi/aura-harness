//! The merge pipeline under the machines: which branches get a box, where
//! each entry is listed, and what is wired to what, with a tree of checks
//! and without.

use super::{piped, runner, NOW};
use crate::app::swarm::graph::model::{
    Machine, MachineKind, RunnerSource, SlotFill, SlotState, SwarmGraph, LOCAL_NAME,
};
use crate::app::swarm::graph::pipeline::{stop_of, Stop, QUEUE_NAME};
use crate::app::swarm::tree::tests::entry;
use crate::events::{
    InstancePlace, InstanceState, MergeEntryView, MergeQueueView, MergeStateView, TreeAtView,
    TreePlaceView,
};

use MergeStateView::{Failed, Merged, Queued, Running, Superseded};

/// The queue of `entries`, oldest first, with `leaves` leaves, landing
/// on `main` of `o/r`.
fn queue(leaves: usize, entries: Vec<MergeEntryView>) -> MergeQueueView {
    MergeQueueView {
        target: "main".into(),
        repo: "/src/r".into(),
        web: Some("https://github.com/o/r".into()),
        entries: entries.into_iter().rev().collect(),
        leaves,
        ..MergeQueueView::default()
    }
}

/// `entry` held by `leaf` (none for `None`) at `at`.
fn placed(entry: MergeEntryView, leaf: Option<usize>, at: TreeAtView) -> MergeEntryView {
    MergeEntryView {
        place: Some(TreePlaceView { leaf, at }),
        ..entry
    }
}

fn cloud_runner() -> RunnerSource {
    let machine = "aura-queue-1".into();
    runner(InstancePlace::Cloud { machine }, InstanceState::Running)
}

/// The box named `name`.
fn named<'a>(graph: &'a SwarmGraph, name: &str) -> (usize, &'a Machine) {
    let at = graph.machines.iter().position(|m| m.name == name);
    let at = at.unwrap_or_else(|| panic!("no box {name:?} among {:?}", names(graph)));
    (at, &graph.machines[at])
}

fn names(graph: &SwarmGraph) -> Vec<&str> {
    graph.machines.iter().map(|m| m.name.as_str()).collect()
}

/// The names of the boxes `name`'s box has an edge to.
fn below<'a>(graph: &'a SwarmGraph, name: &str) -> Vec<&'a str> {
    let (at, _) = named(graph, name);
    (graph.edges.iter())
        .filter(|&&(from, _)| from == at)
        .map(|&(_, to)| graph.machines[to].name.as_str())
        .collect()
}

/// Each slot of `machine`: its code, its name, and the word at its end.
fn rows(machine: &Machine) -> Vec<(&str, &str, &str)> {
    (machine.slots.iter())
        .map(|slot| (slot.code.as_str(), slot.who.as_str(), slot.said()))
        .collect()
}

fn line_of(machine: &Machine, slot: usize) -> &str {
    match &machine.slots[slot].fill {
        SlotFill::Runner { line }
        | SlotFill::Entry { line, .. }
        | SlotFill::Target { line }
        | SlotFill::Note { line } => line,
        SlotFill::Node(_) | SlotFill::Empty => "",
    }
}

/// A queue with no tree: `r1`'s and `r2`'s entries under test together,
/// `r3`'s waiting.
fn batch_graph() -> SwarmGraph {
    let entries = vec![
        entry("q1", "r1", Running),
        entry("q2", "r2", Running),
        entry("q3", "r3", Queued),
    ];
    piped(&[], Some(cloud_runner()), &queue(0, entries), &[])
}

#[test]
fn without_a_tree_each_branch_goes_to_the_runner_and_the_runner_to_the_target() {
    let graph = batch_graph();
    assert_eq!(
        names(&graph),
        [
            LOCAL_NAME,
            "aura/q1",
            "aura/q2",
            "aura/q3",
            "aura-queue-1",
            "main"
        ],
        "the machines, each agent's branch in the tree's order, the runner, the target"
    );
    for branch in ["aura/q1", "aura/q2", "aura/q3"] {
        assert_eq!(named(&graph, branch).1.kind, MachineKind::Branch);
        assert_eq!(below(&graph, branch), ["aura-queue-1"], "{branch}");
    }
    assert_eq!(
        below(&graph, LOCAL_NAME),
        ["aura/q1", "aura/q2", "aura/q3"],
        "each agent's machine to its branch"
    );
    assert_eq!(below(&graph, "aura-queue-1"), ["main"]);
    assert_eq!(below(&graph, "main"), [""; 0]);
}

#[test]
fn without_a_tree_the_runner_lists_every_entry_under_test() {
    let graph = batch_graph();
    let (_, runner) = named(&graph, "aura-queue-1");
    assert_eq!(runner.kind, MachineKind::Runner);
    assert_eq!(
        rows(runner),
        [
            ("MRU1", "merge-runner", "working"),
            ("q1", "aura/q1", "testing"),
            ("q2", "aura/q2", "testing"),
        ],
        "both entries of the batch, not the first alone"
    );
    assert_eq!(line_of(runner, 0), "testing 2 together · 1 queued");
    assert_eq!(line_of(runner, 1), "R1");

    let (_, branch) = named(&graph, "aura/q3");
    assert_eq!(rows(branch), [("q3", "", "queued")]);
    assert_eq!(branch.slots[0].state, SlotState::Idle);
    let (_, target) = named(&graph, "main");
    assert_eq!(target.kind, MachineKind::Target);
    assert_eq!(rows(target), [("", "o/r", "open")]);
    assert_eq!(line_of(target, 0), "3 on the way");
}

/// A tree of two leaves: `r1`'s entry checked on the first, `r2`'s
/// passed on the second, `r3`'s at the root, another channel's waiting
/// on the first, and the lead's in no leaf yet.
fn tree_graph() -> SwarmGraph {
    use TreeAtView::{Checking, Passed, Root, Waiting};
    let entries = vec![
        placed(entry("q1", "r1", Running), Some(0), Checking),
        placed(entry("q2", "r2", Queued), Some(1), Passed),
        placed(entry("q3", "r3", Running), Some(1), Root),
        placed(entry("q4", "x9", Queued), Some(0), Waiting),
        entry("q5", "le", Queued),
    ];
    piped(&[], Some(cloud_runner()), &queue(2, entries), &[])
}

#[test]
fn with_a_tree_each_branch_goes_to_the_leaf_that_holds_it_and_every_leaf_to_the_root() {
    let graph = tree_graph();
    assert_eq!(
        names(&graph),
        [
            LOCAL_NAME,
            "aura/q5",
            "aura/q1",
            "aura/q2",
            "aura/q3",
            "leaf 1",
            "leaf 2",
            "aura-queue-1",
            "main"
        ],
        "no branch box for another channel's entry"
    );
    assert_eq!(below(&graph, "aura/q1"), ["leaf 1"]);
    assert_eq!(below(&graph, "aura/q2"), ["leaf 2"]);
    assert_eq!(below(&graph, "aura/q3"), ["aura-queue-1"], "at the root");
    assert_eq!(below(&graph, "aura/q5"), ["aura-queue-1"], "in no leaf yet");
    assert_eq!(below(&graph, "leaf 1"), ["aura-queue-1"]);
    assert_eq!(below(&graph, "leaf 2"), ["aura-queue-1"]);
    assert_eq!(below(&graph, "aura-queue-1"), ["main"]);
}

#[test]
fn with_a_tree_each_leaf_lists_what_it_holds_and_the_root_what_it_checks() {
    let graph = tree_graph();
    let (_, first) = named(&graph, "leaf 1");
    assert_eq!(first.kind, MachineKind::Leaf, "a worker, not a machine");
    assert_eq!(first.status.as_deref(), Some("checking"));
    assert_eq!(
        rows(first),
        [("q1", "aura/q1", "checking"), ("q4", "aura/q4", "waiting")],
        "with the other channel's entry it holds"
    );
    let (_, second) = named(&graph, "leaf 2");
    assert_eq!(second.status.as_deref(), Some("passed"));
    assert_eq!(rows(second), [("q2", "aura/q2", "passed")]);

    let (_, root) = named(&graph, "aura-queue-1");
    assert_eq!(
        rows(root),
        [
            ("MRU1", "merge-runner", "working"),
            ("q3", "aura/q3", "root")
        ]
    );
    assert_eq!(line_of(root, 0), "root of 2 leaves · testing · 1 queued");
    let (_, branch) = named(&graph, "aura/q1");
    assert_eq!(line_of(branch, 0), "R1 · leaf 1 checking");
    let (_, branch) = named(&graph, "aura/q3");
    assert_eq!(line_of(branch, 0), "R3 · at the root");
}

#[test]
fn a_leaf_that_holds_nothing_is_idle_and_a_full_one_folds_what_it_cant_list() {
    let held = (1..=6).map(|at| {
        let entry = entry(&format!("q{at}"), "x9", Queued);
        placed(entry, Some(0), TreeAtView::Waiting)
    });
    let graph = piped(&[], None, &queue(3, held.collect()), &[]);
    let (_, full) = named(&graph, "leaf 1");
    assert_eq!(full.status.as_deref(), Some("waiting"));
    assert_eq!(full.slots.len(), 5, "four entries and the rest");
    assert_eq!(rows(full)[4], ("", "+2 more", ""));
    for idle in ["leaf 2", "leaf 3"] {
        let (_, leaf) = named(&graph, idle);
        assert_eq!(leaf.status.as_deref(), Some("idle"));
        assert_eq!(rows(leaf), [("", "no entries", "idle")]);
        assert!(leaf.slots[0].fill.opens(), "the runner's panel");
    }
    // A queue that says it has no tree, while an entry says a leaf holds
    // it, has one.
    let held = placed(entry("q1", "r1", Running), Some(1), TreeAtView::Checking);
    let graph = piped(&[], None, &queue(0, vec![held]), &[]);
    assert_eq!(below(&graph, "aura/q1"), ["leaf 2"]);
    assert_eq!(below(&graph, "leaf 1"), [QUEUE_NAME]);
}

#[test]
fn a_failed_entry_and_a_branch_the_queue_never_saw_have_no_wire_down() {
    let failed = MergeEntryView {
        detail: Some("cargo test failed\nthe rest".into()),
        changed_at: Some("2026-01-02T00:00:00Z".into()),
        ..entry("q2", "r1", Failed)
    };
    let queue = queue(
        0,
        vec![
            entry("q1", "r1", Merged),
            failed,
            entry("q3", "r2", Superseded),
            entry("q4", "le", Merged),
        ],
    );
    let branches = [
        ("co", "main"),
        ("le", "aura/q4"),
        ("r3", "aura/wip"),
        ("s2", "aura/wip"),
    ];
    let graph = piped(&[], None, &queue, &branches);
    assert_eq!(
        names(&graph),
        [LOCAL_NAME, "aura/q2", "aura/wip", QUEUE_NAME, "main"],
        "none for the target, a landed branch or a superseded entry"
    );
    let (_, broke) = named(&graph, "aura/q2");
    assert_eq!(rows(broke), [("q2", "", "failed")]);
    assert_eq!(broke.slots[0].state, SlotState::Failed);
    assert_eq!(line_of(broke, 0), "R1 · cargo test failed");
    assert_eq!(below(&graph, "aura/q2"), [""; 0], "back with its agent");

    let (_, wip) = named(&graph, "aura/wip");
    assert_eq!(
        rows(wip),
        [("R3 S2", "", "not shipped")],
        "both agents on it"
    );
    assert!(!wip.slots[0].fill.opens());
    assert_eq!(below(&graph, "aura/wip"), [""; 0]);
    assert_eq!(below(&graph, LOCAL_NAME), ["aura/q2", "aura/wip"]);

    let (_, local) = named(&graph, QUEUE_NAME);
    assert_eq!(local.kind, MachineKind::Queue, "no runner: tested here");
    assert_eq!(local.status.as_deref(), Some("this computer"));
    assert_eq!(rows(local), [("", "runner", "idle")]);
    assert_eq!(line_of(local, 0), "nothing to land");
}

#[test]
fn the_target_lists_its_newest_landings_and_says_when_it_is_broken_or_held() {
    let landed = |id: &str, at: &str| MergeEntryView {
        finished_at: Some(at.into()),
        merged: Some(format!("{id}sha")),
        ..entry(id, "r1", Merged)
    };
    let mut queue = queue(
        0,
        vec![
            landed("q1", "2026-01-01T00:00:00Z"),
            landed("q2", "2026-01-01T11:00:00Z"),
            landed("q3", "2026-01-01T11:57:00Z"),
            landed("q4", "2026-01-01T11:59:30Z"),
        ],
    );
    let target = |queue: &MergeQueueView| named(&piped(&[], None, queue, &[]), "main").1.clone();
    let open = target(&queue);
    assert_eq!(
        rows(&open),
        [
            ("", "o/r", "open"),
            ("q4", "R1", "now"),
            ("q3", "R1", "3m ago"),
            ("q2", "R1", "1h ago"),
        ],
        "the newest three at {NOW}"
    );
    assert_eq!(line_of(&open, 0), "nothing on the way");
    assert_eq!(line_of(&open, 1), "q4sha · aura/q4");
    assert_eq!(open.slots[1].state, SlotState::Landed);
    let opens = SlotFill::Entry {
        id: "q4".into(),
        line: "q4sha · aura/q4".into(),
    };
    assert_eq!(open.slots[1].fill, opens, "a landing opens its entry");

    queue.paused = Some("the user: a release".into());
    let held = target(&queue);
    assert_eq!(
        (held.slots[0].state, held.slots[0].said()),
        (SlotState::Held, "held")
    );
    assert_eq!(line_of(&held, 0), "the user: a release");
    queue.broken = Some("cargo test fails on main\nmore".into());
    let broken = target(&queue);
    assert_eq!(broken.slots[0].state, SlotState::Failed, "over a hold");
    assert_eq!(broken.slots[0].said(), "broken");
    assert_eq!(line_of(&broken, 0), "cargo test fails on main");

    queue.web = None;
    assert_eq!(target(&queue).slots[0].who, "r", "the folder's name");
}

#[test]
fn an_entry_stops_at_its_leaf_the_runner_or_in_line() {
    use TreeAtView::{Alone, Checking, Narrowing, Passed, Root, Waiting};
    let at = |state, leaf, at| placed(entry("q1", "r1", state), leaf, at);
    let cases = [
        (at(Queued, Some(2), Waiting), Some(Stop::Leaf(2))),
        (at(Running, Some(0), Checking), Some(Stop::Leaf(0))),
        (at(Running, Some(1), Narrowing), Some(Stop::Leaf(1))),
        (at(Queued, Some(1), Passed), Some(Stop::Leaf(1))),
        (at(Running, Some(1), Root), Some(Stop::Runner)),
        (at(Queued, None, Alone), Some(Stop::Runner)),
        (at(Queued, None, Waiting), Some(Stop::Line)),
        (entry("q1", "r1", Queued), Some(Stop::Line)),
        (entry("q1", "r1", Running), Some(Stop::Runner)),
        (at(Merged, Some(1), Root), None),
        (entry("q1", "r1", Failed), None),
    ];
    for (entry, want) in &cases {
        assert_eq!(stop_of(entry, true), *want, "{:?}", entry.place);
    }
    let held = at(Queued, Some(2), Waiting);
    assert_eq!(stop_of(&held, false), Some(Stop::Line), "no tree");
    let checked = at(Running, Some(0), Checking);
    assert_eq!(stop_of(&checked, false), Some(Stop::Runner), "no tree");
}
