#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;
use crate::entry::{MergeRequest, Origin, QueuedPush};
use crate::state::RunOutcome;
use chrono::Duration;

mod landed;

const OWNER: &str = "runner:m1";

fn push(branch: &str, head: &str) -> MergeRequest {
    MergeRequest {
        push: QueuedPush {
            branch: branch.to_string(),
            head: head.to_string(),
            remote: Some("origin".to_string()),
        },
        origin: Origin::default(),
    }
}

fn by_branch<'a>(state: &'a QueueState, branch: &str) -> Vec<&'a MergeEntry> {
    state
        .entries
        .iter()
        .filter(|entry| entry.branch == branch)
        .collect()
}

fn merged(sha: &str) -> RunOutcome {
    RunOutcome::Merged {
        merged: sha.to_string(),
        note: "landed".to_string(),
        pr: None,
    }
}

fn ids_by_branch(state: &QueueState) -> Vec<(&str, &str)> {
    state
        .entries
        .iter()
        .map(|e| (e.branch.as_str(), e.id.as_str()))
        .collect()
}

/// A hub and a runner that both took `a` and `b`, the runner first taking
/// an entry of its own so their ids differ.
fn hub_and_runner(now: DateTime<Utc>) -> (QueueState, QueueState) {
    let (mut hub, mut runner) = (QueueState::default(), QueueState::default());
    runner.enqueue(push("own", "o1"), now);
    for branch in ["a", "b"] {
        hub.enqueue(push(branch, &format!("{branch}1")), now);
        runner.enqueue(push(branch, &format!("{branch}1")), now);
    }
    (hub, runner)
}

#[test]
fn the_runners_run_shows_as_testing_under_the_runners_id() {
    let now = Utc::now();
    let (mut hub, mut runner) = hub_and_runner(now);
    runner.claim_next(now);
    let started = now + Duration::minutes(1);
    let a = runner.claim_next(started);
    assert!(a.is_none(), "one run at a time");
    runner.finish(&EntryId::from_seq(1), merged("m0"), started);
    let a = runner.claim_next(started).unwrap();
    assert_eq!(a.id.as_str(), "q2", "the runner's own id");

    let imported = hub.mirror(runner.entries.clone(), OWNER, started);

    let mirrored = by_branch(&hub, "a")[0];
    assert_eq!(mirrored.id.as_str(), "q2", "the runner's id");
    assert_eq!(mirrored.status, MergeStatus::Running);
    assert_eq!(mirrored.started_at, Some(started));
    assert_eq!(mirrored.tested_by.as_deref(), Some(OWNER));
    assert_eq!(imported.added.len(), 1, "the runner's own entry");
    let ids = ids_by_branch(&hub);
    assert_eq!(
        ids,
        [("a", "q2"), ("b", "q3"), ("own", "q1")],
        "the runner's"
    );
    assert!(imported.kept_ids.is_empty());
    assert_eq!(
        hub.mirror(runner.entries.clone(), OWNER, started).changed,
        0,
        "no news, no change"
    );

    // The runner lands it: the finish arrives, and the hub still says
    // where it ran.
    runner.finish(&a.id, merged("m1"), started);
    let imported = hub.mirror(runner.entries.clone(), OWNER, started);
    assert_eq!(imported.finished.len(), 1);
    let landed = by_branch(&hub, "a")[0];
    assert_eq!(
        (landed.id.as_str(), landed.status),
        ("q2", MergeStatus::Merged)
    );
    assert_eq!(landed.tested_by.as_deref(), Some(OWNER), "landed there");
}

#[test]
fn only_runs_on_the_runner_name_it_once_finished() {
    let now = Utc::now();
    let mut runner = QueueState::default();
    for branch in ["ran", "cancelled", "waits"] {
        runner.enqueue(push(branch, &format!("{branch}1")), now);
    }
    let ran = runner.claim_next(now).unwrap();
    runner.finish(&ran.id, merged("m1"), now);
    let cancelled = EntryId::from_seq(2);
    runner
        .act(&crate::QueueAction::Cancel { id: cancelled }, "user", now)
        .unwrap();

    let mut hub = QueueState::default();
    hub.mirror(runner.entries.clone(), OWNER, now);
    let tested_by = |branch| by_branch(&hub, branch)[0].tested_by.clone();
    assert_eq!(tested_by("ran").as_deref(), Some(OWNER));
    assert_eq!(tested_by("cancelled"), None, "never ran");
    assert_eq!(tested_by("waits"), None, "not run yet");
}

