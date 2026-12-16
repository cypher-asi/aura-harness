//! Where the forest says each entry is ([`crate::tree::place`]).

use super::*;
use crate::tree::place::{PlaceAt, TreePlace};

/// The place of `branch`'s entry among `places`.
fn place_in(
    places: &[(EntryId, TreePlace)],
    claimed: &[MergeEntry],
    branch: &str,
) -> Option<TreePlace> {
    let id = &claimed.iter().find(|entry| entry.branch == branch)?.id;
    let found = places.iter().find(|(placed, _)| placed == id);
    found.map(|(_, place)| *place)
}

/// Where `forest` has `branch`'s entry between rounds.
fn held(forest: &Forest, claimed: &[MergeEntry], branch: &str) -> Option<TreePlace> {
    let entry = claimed.iter().find(|entry| entry.branch == branch)?;
    Some(forest.place_of(&entry.id))
}

#[test]
fn entries_are_checked_on_their_leaf_then_wait_for_the_root_then_are_at_it() {
    let claimed = entries(&[("a1", "a"), ("a2", "a"), ("b1", "b")]);
    let mut forest = Forest::default();
    let first = forest.plan(&claimed, 2, 4);
    let places = first.places(&forest);
    assert_eq!(places.len(), 3, "every claimed entry, once: {places:?}");
    for (branch, leaf) in [("a1", 0), ("a2", 0), ("b1", 1)] {
        assert_eq!(
            place_in(&places, &claimed, branch),
            Some(TreePlace::on(leaf, PlaceAt::Checking)),
            "{branch}"
        );
    }
    forest.apply(&first, &ended(&first, passed, &GroupFate::Waits));
    for (branch, leaf) in [("a1", 0), ("a2", 0), ("b1", 1)] {
        assert_eq!(
            held(&forest, &claimed, branch),
            Some(TreePlace::on(leaf, PlaceAt::Passed)),
            "{branch}"
        );
    }

    let second = forest.plan(&claimed, 2, 4);
    let places = second.places(&forest);
    for (branch, leaf) in [("a1", 0), ("a2", 0), ("b1", 1)] {
        assert_eq!(
            place_in(&places, &claimed, branch),
            Some(TreePlace::on(leaf, PlaceAt::Root)),
            "{branch}"
        );
    }
}

#[test]
fn a_failing_chain_is_narrowed_on_its_leaf_until_its_culprit_runs_alone() {
    let claimed = entries(&[("a1", "a"), ("a2", "a"), ("a3", "a"), ("a4", "a")]);
    let narrowing = Some(TreePlace::on(0, PlaceAt::Narrowing));
    let mut forest = Forest::default();
    let first = forest.plan(&claimed, 2, 4);
    forest.apply(&first, &ended(&first, failed, &GroupFate::Waits));
    for branch in ["a1", "a2", "a3", "a4"] {
        assert_eq!(held(&forest, &claimed, branch), narrowing, "{branch}");
    }

    // The front half is checked; the rest waits its turn on the leaf.
    let second = forest.plan(&claimed, 2, 4);
    let places = second.places(&forest);
    assert_eq!(places.len(), 4, "the waiting half once: {places:?}");
    for branch in ["a1", "a2", "a3", "a4"] {
        assert_eq!(place_in(&places, &claimed, branch), narrowing, "{branch}");
    }
    forest.apply(&second, &ended(&second, passed, &GroupFate::Waits));
    let passed_there = Some(TreePlace::on(0, PlaceAt::Passed));
    assert_eq!(held(&forest, &claimed, "a1"), passed_there);
    assert_eq!(held(&forest, &claimed, "a3"), narrowing);

    let third = forest.plan(&claimed, 2, 4);
    let places = third.places(&forest);
    let at_root = Some(TreePlace::on(0, PlaceAt::Root));
    assert_eq!(place_in(&places, &claimed, "a2"), at_root);
    assert_eq!(place_in(&places, &claimed, "a3"), narrowing);
    assert_eq!(place_in(&places, &claimed, "a4"), narrowing);
    forest.apply(&third, &ended(&third, failed, &GroupFate::Waits));
    assert_eq!(held(&forest, &claimed, "a3"), narrowing);
    let waiting = Some(TreePlace::on(0, PlaceAt::Waiting));
    assert_eq!(held(&forest, &claimed, "a4"), waiting, "not the culprit");

    let fourth = forest.plan(&claimed, 2, 4);
    let places = fourth.places(&forest);
    let alone = Some(TreePlace::off(PlaceAt::Alone));
    assert_eq!(place_in(&places, &claimed, "a3"), alone);
    assert_eq!(place_in(&places, &claimed, "a4"), waiting);
    assert_eq!(place_in(&places, &claimed, "a1"), at_root);
}

#[test]
fn a_group_failing_at_the_root_is_narrowed_on_its_leaf() {
    let claimed = entries(&[("a1", "a"), ("a2", "a")]);
    let mut forest = Forest::default();
    let first = forest.plan(&claimed, 2, 4);
    forest.apply(&first, &ended(&first, passed, &GroupFate::Waits));
    let second = forest.plan(&claimed, 2, 4);
    let broke = GroupFate::Failed(failure());
    forest.apply(&second, &ended(&second, passed, &broke));
    for branch in ["a1", "a2"] {
        assert_eq!(
            held(&forest, &claimed, branch),
            Some(TreePlace::on(0, PlaceAt::Narrowing)),
            "{branch}"
        );
    }
}

#[test]
fn an_entry_no_leaf_holds_waits_on_none() {
    let claimed = entries(&[("a1", "a")]);
    let forest = Forest::default();
    assert_eq!(
        held(&forest, &claimed, "a1"),
        Some(TreePlace::off(PlaceAt::Waiting))
    );
}
