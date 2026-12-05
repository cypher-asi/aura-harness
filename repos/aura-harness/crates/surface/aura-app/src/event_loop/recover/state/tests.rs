use super::*;

const MIN: u64 = 60_000;

fn agent(n: u8) -> AgentId {
    AgentId::new([n; 32])
}

#[test]
fn a_sign_in_pause_waits_until_cleared_then_resumes_every_agent() {
    let recovery = Recovery::default();
    recovery.pause_for_sign_in(agent(1), "401 revoked", 0);
    recovery.pause_for_sign_in(agent(2), "401 revoked", 0);
    assert!(recovery.take_due(10 * MIN).is_empty(), "not cleared yet");
    assert_eq!(
        recovery.sign_in_wait(agent(1)).as_deref(),
        Some("401 revoked")
    );

    recovery.worked(agent(3));
    let mut resumed: Vec<AgentId> = recovery
        .take_due(10 * MIN)
        .into_iter()
        .map(|(a, _)| a)
        .collect();
    resumed.sort_by_key(|a| a.to_hex());
    assert_eq!(resumed, [agent(1), agent(2)]);
    assert!(!recovery.is_held(agent(1)));
}

#[test]
fn a_pause_straight_after_a_resume_waits_a_growing_cooldown() {
    let recovery = Recovery::default();
    let a = agent(1);
    recovery.pause_for_sign_in(a, "401", 0);
    recovery.signed_in();
    assert_eq!(
        recovery.take_due(0).len(),
        1,
        "the first pause has no cooldown"
    );

    // Refused again at once: 2 minutes.
    recovery.pause_for_sign_in(a, "401", MIN);
    recovery.signed_in();
    assert!(recovery.take_due(2 * MIN).is_empty());
    assert_eq!(recovery.take_due(3 * MIN).len(), 1);

    // And again: 4 minutes, then up to 30.
    recovery.pause_for_sign_in(a, "401", 10 * MIN);
    recovery.signed_in();
    assert!(recovery.take_due(13 * MIN).is_empty());
    assert_eq!(recovery.take_due(14 * MIN).len(), 1);
    for _ in 0..10 {
        recovery.pause_for_sign_in(a, "401", 0);
        recovery.signed_in();
        recovery.take_due(u64::MAX);
    }
    recovery.pause_for_sign_in(a, "401", 0);
    let Some(Hold::SignIn { cooldown, .. }) = recovery.release(a) else {
        panic!("held for sign-in");
    };
    assert_eq!(cooldown, 30 * MIN, "capped");

    // Its own model call worked: the next pause starts afresh.
    recovery.worked(a);
    recovery.pause_for_sign_in(a, "401", 0);
    let Some(Hold::SignIn { cooldown, .. }) = recovery.release(a) else {
        panic!("held for sign-in");
    };
    assert_eq!(cooldown, 0);
}

#[test]
fn turn_retries_back_off_slow_down_and_stop_at_the_cap() {
    let recovery = Recovery::default();
    let a = agent(1);
    let mut waits = Vec::new();
    for _ in 0..MAX_TURN_RETRIES + SLOW_RETRIES {
        let (_, wait) = recovery.hold_turn(a, "408", 0).expect("under the cap");
        waits.push(wait);
        assert!(recovery.take_due(wait - 1).is_empty(), "not due yet");
        assert_eq!(recovery.take_due(wait).len(), 1);
    }
    assert_eq!(waits[..3], [MIN, 2 * MIN, 4 * MIN]);
    assert!(waits[3..].iter().all(|wait| *wait == SLOW_RETRY_MS));
    assert_eq!(
        recovery.hold_turn(a, "408", 0),
        None,
        "past the slow ones it fails"
    );
    assert!(!recovery.is_held(a));
    assert_eq!(
        recovery.hold_turn(a, "408", 0),
        None,
        "and the next, until one works"
    );
    // A turn that worked starts the count over.
    recovery.worked(a);
    assert_eq!(recovery.hold_turn(a, "408", 0).map(|(n, _)| n), Some(1));
}

#[test]
fn start_retries_wait_for_a_fix_when_the_project_failed() {
    let recovery = Recovery::default();
    let (machine, project) = (agent(1), agent(2));
    assert_eq!(
        recovery.hold_start(machine, "killed", false, 0),
        Some((1, MIN))
    );
    assert_eq!(
        recovery.hold_start(project, "does not build", true, 0),
        Some((1, BLOCKED_RETRY_MS))
    );
    for _ in 1..MAX_START_RETRIES {
        recovery.hold_start(machine, "killed", false, 0).unwrap();
    }
    assert_eq!(
        recovery.hold_start(machine, "killed", false, 0),
        Some((MAX_START_RETRIES + 1, SLOW_RETRY_MS)),
        "past the quick ones, slow ones"
    );
    for _ in 1..SLOW_RETRIES {
        recovery.hold_start(machine, "killed", false, 0).unwrap();
    }
    assert_eq!(recovery.hold_start(machine, "killed", false, 0), None);
    for _ in 1..MAX_BLOCKED_START_RETRIES + SLOW_RETRIES {
        recovery
            .hold_start(project, "does not build", true, 0)
            .unwrap();
    }
    assert_eq!(
        recovery.hold_start(project, "does not build", true, 0),
        None
    );
    recovery.started(machine);
    assert_eq!(
        recovery
            .hold_start(machine, "killed", false, 0)
            .map(|(n, _)| n),
        Some(1)
    );
}

