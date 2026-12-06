use super::*;
use crate::entry::{MergeRequest, Origin, QueuedPush};
use crate::report::{Failure, FailureKind};
use crate::state::QueueState;
use crate::tree::LeafFate;
use chrono::Utc;

mod places;

/// Running entries, one per `(branch, folder)`, each changing a file in
/// its folder.
fn entries(of: &[(&str, &str)]) -> Vec<MergeEntry> {
    let mut state = QueueState::default();
    for (branch, _) in of {
        let request = MergeRequest {
            push: QueuedPush {
                branch: (*branch).to_string(),
                head: format!("h-{branch}"),
                remote: Some("origin".to_string()),
            },
            origin: Origin::default(),
        };
        state.enqueue(request, Utc::now());
    }
    let mut claimed = state.claim_batch(of.len(), Utc::now());
    for (entry, (_, folder)) in claimed.iter_mut().zip(of) {
        entry.files = vec![format!("{folder}/lib.rs")];
    }
    claimed
}

fn branches(chain: &[MergeEntry]) -> Vec<&str> {
    chain.iter().map(|entry| entry.branch.as_str()).collect()
}

fn passed(chain: &[MergeEntry]) -> LeafFate {
    LeafFate {
        joined: chain.len(),
        check: LeafCheck::Passed,
    }
}

fn failed(chain: &[MergeEntry]) -> LeafFate {
    LeafFate {
        joined: chain.len(),
        check: LeafCheck::Failed(failure()),
    }
}

fn failure() -> Failure {
    Failure::new(FailureKind::Check, "test failed")
}

fn merged() -> RunOutcome {
    RunOutcome::Merged {
        merged: "m".to_string(),
        note: "landed".to_string(),
        pr: None,
    }
}

/// The outcome of `planned` with every leaf chain as `leaf` says and
/// every root group as `root` says.
fn ended(planned: &Planned, leaf: fn(&[MergeEntry]) -> LeafFate, root: &GroupFate) -> RoundOutcome {
    RoundOutcome {
        root: planned
            .round
            .root
            .iter()
            .map(|group| match root {
                GroupFate::Landed(_) => GroupFate::Landed(vec![merged(); group.len()]),
                other => other.clone(),
            })
            .collect(),
        leaves: planned
            .round
            .leaves
            .iter()
            .map(|chain| leaf(chain))
            .collect(),
        held: None,
    }
}

#[test]
fn new_entries_spread_over_the_leaves_and_those_of_one_folder_share_a_leaf() {
    let claimed = entries(&[("a1", "a"), ("b1", "b"), ("a2", "a"), ("c1", "c")]);
    let mut forest = Forest::default();
    let planned = forest.plan(&claimed, 3, 4);
    let chains: Vec<Vec<&str>> = planned.round.leaves.iter().map(|c| branches(c)).collect();
    assert_eq!(chains, [vec!["a1", "a2"], vec!["b1"], vec!["c1"]]);
    assert!(planned.round.root.is_empty());
}

#[test]
fn a_group_its_leaf_passed_goes_to_the_root_and_lands() {
    let claimed = entries(&[("a1", "a"), ("b1", "b")]);
    let mut forest = Forest::default();
    let first = forest.plan(&claimed, 2, 4);
    let applied = forest.apply(&first, &ended(&first, passed, &GroupFate::Waits));
    assert!(applied.landed.is_empty());
    assert!(applied
        .notes
        .iter()
        .all(|(_, note)| note.contains("waits for the root")));

    let second = forest.plan(&claimed, 2, 4);
    let groups: Vec<Vec<&str>> = second.round.root.iter().map(|g| branches(g)).collect();
    assert_eq!(groups, [vec!["a1"], vec!["b1"]]);
    assert!(second.round.leaves.is_empty(), "nothing new to check");
    let applied = forest.apply(
        &second,
        &ended(&second, passed, &GroupFate::Landed(Vec::new())),
    );
    assert_eq!(applied.landed.len(), 2);
    assert_eq!(
        forest.wanted(2, 4),
        8,
        "holds nothing; room for a group on each leaf"
    );
}

#[test]
fn a_failing_chain_is_halved_until_its_culprit_runs_alone() {
    let claimed = entries(&[("a1", "a"), ("a2", "a"), ("a3", "a"), ("a4", "a")]);
    let mut forest = Forest::default();
    let first = forest.plan(&claimed, 2, 4);
    forest.apply(&first, &ended(&first, failed, &GroupFate::Waits));

    let second = forest.plan(&claimed, 2, 4);
    assert_eq!(
        branches(&second.round.leaves[0]),
        ["a1", "a2"],
        "the front half"
    );
    forest.apply(&second, &ended(&second, passed, &GroupFate::Waits));

    let third = forest.plan(&claimed, 2, 4);
    let groups: Vec<Vec<&str>> = third.round.root.iter().map(|g| branches(g)).collect();
    assert_eq!(
        groups,
        [vec!["a1", "a2"]],
        "the passing half goes to the root"
    );
    assert_eq!(
        branches(&third.round.leaves[0]),
        ["a3"],
        "the failure is in the rest"
    );
    forest.apply(&third, &ended(&third, failed, &GroupFate::Waits));

    let fourth = forest.plan(&claimed, 2, 4);
    assert_eq!(branches(&fourth.alone), ["a3"]);
}