#[test]
fn a_runner_failure_queued_again_and_run_here_is_this_queues_own_run() {
    let now = Utc::now();
    let (mut hub, mut runner) = (QueueState::default(), QueueState::default());
    hub.enqueue(push("a", "a1"), now);
    runner.enqueue(push("a", "a1"), now);
    let run = runner.claim_next(now).unwrap();
    let failure = Failure::new(FailureKind::Check, "tests failed");
    runner.finish(&run.id, RunOutcome::Failed(failure), now);
    hub.mirror(runner.entries.clone(), OWNER, now);
    assert_eq!(hub.entries[0].tested_by.as_deref(), Some(OWNER));

    let id = hub.entries[0].id.clone();
    hub.act(&crate::QueueAction::Requeue { id }, "user", now)
        .unwrap();
    assert_eq!(hub.entries[0].tested_by, None, "waits again");
    // Even an entry still marked as another queue's starts as this one's.
    hub.entries[0].tested_by = Some(OWNER.to_string());
    let claimed = hub.claim_next(now).unwrap();
    assert_eq!(claimed.tested_by, None, "a run started here is its own");
}

#[test]
fn an_entry_the_hub_lacks_takes_the_runners_id_from_a_provisional_one() {
    let now = Utc::now();
    let mut hub = QueueState::default();
    // Queued while the runner was away, under a provisional id.
    hub.enqueue(push("a", "a1"), now);
    let mut runner = QueueState::default();
    runner.enqueue(push("x", "x1"), now);
    runner.next_seq = 5;
    runner.enqueue(push("y", "y1"), now);
    let imported = hub.mirror(runner.entries.clone(), OWNER, now);
    let id_of = |branch: &str| by_branch(&hub, branch)[0].id.as_str().to_string();
    assert_eq!(id_of("x"), "q1", "the runner's");
    assert_eq!(id_of("a"), "q2", "moved off the runner's name");
    assert_eq!(id_of("y"), "q5");
    assert_eq!(hub.next_seq, 6);
    assert!(imported.kept_ids.is_empty());
}

#[test]
fn a_runner_id_a_finished_hub_entry_has_is_not_taken_and_is_reported() {
    let now = Utc::now();
    let mut hub = QueueState::default();
    let old = hub.enqueue(push("old", "o1"), now).id().clone();
    hub.claim_next(now);
    hub.finish(&old, RunOutcome::Failed("x".into()), now);
    let mut runner = QueueState::default();
    runner.enqueue(push("new", "n1"), now);
    let imported = hub.mirror(runner.entries.clone(), OWNER, now);
    let new = by_branch(&hub, "new")[0].id.clone();
    assert_eq!(new.as_str(), "q2", "a new id of the hub's");
    assert_eq!(imported.kept_ids, [(new, EntryId::new("q1"))]);
    assert_eq!(by_branch(&hub, "old")[0].id, old, "history never changes");
}

#[test]
fn a_branch_waiting_twice_keeps_only_its_newest_push() {
    let now = Utc::now();
    let mut hub = QueueState::default();
    hub.enqueue(push("dup", "h1"), now);
    // As an older mirror left it: a second waiting entry of the branch.
    let mut copy = hub.entries[0].clone();
    copy.id = EntryId::from_seq(2);
    copy.head = "h2".to_string();
    copy.updated_at = Some(now + Duration::seconds(5));
    hub.entries.push(copy);
    hub.next_seq = 3;

    let imported = hub.mirror(Vec::new(), OWNER, now + Duration::minutes(1));

    assert!(imported.finished.is_empty(), "no notice for a retired copy");
    let old = &hub.entries[0];
    assert_eq!(old.status, MergeStatus::Failed);
    assert_eq!(old.superseded_by.as_ref().map(EntryId::as_str), Some("q2"));
    assert!(!old.is_open_failure(), "superseded, nothing to fix");
    assert_eq!(hub.entries[1].status, MergeStatus::Queued);
}