#[test]
fn a_start_the_cloud_binary_failed_waits_for_it_to_change_without_a_cap() {
    let recovery = Recovery::default();
    let (a, b) = (agent(1), agent(2));
    recovery.hold_for_cloud_binary(a, "node protocol 1, needs 2");
    recovery.hold_for_cloud_binary(b, "node protocol 1, needs 2");
    assert!(recovery.waits_for_cloud_binary());
    assert!(recovery.cloud_binary_wait(a));
    assert!(recovery.take_due(u64::MAX).is_empty(), "no wait lets it go");

    recovery.cloud_binary_changed();
    let mut started: Vec<AgentId> = recovery.take_due(0).into_iter().map(|(a, _)| a).collect();
    started.sort_by_key(|a| a.to_hex());
    assert_eq!(started, [a, b]);
    assert!(!recovery.waits_for_cloud_binary());

    // However often it fails so, its start retries stay as they were.
    for _ in 0..2 * MAX_BLOCKED_START_RETRIES {
        recovery.hold_for_cloud_binary(a, "still too old");
    }
    assert!(recovery.cloud_binary_wait(a));
    assert_eq!(recovery.hold_start(a, "killed", false, 0), Some((1, MIN)));
    assert!(!recovery.cloud_binary_wait(a), "held for the retry instead");
}

#[test]
fn a_plan_hold_naming_its_reset_waits_for_it_whoever_else_works() {
    let recovery = Recovery::default();
    let spent = "node n1 turn failed: Claude plan limit reached; it resets in 1d 3h.";
    recovery.pause_for_plan(agent(1), spent, 0);
    recovery.pause_for_plan(agent(2), "Insufficient credits: 402", 0);
    recovery.worked(agent(3));
    let resumed: Vec<AgentId> = (recovery.take_due(MIN).into_iter())
        .map(|(a, _)| a)
        .collect();
    assert_eq!(resumed, [agent(2)], "only the hold naming no reset");

    let reset = 28 * 60 * MIN;
    assert!(recovery.take_due(reset - 1).is_empty(), "rounded up");
    assert!(matches!(
        recovery.take_due(reset).as_slice(),
        [(a, Hold::PlanLimit { cleared: false, .. })] if *a == agent(1)
    ));
}

#[test]
fn pauses_nothing_clears_are_probed_one_at_a_time() {
    let recovery = Recovery::default();
    recovery.pause_for_sign_in(agent(1), "401", 0);
    recovery.pause_for_sign_in(agent(2), "401", MIN);
    recovery.pause_for_plan(agent(3), "Insufficient credits: 402", 0);
    recovery.pause_for_plan(agent(4), "plan limit; it resets in 2d", 0);
    assert!(recovery.take_due(SIGN_IN_PROBE_MS - 1).is_empty());
    let first = recovery.take_due(SIGN_IN_PROBE_MS + MIN);
    assert!(
        matches!(first.as_slice(), [(a, hold)] if *a == agent(1) && hold.is_probe()),
        "the longest due first, alone: {first:?}"
    );
    assert_eq!(recovery.take_due(SIGN_IN_PROBE_MS + MIN)[0].0, agent(2));
    let plan = recovery.take_due(PLAN_PROBE_MS);
    assert!(matches!(plan.as_slice(), [(a, _)] if *a == agent(3)));
    assert!(
        recovery.take_due(PLAN_PROBE_MS * 10).is_empty(),
        "a hold naming its reset is never probed"
    );
}

#[test]
fn a_probe_refused_again_waits_its_doubled_cooldown_at_least() {
    let recovery = Recovery::default();
    let a = agent(1);
    for _ in 0..8 {
        recovery.pause_for_sign_in(a, "401", 0);
        recovery.take_due(u64::MAX);
    }
    recovery.pause_for_sign_in(a, "401", 0);
    assert!(
        recovery.take_due(29 * MIN).is_empty(),
        "the 30 minute cooldown"
    );
    assert_eq!(recovery.take_due(30 * MIN).len(), 1);
}

#[test]
fn a_sign_in_ends_every_plan_hold() {
    let recovery = Recovery::default();
    recovery.pause_for_plan(agent(1), "plan limit; it resets in 2h 14m", 0);
    recovery.signed_in();
    assert!(matches!(
        recovery.take_due(0).as_slice(),
        [(_, Hold::PlanLimit { cleared: true, .. })]
    ));
}

