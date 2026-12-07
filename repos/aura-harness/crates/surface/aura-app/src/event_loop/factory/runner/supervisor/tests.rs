use super::*;

fn at(minute: i64) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339("2026-12-04T01:00:00Z")
        .unwrap()
        .with_timezone(&Utc)
        + Duration::minutes(minute)
}

fn entry(id: &str, status: MergeStatus, enqueued: i64) -> MergeEntry {
    let mut entry: MergeEntry = serde_json::from_value(serde_json::json!({
        "id": id, "branch": format!("b-{id}"), "head": "h", "origin": {},
        "status": "queued", "enqueued_at": at(enqueued),
    }))
    .unwrap();
    entry.status = status;
    entry
}

/// q844 landed at minute 28, six entries queued before it wait.
fn tonight() -> Vec<MergeEntry> {
    let mut landed = entry("q844", MergeStatus::Merged, 0);
    landed.started_at = Some(at(20));
    landed.finished_at = Some(at(28));
    let mut entries = vec![landed];
    for (n, enqueued) in [(857, -44), (858, -25), (859, -13), (862, 3)] {
        entries.push(entry(&format!("q{n}"), MergeStatus::Queued, enqueued));
    }
    entries
}

fn runner_lease(ran_out: i64) -> LeaseSeen {
    LeaseSeen::Expired {
        owner: "runner:aura-queue-8ca31cee".to_string(),
        at: at(ran_out),
    }
}

fn facts(entries: &[MergeEntry], now: DateTime<Utc>) -> Facts {
    Facts {
        reach: Reach::Answers,
        ..Facts::of(entries, now)
    }
}

/// The ladder as the app saves it and reads it after a restart.
fn restarted(ladder: &Ladder) -> Ladder {
    serde_json::from_str(&serde_json::to_string(ladder).unwrap()).unwrap()
}

#[test]
fn work_waits_since_the_latest_move_or_the_oldest_wait_after_it() {
    let found = Facts::of(&tonight(), at(40));
    assert_eq!(found.moved, Some(at(28)));
    assert_eq!(found.waiting_since, Some(at(28)), "after q844 landed");
    assert!(found.queued && !found.running);

    let idle = Facts::of(&[entry("q1", MergeStatus::Queued, 50)], at(52));
    assert_eq!(
        idle.waiting_since,
        Some(at(50)),
        "queued after the last move"
    );
}

#[test]
fn a_runner_whose_lease_ran_out_is_recycled_twice_then_the_hub_lands_across_restarts() {
    let entries = tonight();
    let mut ladder = Ladder::default();
    let dead = |now| Facts {
        lease: Some(runner_lease(38)),
        ..facts(&entries, now)
    };

    let first = decide(&dead(at(41)), &mut ladder);
    assert!(
        matches!(&first, Action::Recycle { attempt: 1, why } if why.contains("lease ran out at 01:38")),
        "{first:?}"
    );
    let mut ladder = restarted(&ladder);
    assert_eq!(
        decide(&dead(at(43)), &mut ladder),
        Action::Wait,
        "given time"
    );
    let second = decide(&dead(at(46)), &mut ladder);
    assert!(
        matches!(second, Action::Recycle { attempt: 2, .. }),
        "{second:?}"
    );
    let mut ladder = restarted(&ladder);
    let back = decide(&dead(at(51)), &mut ladder);
    assert!(
        matches!(&back, Action::HandBack { why } if why.contains("lease")),
        "{back:?}"
    );
    assert!(ladder.handed_back(at(52)));
    assert!(restarted(&ladder).handed_back(at(52)), "a restart keeps it");
    assert!(
        !ladder.handed_back(at(51 + 61)),
        "tried again after an hour"
    );
}

#[test]
fn a_hub_lease_that_ran_out_is_no_runner_trouble() {
    let entries = tonight();
    let found = Facts {
        lease: Some(LeaseSeen::Expired {
            owner: "hub:1a2b3c4d".to_string(),
            at: at(20),
        }),
        ..facts(&entries, at(30))
    };
    assert_eq!(trouble(&found, &Ladder::default()), None);
}