#[test]
fn a_group_failing_at_the_root_goes_back_to_its_leaf_to_be_narrowed_down() {
    let claimed = entries(&[("a1", "a"), ("a2", "a")]);
    let mut forest = Forest::default();
    let first = forest.plan(&claimed, 2, 4);
    forest.apply(&first, &ended(&first, passed, &GroupFate::Waits));
    let second = forest.plan(&claimed, 2, 4);
    let applied = forest.apply(
        &second,
        &ended(&second, passed, &GroupFate::Failed(failure())),
    );
    assert!(applied
        .notes
        .iter()
        .all(|(_, note)| note.contains("failed the root's check")));

    let third = forest.plan(&claimed, 2, 4);
    assert!(third.round.root.is_empty());
    assert_eq!(
        branches(&third.round.leaves[0]),
        ["a1"],
        "probing its front half"
    );
}

#[test]
fn a_conflicting_group_is_merged_with_main_again_by_its_leaf() {
    let claimed = entries(&[("a1", "a"), ("a2", "a")]);
    let mut forest = Forest::default();
    let first = forest.plan(&claimed, 1, 4);
    forest.apply(&first, &ended(&first, passed, &GroupFate::Waits));
    let second = forest.plan(&claimed, 1, 4);
    forest.apply(&second, &ended(&second, passed, &GroupFate::Conflicted));

    let third = forest.plan(&claimed, 1, 4);
    assert!(third.round.root.is_empty());
    assert_eq!(branches(&third.round.leaves[0]), ["a1", "a2"]);
}

#[test]
fn an_entry_that_cannot_join_its_leafs_chain_runs_alone() {
    let claimed = entries(&[("a1", "a"), ("a2", "a"), ("a3", "a")]);
    let mut forest = Forest::default();
    let first = forest.plan(&claimed, 1, 4);
    let joined_one = |_: &[MergeEntry]| LeafFate {
        joined: 1,
        check: LeafCheck::Passed,
    };
    forest.apply(&first, &ended(&first, joined_one, &GroupFate::Waits));

    let second = forest.plan(&claimed, 1, 4);
    assert_eq!(branches(&second.alone), ["a2"]);
    assert_eq!(branches(&second.round.root[0]), ["a1"]);
    assert_eq!(branches(&second.round.leaves[0]), ["a3"]);
}

#[test]
fn what_was_not_claimed_again_is_forgotten() {
    let claimed = entries(&[("a1", "a"), ("b1", "b")]);
    let mut forest = Forest::default();
    let first = forest.plan(&claimed, 2, 4);
    forest.apply(&first, &ended(&first, passed, &GroupFate::Waits));
    let second = forest.plan(&claimed[1..], 2, 4);
    let groups: Vec<Vec<&str>> = second.round.root.iter().map(|g| branches(g)).collect();
    assert_eq!(groups, [vec!["b1"]]);
}

#[test]
fn the_root_takes_groups_in_turn_across_the_leaves() {
    let mut forest = Forest::default();
    let claimed = entries(&[("a1", "a"), ("b1", "b"), ("a2", "a"), ("b2", "b")]);
    // Groups of one: each leaf passes one per round.
    for _ in 0..2 {
        let planned = forest.plan(&claimed, 2, 1);
        let mut outcome = ended(&planned, passed, &GroupFate::Waits);
        outcome.root = vec![GroupFate::Waits; planned.round.root.len()];
        forest.apply(&planned, &outcome);
    }
    let planned = forest.plan(&claimed, 2, 1);
    let groups: Vec<Vec<&str>> = planned.round.root.iter().map(|g| branches(g)).collect();
    assert_eq!(groups, [vec!["a1"], vec!["b1"], vec!["a2"], vec!["b2"]]);
}

#[test]
fn a_backlogged_leaf_takes_nothing_new() {
    let mut forest = Forest::default();
    let many: Vec<(String, &str)> = (0..BACKLOG + 2).map(|n| (format!("a{n}"), "a")).collect();
    let of: Vec<(&str, &str)> = many.iter().map(|(b, f)| (b.as_str(), *f)).collect();
    let claimed = entries(&of);
    let mut ready = forest.plan(&claimed[..BACKLOG], 1, BACKLOG);
    forest.apply(&ready, &ended(&ready, passed, &GroupFate::Waits));
    ready = forest.plan(&claimed, 1, BACKLOG);
    assert!(ready.round.leaves.is_empty(), "backlogged");
    assert_eq!(ready.idle.len(), 2, "{:?}", ready.idle);
    assert!(ready
        .idle
        .iter()
        .all(|(_, note)| note.contains("leaf with room")));
    forest.apply(&ready, &ended(&ready, passed, &GroupFate::Waits));
    assert_eq!(forest.wanted(1, BACKLOG), BACKLOG, "only what it holds");
}
