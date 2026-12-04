//! The run record's file: numbered, bounded, torn lines skipped, and
//! mirrors that add each run once.

use super::*;
use crate::runs::{RunCause, RunKind, RunResult};
use chrono::{TimeZone, Utc};

fn run(minute: u32) -> RunRecord {
    let at = Utc.with_ymd_and_hms(2026, 12, 4, 12, minute, 0).unwrap();
    RunRecord {
        outcome: RunResult::Landed,
        cause: RunCause::Clean,
        reason: "landed".to_string(),
        ..RunRecord::begin(RunKind::Single, None, &[], at)
    }
}

fn seqs(store: &RunStore) -> Vec<(Option<String>, u64)> {
    store
        .newest(100)
        .unwrap()
        .into_iter()
        .map(|record| (record.by, record.seq))
        .collect()
}

#[test]
fn own_runs_count_up_and_keep_counting_after_a_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let store = RunStore::new(dir.path());
    assert!(store.newest(10).unwrap().is_empty(), "no file is no runs");
    assert_eq!(store.append(run(1)).unwrap().seq, 1);
    assert_eq!(store.append(run(2)).unwrap().seq, 2);

    let reopened = RunStore::new(dir.path());
    assert_eq!(reopened.append(run(3)).unwrap().seq, 3);
    assert_eq!(seqs(&reopened), [(None, 3), (None, 2), (None, 1)]);
}

#[test]
fn own_runs_count_on_past_mirrored_copies() {
    let dir = tempfile::tempdir().unwrap();
    let store = RunStore::new(dir.path());
    store.append(run(1)).unwrap();
    let mut theirs = run(2);
    theirs.seq = 40;
    store.mirror(&[theirs], "runner:a").unwrap();
    assert_eq!(store.append(run(3)).unwrap().seq, 2);
    let by = Some("runner:a".to_string());
    assert_eq!(seqs(&store), [(None, 2), (by, 40), (None, 1)]);
}

#[test]
fn a_mirror_names_the_runner_and_adds_each_run_once_oldest_first() {
    let dir = tempfile::tempdir().unwrap();
    let store = RunStore::new(dir.path());
    let numbered = |seq, minute| RunRecord { seq, ..run(minute) };
    // Newest first, as a runner's page sends them.
    let page = [numbered(2, 2), numbered(1, 1)];
    assert_eq!(store.mirror(&page, "runner:a").unwrap(), 2);
    assert_eq!(
        store.mirror(&page, "runner:a").unwrap(),
        0,
        "a second poll adds nothing"
    );
    let next = [numbered(3, 3), numbered(2, 2)];
    assert_eq!(store.mirror(&next, "runner:a").unwrap(), 1);
    let by = || Some("runner:a".to_string());
    assert_eq!(seqs(&store), [(by(), 3), (by(), 2), (by(), 1)]);
}

#[test]
fn a_torn_last_line_is_skipped_and_closed_before_the_next_run() {
    let dir = tempfile::tempdir().unwrap();
    let store = RunStore::new(dir.path());
    store.append(run(1)).unwrap();
    let path = dir.path().join(RUNS_FILE);
    let mut file = OpenOptions::new().append(true).open(&path).unwrap();
    file.write_all(br#"{"seq":2,"kind":"sin"#).unwrap();
    drop(file);
    assert_eq!(seqs(&store), [(None, 1)]);

    assert_eq!(store.append(run(3)).unwrap().seq, 2);
    assert_eq!(seqs(&store), [(None, 2), (None, 1)]);
}

#[test]
fn the_file_is_trimmed_to_its_newest_whole_lines() {
    let dir = tempfile::tempdir().unwrap();
    let line = serde_json::to_vec(&run(0)).unwrap().len() as u64 + 3;
    let store = RunStore::new(dir.path()).with_limits(line * 10, line * 4);
    for minute in 0..30 {
        store.append(run(minute)).unwrap();
    }
    let path = dir.path().join(RUNS_FILE);
    let len = std::fs::metadata(&path).unwrap().len();
    assert!(len <= line * 10, "{len} bytes kept");
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text
        .lines()
        .all(|line| serde_json::from_str::<RunRecord>(line).is_ok()));
    let kept = seqs(&store);
    assert_eq!(kept.first(), Some(&(None, 30)), "the newest run is kept");
    assert!(kept.len() < 30, "older runs went: {kept:?}");
    assert_eq!(store.append(run(31)).unwrap().seq, 31);
}
