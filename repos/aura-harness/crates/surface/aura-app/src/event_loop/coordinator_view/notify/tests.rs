use super::{started_line, Notes};
use aura_core_types::AgentId;
use aura_exec_merge_queue::{MergeRequest, Origin, PrRef, QueueState, QueuedPush};
use chrono::{DateTime, TimeZone, Utc};
use std::path::Path;

fn at(seconds: i64) -> DateTime<Utc> {
    Utc.timestamp_opt(1_700_000_000 + seconds, 0)
        .single()
        .unwrap_or_default()
}

/// A queue with RUS271's branch queued at `at(0)`.
fn queued() -> QueueState {
    let mut state = QueueState::default();
    let request = MergeRequest {
        push: QueuedPush {
            branch: "aura/live-queue-tab-rus271".to_string(),
            head: "c192cbfc".to_string(),
            remote: Some("origin".to_string()),
        },
        origin: Origin {
            agent_name: Some("RUS271".to_string()),
            ..Origin::default()
        },
    };
    state.enqueue(request, at(0));
    state.entries[0].pr = Some(PrRef {
        number: 424,
        url: "https://github.com/o/r/pull/424".to_string(),
    });
    state
}

#[test]
fn a_run_starting_says_who_where_and_how_long_it_waited() {
    let mut state = queued();
    assert_eq!(started_line(&state.entries[0]), None, "not yet under test");
    state.claim_next(at(15 * 3600 + 25 * 60));
    state.entries[0].tested_by = Some("runner:aura-queue-8ca3".to_string());
    let (key, line) = started_line(&state.entries[0]).unwrap_or_default();
    assert_eq!(key, "started 1");
    assert_eq!(
        line,
        "q1 started testing: #424 RUS271 aura/live-queue-tab-rus271 on aura-queue-8ca3 \
         (waited 15 h 25 min)"
    );
}

#[test]
fn each_attempt_starting_reaches_each_coordinator_once_and_not_on_the_first_look() {
    let mut state = queued();
    let (one, two) = (AgentId::new([7; 32]), AgentId::new([8; 32]));
    let notes = Notes::default();
    let common = Path::new("/repo/.git");
    state.claim_next(at(60));
    notes.look(common, &state.entries, &[one, two]);
    assert!(
        notes.take_starts().is_empty(),
        "a run already going at the first look is not news"
    );

    let mut state = queued();
    let notes = Notes::default();
    notes.look(common, &state.entries, &[one]);
    state.claim_next(at(30));
    assert!(
        !notes.look(common, &state.entries, &[one, two]),
        "a start schedules no gathered notice"
    );
    let starts = notes.take_starts();
    assert_eq!(starts.len(), 2, "{starts:?}");
    assert!(starts[0]
        .1
        .contains("on this computer (waited under a minute)"));
    notes.look(common, &state.entries, &[one, two]);
    assert!(notes.take_starts().is_empty(), "seen again: nothing new");

    // Run again: its second attempt is news, and says which it is.
    state.entries[0].status = aura_exec_merge_queue::MergeStatus::Queued;
    state.claim_next(at(90));
    assert_eq!(state.entries[0].attempts, 2);
    notes.look(common, &state.entries, &[one]);
    let starts = notes.take_starts();
    assert_eq!(starts.len(), 1);
    assert!(starts[0].1.ends_with("(attempt 2)"), "{}", starts[0].1);
}