#[test]
fn a_push_while_the_runner_tests_its_branch_is_one_new_entry() {
    let now = Utc::now();
    let (mut hub, mut runner) = (QueueState::default(), QueueState::default());
    hub.enqueue(push("a", "a1"), now);
    runner.enqueue(push("a", "a1"), now);
    runner.claim_next(now);
    hub.mirror(runner.entries.clone(), OWNER, now);
    // The agent pushes again while `a1` is under test, on both sides.
    let later = now + Duration::minutes(1);
    assert!(matches!(
        hub.enqueue(push("a", "a2"), later),
        crate::Enqueued::Added(_)
    ));
    runner.enqueue(push("a", "a2"), later);
    hub.mirror(runner.entries.clone(), OWNER, later);
    let entries = by_branch(&hub, "a");
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].status, MergeStatus::Running);
    assert_eq!(entries[1].status, MergeStatus::Queued);
    // A further push updates the waiting one.
    assert!(matches!(
        hub.enqueue(push("a", "a3"), later),
        crate::Enqueued::Updated(_)
    ));
}

#[test]
fn a_newer_push_on_the_hub_is_kept_for_the_runner_to_get() {
    let now = Utc::now();
    let (mut hub, mut runner) = (QueueState::default(), QueueState::default());
    runner.enqueue(push("a", "a1"), now);
    hub.enqueue(push("a", "a1"), now);
    hub.enqueue(push("a", "a2"), now + Duration::seconds(30));
    hub.mirror(runner.entries.clone(), OWNER, now + Duration::minutes(1));
    let entries = by_branch(&hub, "a");
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].head, "a2");
}

#[test]
fn a_run_the_runner_dropped_waits_again_and_files_survive() {
    let now = Utc::now();
    let (mut hub, mut runner) = (QueueState::default(), QueueState::default());
    let id = hub.enqueue(push("a", "a1"), now).id().clone();
    hub.record_files(&id, "a1", vec!["src/a.rs".to_string()]);
    runner.enqueue(push("a", "a1"), now);
    runner.claim_next(now);
    hub.mirror(runner.entries.clone(), OWNER, now);
    assert_eq!(hub.entries[0].files, ["src/a.rs"], "kept from the hub");

    // A runner on a new machine: an empty queue.
    hub.mirror(Vec::new(), OWNER, now);
    let entry = &hub.entries[0];
    assert_eq!(entry.status, MergeStatus::Queued);
    assert_eq!((entry.tested_by.as_deref(), entry.attempts), (None, 0));
}

#[test]
fn the_hubs_commits_and_linked_todos_survive_a_runner_that_has_none() {
    let now = Utc::now();
    let (mut hub, mut runner) = (QueueState::default(), QueueState::default());
    let mut linked = push("a", "a1");
    linked.origin.agent = Some("ab".repeat(32));
    linked.origin.todos = vec![crate::entry::LinkedTodo {
        list: "cd".repeat(32),
        id: "t1".into(),
        text: "Draw the card".into(),
    }];
    let id = hub.enqueue(linked.clone(), now).id().clone();
    let log = crate::commits::CommitLog::parse("abcdef12\u{1f}one", 1);
    hub.record_commits(&id, "a1", log.clone());
    let mut bare = linked;
    bare.origin.todos.clear();
    runner.enqueue(bare, now);
    runner.claim_next(now);
    hub.mirror(runner.entries.clone(), OWNER, now);
    assert_eq!(hub.entries[0].commits, log, "kept from the hub");
    assert_eq!(hub.entries[0].origin.todos.len(), 1, "kept from the hub");
}

#[test]
fn the_hub_never_recovers_a_mirrored_run_and_takes_it_back_when_it_lands() {
    let now = Utc::now();
    let (mut hub, mut runner) = (QueueState::default(), QueueState::default());
    hub.enqueue(push("a", "a1"), now);
    runner.enqueue(push("a", "a1"), now);
    runner.claim_next(now);
    hub.mirror(runner.entries.clone(), OWNER, now);

    assert!(hub.recover(now, 0).is_empty(), "not the hub's run to fail");
    assert_eq!(hub.entries[0].status, MergeStatus::Running);

    // The hub lands now (fallback, or the runner stopped).
    let claimed = hub.claim_next(now).unwrap();
    assert_eq!(claimed.id.as_str(), "q1");
    assert_eq!((claimed.tested_by.as_deref(), claimed.attempts), (None, 1));
}

