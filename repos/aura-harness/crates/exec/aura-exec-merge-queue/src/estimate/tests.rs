#![allow(clippy::unwrap_used)]

use super::*;
use crate::live::tests::entry;
use crate::state::Paused;

fn at(minutes: i64) -> DateTime<Utc> {
    DateTime::from_timestamp(1_700_000_000, 0).unwrap() + Duration::minutes(minutes)
}

fn mark(stage: Stage, from: i64, to: Option<i64>) -> StageMark {
    StageMark {
        stage,
        started_at: at(from),
        ended_at: to.map(at),
        passed: to.map(|_| true),
    }
}

/// A landed entry finished at `finished` whose merge took 1 minute,
/// build `build`, test `test` and land 1.
fn landed(id: &str, finished: i64, build: i64, test: i64) -> MergeEntry {
    let mut entry = entry(id, &format!("aura/{id}"));
    entry.status = MergeStatus::Merged;
    entry.finished_at = Some(at(finished));
    let (b, t) = (1 + build, 1 + build + test);
    entry.stages = vec![
        mark(Stage::Merge, 0, Some(1)),
        mark(Stage::Build, 1, Some(b)),
        mark(Stage::Test, b, Some(t)),
        mark(Stage::Land, t, Some(t + 1)),
    ];
    entry
}

#[test]
fn a_steps_usual_time_is_the_median_of_the_newest_landings() {
    let mut entries = vec![
        landed("q1", 10, 5, 20),
        landed("q2", 20, 7, 10),
        landed("q3", 30, 90, 12),
    ];
    // A failed run's steps and a landing without stages count for nothing.
    let mut failed = landed("q4", 40, 1, 1);
    failed.status = MergeStatus::Failed;
    entries.push(failed);
    entries.push(entry("q5", "aura/q5"));
    let expected = expected(&entries);
    assert_eq!(
        expected[&Stage::Build],
        Duration::minutes(7),
        "a cold build is one of three"
    );
    assert_eq!(expected[&Stage::Test], Duration::minutes(12));
    assert_eq!(usual_run(&expected), Some(Duration::minutes(21)));

    let older: Vec<MergeEntry> = (0..15)
        .map(|n| landed(&format!("q{n}"), n, if n < 5 { 100 } else { 2 }, 1))
        .collect();
    assert_eq!(
        super::expected(&older)[&Stage::Build],
        Duration::minutes(2),
        "only the newest {RECENT} count"
    );
    assert!(super::expected(&[]).is_empty());
}

#[test]
fn a_run_under_test_needs_what_its_step_has_left_and_the_steps_after() {
    let expected = expected(&[landed("q1", 0, 10, 20)]);
    let mut running = entry("q2", "aura/q2");
    running.status = MergeStatus::Running;
    running.started_at = Some(at(100));
    running.stages = vec![
        mark(Stage::Merge, 100, Some(101)),
        mark(Stage::Build, 101, None),
    ];
    let cases = [(104, Some(7 + 20 + 1)), (130, Some(20 + 1))];
    for (now, left) in cases {
        assert_eq!(
            remaining(&running, &expected, at(now)),
            left.map(Duration::minutes),
            "at {now}"
        );
    }
    // Before its steps are known, from when it started.
    running.stages.clear();
    assert_eq!(
        remaining(&running, &expected, at(110)),
        Some(Duration::minutes(32 - 10))
    );
    assert_eq!(remaining(&running, &HashMap::new(), at(110)), None);
}

#[test]
fn waiting_entries_start_one_usual_run_apart_after_the_run_under_test() {
    let expected = expected(&[landed("q1", 0, 10, 20)]);
    let mut running = entry("q2", "aura/q2");
    running.status = MergeStatus::Running;
    running.started_at = Some(at(100));
    let mut parked = entry("q4", "aura/q4");
    parked.parked_at = Some("tip".to_string());
    let mut page = QueuePage {
        entries: vec![
            running,
            entry("q3", "aura/q3"),
            parked,
            entry("q5", "aura/q5"),
        ],
        ..QueuePage::default()
    };
    let starts = starts_at(&page, &expected, at(110));
    assert_eq!(starts[&EntryId::new("q3")], at(110 + 22));
    assert_eq!(starts[&EntryId::new("q5")], at(110 + 22 + 32));
    assert!(!starts.contains_key(&EntryId::new("q4")), "parked");

    page.paused = Some(Paused {
        by: "user".to_string(),
        reason: "release".to_string(),
        since: at(0),
    });
    assert!(starts_at(&page, &expected, at(110)).is_empty(), "held");
}

#[test]
fn a_branch_waiting_out_its_failures_gets_no_start_and_the_line_behind_moves_up() {
    let expected = expected(&[landed("q1", 0, 10, 20)]);
    let failed = |id: &str| {
        let mut entry = entry(id, "aura/x");
        entry.status = MergeStatus::Failed;
        entry.finished_at = Some(at(109));
        entry
    };
    let page = QueuePage {
        entries: vec![
            failed("q2"),
            failed("q3"),
            entry("q4", "aura/x"),
            entry("q5", "aura/q5"),
            entry("q6", "aura/q6"),
        ],
        ..QueuePage::default()
    };
    let starts = starts_at(&page, &expected, at(109));
    assert!(
        !starts.contains_key(&EntryId::new("q4")),
        "it waits out its failures"
    );
    assert_eq!(starts[&EntryId::new("q5")], at(109), "first in the line");
    assert_eq!(starts[&EntryId::new("q6")], at(109 + 32));
    let line: Vec<&str> = (crate::run_order(&page, at(109)).iter())
        .map(|entry| entry.id.as_str())
        .collect();
    assert_eq!(line, ["q5", "q6"], "the same order as the starts");
}