#[test]
fn a_runner_that_starts_nothing_is_recycled_and_a_start_starts_the_ladder_over() {
    let mut entries = tonight();
    let mut ladder = Ladder::default();
    assert_eq!(decide(&facts(&entries, at(31)), &mut ladder), Action::Wait);
    let stuck = decide(&facts(&entries, at(33)), &mut ladder);
    assert!(
        matches!(&stuck, Action::Recycle { attempt: 1, why } if why.contains("started nothing for 5 min")),
        "{stuck:?}"
    );

    entries[1].status = MergeStatus::Running;
    entries[1].started_at = Some(at(35));
    assert_eq!(decide(&facts(&entries, at(36)), &mut ladder), Action::Wait);
    assert_eq!((ladder.recycles, ladder.recycled_at), (0, None), "over");
}

#[test]
fn entries_finished_without_running_are_no_move() {
    let mut entries = tonight();
    let mut cancelled = entry("q865", MergeStatus::Failed, 10);
    cancelled.finished_at = Some(at(32));
    entries.push(cancelled);
    assert_eq!(Facts::of(&entries, at(40)).moved, Some(at(28)));
}

#[test]
fn a_runner_that_does_not_answer_is_recycled_after_three_minutes() {
    let entries = tonight();
    let mut ladder = Ladder::default();
    let silent = |now| Facts {
        reach: Reach::Silent,
        ..Facts::of(&entries, now)
    };
    assert_eq!(decide(&silent(at(29)), &mut ladder), Action::Wait);
    let mut ladder = restarted(&ladder);
    let gone = decide(&silent(at(32)), &mut ladder);
    assert!(
        matches!(&gone, Action::Recycle { why, .. } if why.contains("hasn't answered for 3 min")),
        "{gone:?}"
    );
}

fn live_lease(owner: &str, until: i64) -> LeaseSeen {
    LeaseSeen::Live {
        owner: owner.to_string(),
        until: at(until),
    }
}

#[test]
fn a_runner_the_hub_cannot_reach_but_that_renews_its_lease_is_not_recycled() {
    let entries = tonight();
    let mut ladder = Ladder::default();
    let away = |now, lease| Facts {
        reach: Reach::Silent,
        lease: Some(lease),
        ..Facts::of(&entries, now)
    };
    let renewing = live_lease("runner:aura-queue-8ca31cee", 55);
    assert_eq!(
        decide(&away(at(29), renewing.clone()), &mut ladder),
        Action::Wait
    );
    assert_eq!(
        decide(&away(at(45), renewing), &mut ladder),
        Action::Wait,
        "it lands: the hub links it again instead"
    );
    let ours = live_lease("hub:1234abcd", 60);
    let gone = decide(&away(at(46), ours), &mut ladder);
    assert!(
        matches!(&gone, Action::Recycle { why, .. } if why.contains("hasn't answered for 17 min")),
        "a lease that isn't a runner's says nothing of it: {gone:?}"
    );
}

#[test]
fn a_hand_back_the_runner_never_heard_of_returns_the_queue_to_it() {
    let ttl = Duration::minutes(10);
    let handed_back = Some(at(0));
    let runner = |until| live_lease("runner:aura-queue-8ca31cee", until);
    assert!(
        !runner_kept_lease(&runner(8), handed_back, ttl),
        "the lease it held at the hand-back, not renewed since"
    );
    assert!(
        runner_kept_lease(&runner(14), handed_back, ttl),
        "renewed after the hand-back: it never stopped landing"
    );
    assert!(runner_kept_lease(&runner(1), None, ttl));
    assert!(!runner_kept_lease(
        &live_lease("hub:1234abcd", 30),
        handed_back,
        ttl
    ));
    assert!(!runner_kept_lease(&runner_lease(20), handed_back, ttl));
    assert!(!runner_kept_lease(&LeaseSeen::None, handed_back, ttl));
}