#[test]
fn a_reset_is_read_from_the_limits_words_rounded_up() {
    assert_eq!(reset_in("it resets in 1d 3h."), Some(28 * 60 * MIN));
    assert_eq!(reset_in("(it resets in 2h 14m); go"), Some(135 * MIN));
    assert_eq!(reset_in("it resets in 45m"), Some(46 * MIN));
    assert_eq!(reset_in("it resets in 30s"), Some(31_000));
    assert_eq!(reset_in("it resets in 1d 0h and on"), Some(25 * 60 * MIN));
    assert_eq!(reset_in("Insufficient credits: 402"), None);
    assert_eq!(reset_in("it resets in a while"), None);
}

#[test]
fn while_a_canary_is_tried_only_its_call_working_lets_the_others_go() {
    let recovery = Recovery::default();
    for n in 1..=3u8 {
        recovery.pause_for_sign_in(agent(n), "401 revoked", u64::from(n) * 1_000);
    }
    let (canary, _, others) = recovery.start_canary(MIN).expect("a canary");
    assert_eq!((canary, others), (agent(1), 2));
    assert_eq!(recovery.canary(MIN), Some(canary));

    recovery.worked_at(agent(9), 2 * MIN);
    assert!(
        recovery.take_due(2 * MIN).is_empty(),
        "another's call (a local turn's) says nothing of the machines' token"
    );
    recovery.worked_at(canary, 2 * MIN);
    assert_eq!(recovery.take_due(2 * MIN).len(), 2, "the canary's does");
    assert_eq!(recovery.canary(2 * MIN), None);
}

#[test]
fn a_canary_that_never_reports_back_stops_holding_the_others() {
    let recovery = Recovery::default();
    recovery.pause_for_sign_in(agent(1), "401", 0);
    recovery.pause_for_sign_in(agent(2), "401", 0);
    recovery.start_canary(0).expect("a canary");
    recovery.worked_at(agent(3), 10 * MIN);
    assert_eq!(recovery.take_due(10 * MIN).len(), 1, "past its window");
}

#[test]
fn a_sign_in_fix_lets_the_longest_waiting_go_first() {
    let recovery = Recovery::default();
    recovery.pause_for_sign_in(agent(2), "401", 5 * MIN);
    recovery.pause_for_sign_in(agent(1), "401", 3 * MIN);
    recovery.pause_for_sign_in(agent(3), "401", 4 * MIN);
    recovery.pause_for_plan(agent(4), "Claude plan limit reached", 0);
    assert_eq!(recovery.sign_in_waits(), 3);

    let (canary, hold, others) = recovery.start_canary(6 * MIN).expect("a canary");
    assert_eq!(canary, agent(1));
    assert!(matches!(hold, Hold::SignIn { .. }));
    assert_eq!(others, 2);
    assert!(!recovery.is_held(canary));
    assert!(
        recovery.take_due(7 * MIN).is_empty(),
        "the others wait on it"
    );

    let empty = Recovery::default();
    assert_eq!(empty.start_canary(0), None);
}

#[test]
fn a_linked_plan_clears_plan_holds_and_leaves_sign_ins_to_the_fix() {
    let recovery = Recovery::default();
    recovery.pause_for_sign_in(agent(1), "401", 0);
    recovery.pause_for_plan(agent(2), "Claude plan limit reached", 0);
    recovery.linked_plans();
    let due = recovery.take_due(MIN);
    assert_eq!(due.len(), 1);
    assert_eq!(due[0].0, agent(2));
}

#[test]
fn due_holds_go_in_waves_longest_due_first() {
    let recovery = Recovery::paced();
    assert_eq!(recovery.wave(), RELEASE_WAVE);
    for n in 1..=5u8 {
        recovery.hold_turn(agent(n), "408", u64::from(6 - n) * 1_000);
    }
    let (first, more) = recovery.take_wave(10 * MIN, recovery.wave());
    let first: Vec<AgentId> = first.into_iter().map(|(a, _)| a).collect();
    assert_eq!(first, [agent(5), agent(4), agent(3)]);
    assert!(more);
    let (rest, more) = recovery.take_wave(10 * MIN, recovery.wave());
    assert_eq!(rest.len(), 2);
    assert!(!more);

    assert_eq!(
        Recovery::default().wave(),
        usize::MAX,
        "tests let every one go"
    );
}

#[tokio::test(start_paused = true)]
async fn the_next_wave_comes_due_after_its_gap() {
    let recovery = Recovery::paced();
    assert!(!recovery.take_wave_due());
    recovery.wave_after(RELEASE_GAP);
    assert!(!recovery.take_wave_due(), "not yet");
    tokio::time::timeout(RELEASE_GAP * 2, recovery.wave_due())
        .await
        .expect("due after its gap");
    assert!(recovery.take_wave_due());
    assert!(!recovery.take_wave_due(), "taken once");
}
