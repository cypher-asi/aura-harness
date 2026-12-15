use super::*;
use crate::entry::{MergeRequest, Origin, QueuedPush};

fn line(sha: &str, subject: &str) -> String {
    format!("{sha}{SEPARATOR}{subject}")
}

#[test]
fn a_log_keeps_short_shas_and_subjects_newest_first() {
    let listed = [
        line("0123456789abcdef", "Draw the card"),
        line("fedcba9876543210", "  Carry the commits  "),
    ]
    .join("\n");
    let log = CommitLog::parse(&listed, 2);
    assert_eq!(
        log.shown,
        [
            EntryCommit {
                sha: "01234567".into(),
                subject: "Draw the card".into()
            },
            EntryCommit {
                sha: "fedcba98".into(),
                subject: "Carry the commits".into()
            },
        ]
    );
    assert_eq!(log.total, 2);
}

#[test]
fn a_long_log_keeps_the_newest_and_counts_them_all() {
    let listed: Vec<String> = (0..15).map(|n| line(&format!("{n:08}"), "c")).collect();
    let log = CommitLog::parse(&listed.join("\n"), 15);
    assert_eq!(log.shown.len(), SHOWN_COMMITS);
    assert_eq!(log.shown[0].sha, "00000000");
    assert_eq!(log.total, 15);
}

#[test]
fn a_count_never_reads_fewer_than_listed_and_junk_lines_are_skipped() {
    let listed = [
        line("abcdef12", "one"),
        "no separator".into(),
        line("", "x"),
    ]
    .join("\n");
    let log = CommitLog::parse(&listed, 0);
    assert_eq!(log.shown.len(), 1);
    assert_eq!(log.total, 1);
    assert!(CommitLog::default().is_empty());
    assert!(!log.is_empty());
}

#[test]
fn a_log_is_recorded_for_the_head_it_was_read_from_only() {
    let mut state = QueueState::default();
    let request = MergeRequest {
        push: QueuedPush {
            branch: "aura/x".into(),
            head: "h1".into(),
            remote: None,
        },
        origin: Origin::default(),
    };
    let id = state.enqueue(request, chrono::Utc::now()).id().clone();
    let log = CommitLog::parse(&line("abcdef12", "one"), 1);
    assert!(
        !state.record_commits(&id, "h0", log.clone()),
        "another head"
    );
    assert!(state.entries[0].commits.is_empty());
    assert!(state.record_commits(&id, "h1", log.clone()));
    assert_eq!(state.entries[0].commits, log);
}

#[test]
fn an_entry_without_commits_reads_and_writes_as_before() {
    let mut state = QueueState::default();
    let request = MergeRequest {
        push: QueuedPush {
            branch: "aura/x".into(),
            head: "h1".into(),
            remote: None,
        },
        origin: Origin::default(),
    };
    state.enqueue(request, chrono::Utc::now());
    let entry = &state.entries[0];
    let sent = serde_json::to_string(entry).unwrap();
    assert!(!sent.contains("commits"), "{sent}");
    assert!(!sent.contains("todos"), "{sent}");
    let back: crate::MergeEntry = serde_json::from_str(&sent).unwrap();
    assert_eq!(&back, entry);
}