#[test]
fn a_finish_on_the_hub_is_never_undone() {
    let now = Utc::now();
    let (mut hub, mut runner) = (QueueState::default(), QueueState::default());
    let id = hub.enqueue(push("a", "a1"), now).id().clone();
    runner.enqueue(push("a", "a1"), now);
    hub.act(&crate::QueueAction::Cancel { id }, "user", now)
        .unwrap();
    hub.mirror(runner.entries.clone(), OWNER, now);
    assert_eq!(hub.entries.len(), 1);
    assert_eq!(hub.entries[0].status, MergeStatus::Failed);
}

#[test]
fn a_mirrored_run_on_the_target_is_finished_with_the_commit_that_landed_it() {
    let now = Utc::now();
    let (mut hub, mut runner) = (QueueState::default(), QueueState::default());
    let id = hub.enqueue(push("a", "a1"), now).id().clone();
    runner.enqueue(push("a", "a1"), now);
    runner.claim_next(now);
    hub.mirror(runner.entries.clone(), OWNER, now);
    let note = || "landed".to_string();

    assert!(
        hub.finish_landed_mirror(&id, "a0", "m1", note(), now)
            .is_none(),
        "another head"
    );
    let done = hub
        .finish_landed_mirror(&id, "a1", "m1", note(), now)
        .unwrap();

    assert_eq!(done.status, MergeStatus::Merged);
    assert_eq!(done.merged.as_deref(), Some("m1"));
    assert_eq!(done.tested_by.as_deref(), Some(OWNER), "it ran there");
    assert!(
        hub.finish_landed_mirror(&id, "a1", "m2", note(), now)
            .is_none(),
        "finished"
    );
    // The runner still reports it running: the finish stays.
    hub.mirror(runner.entries.clone(), OWNER, now);
    assert_eq!(hub.entries[0].status, MergeStatus::Merged);
    assert_eq!(hub.entries[0].merged.as_deref(), Some("m1"));
}

#[test]
fn the_hubs_own_run_is_never_finished_as_a_landed_mirror() {
    let now = Utc::now();
    let mut hub = QueueState::default();
    let id = hub.enqueue(push("a", "a1"), now).id().clone();
    hub.claim_next(now);
    let before = hub.entries.clone();
    assert!(hub
        .finish_landed_mirror(&id, "a1", "m1", String::new(), now)
        .is_none());
    assert_eq!(hub.entries, before);
}

#[test]
fn a_runner_failure_queued_again_there_follows_the_runner_until_it_lands() {
    let now = Utc::now();
    let (mut hub, mut runner) = (QueueState::default(), QueueState::default());
    for branch in ["a", "b"] {
        hub.enqueue(push(branch, &format!("{branch}1")), now);
        runner.enqueue(push(branch, &format!("{branch}1")), now);
    }
    let run = runner.claim_next(now).unwrap();
    let failure = Failure::new(FailureKind::Check, "tests failed");
    runner.finish(&run.id, RunOutcome::Failed(failure), now);
    hub.mirror(runner.entries.clone(), OWNER, now);
    assert_eq!(by_branch(&hub, "a")[0].status, MergeStatus::Failed);

    // Queued again on the runner, under the same id, at the end.
    let later = now + Duration::minutes(5);
    let requeue = crate::QueueAction::Requeue { id: run.id.clone() };
    runner.act(&requeue, "COO2", later).unwrap();
    hub.mirror(runner.entries.clone(), OWNER, later);
    assert_eq!(
        ids_by_branch(&hub),
        [("b", "q2"), ("a", "q1")],
        "at the end, as there"
    );
    let a = by_branch(&hub, "a")[0];
    assert_eq!(a.status, MergeStatus::Queued, "waits again");
    assert_eq!(a.failure, None);

    // It runs and lands there: the hub says landed, and announces it.
    let landed_at = later + Duration::minutes(10);
    // `b` waits ahead of it now: it runs first.
    let b = runner.claim_next(later).unwrap();
    assert_eq!(b.branch, "b");
    runner.finish(&b.id, merged("m0"), later);
    assert_eq!(runner.claim_next(later).unwrap().id, run.id);
    runner.finish(&run.id, merged("m1"), landed_at);
    let imported = hub.mirror(runner.entries.clone(), OWNER, landed_at);
    let a = by_branch(&hub, "a")[0];
    assert_eq!(a.status, MergeStatus::Merged);
    assert_eq!(a.merged.as_deref(), Some("m1"));
    let told = imported.finished.iter().any(|e| e.id == run.id);
    assert!(told, "its landing is told");
}