#[test]
fn a_run_that_never_moves_is_trouble_only_past_the_runners_own_limit() {
    let mut entries = tonight();
    entries[1].status = MergeStatus::Running;
    entries[1].started_at = Some(at(30));
    let ladder = Ladder::default();
    assert_eq!(trouble(&facts(&entries, at(30 + 120)), &ladder), None);
    let stalled = trouble(&facts(&entries, at(30 + 196)), &ladder);
    assert!(stalled.is_some_and(|why| why.contains("hasn't moved")));
}

#[test]
fn a_hold_or_an_idle_queue_is_never_trouble() {
    let entries = tonight();
    let held = Facts {
        held: true,
        lease: Some(runner_lease(0)),
        ..facts(&entries, at(90))
    };
    assert_eq!(trouble(&held, &Ladder::default()), None);
    let idle = Facts {
        lease: Some(runner_lease(0)),
        ..facts(&entries[..1], at(90))
    };
    assert_eq!(trouble(&idle, &Ladder::default()), None);
}

#[test]
fn an_idle_runner_on_another_build_is_upgraded_now_and_then_a_busy_one_drained_first() {
    let entries = tonight();
    let mut ladder = Ladder::default();
    let outdated = |entries: &[MergeEntry], now| Facts {
        outdated: Some("b2".to_string()),
        ..facts(entries, now)
    };
    assert_eq!(
        decide(&outdated(&entries, at(29)), &mut ladder),
        Action::Drain,
        "busy: drained first"
    );
    assert_eq!(
        decide(&outdated(&entries[..1], at(29)), &mut ladder),
        Action::Upgrade
    );
    assert_eq!(
        decide(&outdated(&entries[..1], at(90)), &mut ladder),
        Action::Wait
    );
    assert_eq!(
        decide(&outdated(&entries[..1], at(29 + 6 * 60)), &mut ladder),
        Action::Upgrade
    );
}

#[test]
fn a_busy_runner_on_another_build_is_upgraded_once_drained_unless_it_refuses() {
    let entries = tonight();
    let busy = |drained, drain_refused| Facts {
        outdated: Some("b2".to_string()),
        drained,
        drain_refused,
        ..facts(&entries, at(29))
    };
    let mut ladder = Ladder::default();
    assert_eq!(decide(&busy(false, false), &mut ladder), Action::Drain);
    assert_eq!(
        decide(&busy(false, true), &mut ladder),
        Action::Wait,
        "an old build"
    );
    assert_eq!(decide(&busy(true, false), &mut ladder), Action::Upgrade);
    assert_eq!(
        decide(&busy(false, false), &mut ladder),
        Action::Wait,
        "b2 again only after {UPGRADE_EVERY}"
    );
    let current = Facts {
        outdated: None,
        ..busy(false, false)
    };
    assert_eq!(decide(&current, &mut Ladder::default()), Action::Wait);
}

/// Tonight: upgraded at 03:38, then the hub restarted on newer builds
/// at 04:07, 06:27 and 07:05, each found the runner outdated and none
/// upgraded it, since six hours hadn't passed.
#[test]
fn a_newer_hub_build_upgrades_the_runner_at_once_after_an_upgrade() {
    let entries = tonight();
    let on = |build: &str, entries: &[MergeEntry], now| Facts {
        outdated: Some(build.to_string()),
        ..facts(entries, now)
    };
    let mut ladder = Ladder::default();
    assert_eq!(
        decide(&on("b2", &entries[..1], at(0)), &mut ladder),
        Action::Upgrade
    );
    assert_eq!(
        decide(&on("b3", &entries, at(30)), &mut ladder),
        Action::Drain,
        "a new build: drained between entries"
    );
    assert_eq!(
        decide(&on("b3", &entries[..1], at(31)), &mut ladder),
        Action::Upgrade
    );
    assert_eq!(ladder.upgraded_to.as_deref(), Some("b3"));
    let saved: Ladder = serde_json::from_value(serde_json::json!({
        "upgraded_at": at(0),
    }))
    .unwrap();
    assert_eq!(
        decide(&on("b2", &entries[..1], at(1)), &mut saved.clone()),
        Action::Upgrade,
        "a ladder saved before the build was kept"
    );
}
