//! A run record round-trips, reads what a newer queue writes, and rides
//! on a runner's page without breaking an older peer.

use super::*;
use crate::live::Stage;
use crate::runner::RunnerPage;
use chrono::TimeZone;

fn record() -> RunRecord {
    let at = Utc.with_ymd_and_hms(2026, 12, 4, 12, 0, 0).unwrap();
    let verdict = Verdict {
        outcome: RunResult::Failed,
        cause: RunCause::Entry,
        tests: (0..15).map(|n| format!("t{n}")).collect(),
        reason: format!("{}\nsecond line", "x".repeat(400)),
        output: Some(long_output()),
        ..Verdict::default()
    };
    let facts = RunFacts {
        base: Some("base1".to_string()),
        merge: Some("merge1".to_string()),
        created_target: false,
        flaky: Vec::new(),
    };
    let steps = vec![StageMark {
        stage: Stage::Test,
        started_at: at,
        ended_at: Some(at + chrono::Duration::seconds(30)),
        passed: Some(false),
    }];
    RunRecord {
        seq: 7,
        ..RunRecord::begin(RunKind::Batch, Some(2), &[], at)
    }
    .close(verdict, facts, steps, at + chrono::Duration::seconds(90))
}

/// A failed build's output: many lines, the linker's error last.
fn long_output() -> String {
    let mut output: String = (0..200)
        .map(|n| format!("   Compiling crate{n}\n"))
        .collect();
    output.push_str("error: linking with `cc` failed: exit status: 1\n");
    output.push_str("  = note: /usr/bin/ld: final link failed\n");
    output
}

#[test]
fn closing_a_run_times_it_and_cuts_its_lists_and_reason() {
    let record = record();
    assert_eq!(record.took_ms, 90_000);
    assert_eq!(record.tests.len(), MOST_NAMED);
    assert_eq!(record.reason.chars().count(), REASON_CHARS);
    assert_eq!(record.base.as_deref(), Some("base1"));
    assert_eq!(record.merge.as_deref(), Some("merge1"));
}

#[test]
fn a_failed_run_keeps_the_end_of_its_steps_output_and_no_more() {
    let output = record().output.unwrap_or_default();
    assert!(
        output.ends_with("/usr/bin/ld: final link failed"),
        "{output}"
    );
    assert!(
        output.contains("error: linking with `cc` failed"),
        "{output}"
    );
    assert_eq!(output.lines().count(), 30, "{output}");
    let huge = Verdict {
        output: Some("y".repeat(50_000)),
        ..Verdict::default()
    };
    let at = Utc.with_ymd_and_hms(2026, 12, 4, 12, 0, 0).unwrap();
    let closed = RunRecord::begin(RunKind::Single, None, &[], at).close(
        huge,
        RunFacts::default(),
        Vec::new(),
        at,
    );
    let kept = closed.output.unwrap_or_default().chars().count();
    assert_eq!(kept, 4_000, "one long line is cut too");
}

#[test]
fn a_run_with_no_output_writes_none_and_an_older_record_reads_without_it() {
    let at = Utc.with_ymd_and_hms(2026, 12, 4, 12, 0, 0).unwrap();
    let blank = Verdict {
        output: Some("  \n".to_string()),
        ..Verdict::default()
    };
    let closed = RunRecord::begin(RunKind::Single, None, &[], at).close(
        blank,
        RunFacts::default(),
        Vec::new(),
        at,
    );
    assert_eq!(closed.output, None);
    let line = serde_json::to_string(&closed).unwrap();
    assert!(!line.contains("output"), "{line}");
    let old = r#"{"seq":1,"outcome":"failed","cause":"entry","reason":"build `b` ended with exit 1:",
        "started_at":"2026-12-04T12:00:00Z","ended_at":"2026-12-04T12:01:00Z"}"#;
    assert_eq!(serde_json::from_str::<RunRecord>(old).unwrap().output, None);
}

#[test]
fn a_record_round_trips_through_its_json_line() {
    let record = record();
    let line = serde_json::to_string(&record).unwrap();
    assert!(line.contains(r#""outcome":"failed""#), "{line}");
    assert!(line.contains(r#""cause":"entry""#), "{line}");
    assert_eq!(serde_json::from_str::<RunRecord>(&line).unwrap(), record);
}

#[test]
fn a_run_that_created_the_target_says_so_and_others_leave_it_out() {
    let plain = serde_json::to_string(&record()).unwrap();
    assert!(!plain.contains("created_target"), "{plain}");
    let created = RunRecord {
        created_target: true,
        base: None,
        ..record()
    };
    let line = serde_json::to_string(&created).unwrap();
    assert!(line.contains(r#""created_target":true"#), "{line}");
    assert!(
        serde_json::from_str::<RunRecord>(&line)
            .unwrap()
            .created_target
    );
}

#[test]
fn values_a_newer_queue_writes_read_as_unknown() {
    let line = r#"{"seq":1,"kind":"forest","outcome":"exploded","cause":"cosmic_rays",
        "started_at":"2026-12-04T12:00:00Z","ended_at":"2026-12-04T12:01:00Z","new_field":1}"#;
    let record: RunRecord = serde_json::from_str(line).unwrap();
    assert_eq!(
        (record.kind, record.outcome, record.cause),
        (RunKind::Unknown, RunResult::Unknown, RunCause::Unknown)
    );
}

#[test]
fn a_page_with_runs_round_trips() {
    let page = RunnerPage {
        owner: "runner:a".to_string(),
        recent_runs: vec![record()],
        ..RunnerPage::default()
    };
    let json = serde_json::to_string(&page).unwrap();
    let read = serde_json::from_str::<RunnerPage>(&json).unwrap();
    assert_eq!(read, page);
    let output = read.recent_runs[0].output.as_deref().unwrap_or_default();
    assert!(output.contains("linking with `cc` failed"), "{output}");
    let empty = serde_json::to_string(&RunnerPage::default()).unwrap();
    assert!(!empty.contains("recent_runs"), "{empty}");
}

#[test]
fn an_older_runners_page_has_no_runs() {
    let old = r#"{"entries":[],"older":0,"held":null,"owner":"runner:a"}"#;
    let page: RunnerPage = serde_json::from_str(old).unwrap();
    assert!(page.recent_runs.is_empty());
    let null = r#"{"entries":[],"older":0,"held":null,"owner":"r","recent_runs":null}"#;
    assert!(serde_json::from_str::<RunnerPage>(null)
        .unwrap()
        .recent_runs
        .is_empty());
}

#[test]
fn a_bad_record_is_dropped_and_the_rest_of_the_page_kept() {
    let good = serde_json::to_value(record()).unwrap();
    let page = serde_json::json!({
        "entries": [], "older": 0, "held": null, "owner": "runner:a",
        "recent_runs": [good, {"seq": "not a number"}, 42],
    });
    let page: RunnerPage = serde_json::from_value(page).unwrap();
    assert_eq!(page.recent_runs, [record()]);
}

/// The page as a hub from before the run record reads it.
#[derive(serde::Deserialize)]
struct OldPage {
    entries: Vec<crate::MergeEntry>,
    owner: String,
}

#[test]
fn an_older_hub_reads_a_page_with_runs() {
    let page = RunnerPage {
        owner: "runner:a".to_string(),
        recent_runs: vec![record()],
        ..RunnerPage::default()
    };
    let old: OldPage = serde_json::from_str(&serde_json::to_string(&page).unwrap()).unwrap();
    assert_eq!((old.entries.len(), old.owner.as_str()), (0, "runner:a"));
}
