use super::*;

#[test]
fn a_landing_the_runner_reports_overrides_a_cancel_the_hub_made_alone() {
    let now = Utc::now();
    let (mut hub, mut runner) = (QueueState::default(), QueueState::default());
    let id = hub.enqueue(push("a", "a1"), now).id().clone();
    runner.enqueue(push("a", "a1"), now);
    // The runner's machine slept; the hub alone cancelled the entry.
    let cancel = crate::QueueAction::Cancel { id: id.clone() };
    hub.act(&cancel, "COO2", now).unwrap();
    let woke = now + Duration::minutes(30);
    let run = runner.claim_next(woke).unwrap();
    runner.finish(&run.id, merged("m1"), woke);

    let imported = hub.mirror(runner.entries.clone(), OWNER, woke);

    let a = by_branch(&hub, "a")[0];
    assert_eq!((&a.id, a.status), (&id, MergeStatus::Merged));
    assert_eq!(a.merged.as_deref(), Some("m1"));
    assert_eq!(a.failure, None, "no longer cancelled");
    assert_eq!(a.tested_by.as_deref(), Some(OWNER), "landed there");
    let told: Vec<(&str, MergeStatus)> = (imported.finished.iter())
        .map(|entry| (entry.branch.as_str(), entry.status))
        .collect();
    assert_eq!(told, [("a", MergeStatus::Merged)], "announced as merged");
    assert_eq!(
        hub.mirror(runner.entries.clone(), OWNER, woke).changed,
        0,
        "no news, no change"
    );
}

#[test]
fn a_landing_the_runner_reports_overrides_a_failed_run_of_the_hubs_own() {
    let now = Utc::now();
    let (mut hub, mut runner) = (QueueState::default(), QueueState::default());
    let id = hub.enqueue(push("a", "a1"), now).id().clone();
    runner.enqueue(push("a", "a1"), now);
    hub.claim_next(now).unwrap();
    hub.finish(&id, RunOutcome::Failed("tests failed".into()), now);
    let later = now + Duration::minutes(5);
    let run = runner.claim_next(later).unwrap();
    runner.finish(&run.id, merged("m1"), later);

    let imported = hub.mirror(runner.entries.clone(), OWNER, later);

    assert_eq!(hub.entries[0].status, MergeStatus::Merged, "it is on main");
    assert_eq!(imported.finished.len(), 1);
}

#[test]
fn a_landing_of_another_push_of_the_branch_leaves_the_hubs_failure() {
    let now = Utc::now();
    let (mut hub, mut runner) = (QueueState::default(), QueueState::default());
    let id = hub.enqueue(push("a", "a1"), now).id().clone();
    hub.act(&crate::QueueAction::Cancel { id }, "COO2", now)
        .unwrap();
    // The runner's entry of that id is a later push of the branch.
    runner.enqueue(push("a", "a2"), now);
    let run = runner.claim_next(now).unwrap();
    runner.finish(&run.id, merged("m1"), now);

    hub.mirror(runner.entries.clone(), OWNER, now);

    let a1 = hub.entries.iter().find(|entry| entry.head == "a1").unwrap();
    assert_eq!(a1.status, MergeStatus::Failed, "a1 isn't on main");
}