#[test]
fn a_failure_of_the_hubs_own_run_is_not_reopened_by_the_runner() {
    let now = Utc::now();
    let (mut hub, mut runner) = (QueueState::default(), QueueState::default());
    let id = hub.enqueue(push("a", "a1"), now).id().clone();
    runner.enqueue(push("a", "a1"), now);
    hub.claim_next(now).unwrap();
    hub.finish(&id, RunOutcome::Failed("tests failed".into()), now);
    runner.entries[0].updated_at = Some(now + Duration::minutes(1));
    hub.mirror(runner.entries.clone(), OWNER, now + Duration::minutes(1));
    assert_eq!(
        hub.entries[0].status,
        MergeStatus::Failed,
        "its own result stays"
    );
}

#[test]
fn a_mirrored_entry_says_where_the_runners_tree_has_it() {
    use crate::tree::{PlaceAt, TreePlace};
    let now = Utc::now();
    let (mut hub, mut runner) = hub_and_runner(now);
    let claimed = runner.claim_batch(3, now);
    let a = claimed.iter().find(|e| e.branch == "a").unwrap().id.clone();
    let checking = TreePlace::on(1, PlaceAt::Checking);
    assert!(runner.set_place(&a, Some(checking)));
    hub.mirror(runner.entries.clone(), OWNER, now);
    assert_eq!(by_branch(&hub, "a")[0].place, Some(checking));

    // Its leaf passed it: it waits for the root, on the hub too.
    let later = now + Duration::minutes(1);
    let passed = TreePlace::on(1, PlaceAt::Passed);
    runner.release(std::slice::from_ref(&a), "waits for the root", later);
    runner.set_place(&a, Some(passed));
    hub.mirror(runner.entries.clone(), OWNER, later);
    let waiting = by_branch(&hub, "a")[0];
    assert_eq!(waiting.status, MergeStatus::Queued);
    assert_eq!(waiting.place, Some(passed));
}

#[test]
fn a_run_the_runner_lost_has_no_place() {
    use crate::tree::{PlaceAt, TreePlace};
    let now = Utc::now();
    let (mut hub, mut runner) = hub_and_runner(now);
    let claimed = runner.claim_batch(3, now);
    let a = claimed.iter().find(|e| e.branch == "a").unwrap().id.clone();
    runner.set_place(&a, Some(TreePlace::on(0, PlaceAt::Root)));
    hub.mirror(runner.entries.clone(), OWNER, now);
    assert!(by_branch(&hub, "a")[0].place.is_some());

    // The runner no longer reports it at all.
    let rest: Vec<MergeEntry> = (runner.entries.iter())
        .filter(|entry| entry.branch != "a")
        .cloned()
        .collect();
    hub.mirror(rest, OWNER, now + Duration::minutes(1));
    let lost = by_branch(&hub, "a")[0];
    assert_eq!(lost.status, MergeStatus::Queued);
    assert_eq!(lost.place, None);
}

#[test]
fn a_late_runner_handback_cannot_overwrite_a_run_already_started_locally() {
    let now = Utc::now();
    let (mut hub, runner) = hub_and_runner(now);
    let running = hub.claim_next(now).unwrap();
    hub.mirror(runner.entries.clone(), OWNER, now + Duration::seconds(1));
    let ours = by_branch(&hub, "a")[0];
    assert_eq!(ours.id, running.id);
    assert_eq!(ours.status, MergeStatus::Running);
    assert!(ours.tested_by.is_none());
}
