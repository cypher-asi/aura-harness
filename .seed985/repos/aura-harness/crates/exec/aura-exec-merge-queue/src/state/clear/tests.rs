use super::*;
use crate::entry::{EntryId, MergeRequest, MergeStatus, Origin, QueuedPush};
use crate::history::HISTORY_FILE;
use crate::state::{QueueAction, RunOutcome};
use crate::store::{QueueStore, QUEUE_FILE};
use std::fs;

fn at(seconds: i64) -> DateTime<Utc> {
    DateTime::from_timestamp(1_700_000_000 + seconds, 0).unwrap_or_default()
}

fn push(branch: &str) -> MergeRequest {
    MergeRequest {
        push: QueuedPush {
            branch: branch.to_string(),
            head: format!("{branch}-head"),
            remote: None,
        },
        origin: Origin::default(),
    }
}

/// `n` entries that merge, from `aura/{prefix}0` on, at `now`.
fn land(state: &mut QueueState, prefix: &str, n: u64, now: DateTime<Utc>) {
    for seq in 0..n {
        let id = state
            .enqueue(push(&format!("aura/{prefix}{seq}")), now)
            .id()
            .clone();
        state.claim_next(now);
        let merged = RunOutcome::Merged {
            merged: format!("m{seq}"),
            note: "merged".to_string(),
            pr: None,
        };
        state.finish(&id, merged, now);
    }
}

/// A queue of 10 landed merges, of which the store keeps 3 in the queue
/// file, and while `busy` one under test and one waiting.
fn store_of(busy: bool) -> (tempfile::TempDir, QueueStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = QueueStore::new(dir.path());
    store
        .update_archiving(3, |state| {
            land(state, "old", 10, at(0));
            if busy {
                state.enqueue(push("aura/testing"), at(1));
                state.claim_next(at(1));
                state.enqueue(push("aura/waiting"), at(2));
            }
        })
        .unwrap();
    (dir, store)
}

fn clear(store: &QueueStore, now: DateTime<Utc>) -> Result<Acted, Refused> {
    let (_, acted) = store
        .update_archiving(3, |state| {
            state.act(&QueueAction::ClearHistory, "the user", now)
        })
        .unwrap();
    acted
}

fn ids(entries: &[MergeEntry]) -> Vec<u64> {
    entries.iter().filter_map(|entry| entry.id.seq()).collect()
}

#[test]
fn a_clear_keeps_waiting_and_testing_entries_and_records_itself() {
    let (_dir, store) = store_of(true);
    let (before, _) = store.load().unwrap();
    let live: Vec<MergeEntry> = before
        .entries
        .iter()
        .filter(|entry| !entry.status.is_finished())
        .cloned()
        .collect();
    let acted = clear(&store, at(60)).unwrap();
    assert!(
        acted.said.starts_with("10 finished merges cleared"),
        "{}",
        acted.said
    );
    let (after, _) = store.load().unwrap();
    assert_eq!(after.entries, live, "waiting and testing entries untouched");
    let statuses: Vec<MergeStatus> = after.entries.iter().map(|e| e.status).collect();
    assert_eq!(statuses, [MergeStatus::Running, MergeStatus::Queued]);
    let cleared = after.cleared.clone().unwrap();
    assert_eq!(
        (cleared.by.as_str(), cleared.at, cleared.merges),
        ("the user", at(60), 10)
    );
    assert_eq!(
        cleared.from, after.history,
        "the shown history starts at the end"
    );
    assert_eq!(
        after.history.count, 10,
        "every finished entry is in the file"
    );
    assert_eq!(after.shown_history(), 0);
    let history = store.history();
    let shown = history
        .newest_since(after.history_from(), after.history, 0, 100)
        .unwrap();
    assert!(shown.is_empty(), "{shown:?}");
    assert_eq!(
        history.newest(after.history, 0, 100).unwrap().len(),
        10,
        "kept on disk"
    );
}

#[test]
fn ids_keep_growing_after_a_clear_and_a_reset() {
    let (dir, store) = store_of(false);
    clear(&store, at(60)).unwrap();
    let (state, ()) = store
        .update_archiving(3, |state| land(state, "new", 2, at(70)))
        .unwrap();
    assert_eq!(ids(&state.entries), [11, 12]);
    clear(&store, at(80)).unwrap();
    // The queue file lost: the history file still knows every id.
    fs::write(dir.path().join(QUEUE_FILE), "{ half a").unwrap();
    let (reset, _) = store.load().unwrap();
    assert_eq!(reset.next_seq, 13);
}

#[test]
fn the_history_after_a_clear_shows_what_finished_since() {
    let (_dir, store) = store_of(false);
    clear(&store, at(60)).unwrap();
    let (state, ()) = store
        .update_archiving(1, |state| land(state, "new", 4, at(70)))
        .unwrap();
    assert_eq!(state.finished_count(), 1);
    assert_eq!(
        state.shown_history(),
        3,
        "the 10 cleared ones are not counted"
    );
    let shown = store
        .history()
        .newest_since(state.history_from(), state.history, 0, 100)
        .unwrap();
    let branches: Vec<&str> = shown.iter().map(|e| e.branch.as_str()).collect();
    assert_eq!(branches, ["aura/new2", "aura/new1", "aura/new0"]);
}

#[test]
fn an_empty_history_is_not_cleared() {
    let dir = tempfile::tempdir().unwrap();
    let store = QueueStore::new(dir.path());
    store
        .update_archiving(3, |state| state.enqueue(push("aura/waiting"), at(0)))
        .unwrap();
    let refused = clear(&store, at(1)).unwrap_err();
    assert_eq!(refused.to_string(), "the history is empty already");
    assert_eq!(store.load().unwrap().0.cleared, None);
    let (_dir, store) = store_of(true);
    clear(&store, at(60)).unwrap();
    assert!(clear(&store, at(61)).is_err(), "nothing new to clear");
}

#[test]
fn a_clear_whose_history_cannot_be_written_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join(HISTORY_FILE)).unwrap();
    let store = QueueStore::new(dir.path());
    store
        .update_archiving(usize::MAX, |state| land(state, "old", 3, at(0)))
        .unwrap();
    let before = fs::read(dir.path().join(QUEUE_FILE)).unwrap();
    let failed = store.update_archiving(3, |state| {
        state.act(&QueueAction::ClearHistory, "the user", at(60))
    });
    assert!(failed.is_err());
    assert_eq!(fs::read(dir.path().join(QUEUE_FILE)).unwrap(), before);
}

#[test]
fn a_runner_does_not_send_cleared_merges_back() {
    let mut runner = QueueState::default();
    land(&mut runner, "old", 2, at(0));
    land(&mut runner, "new", 1, at(100));
    runner.enqueue(push("aura/waiting"), at(10));
    let mut hub = QueueState::default();
    land(&mut hub, "old", 2, at(0));
    hub.act(&QueueAction::ClearHistory, "the user", at(60))
        .unwrap();
    // The store moves them out as it saves the clear.
    hub.take_archivable(0);
    let imported = hub.import(runner.entries, at(120));
    let branches: Vec<&str> = hub.entries.iter().map(|e| e.branch.as_str()).collect();
    assert_eq!(branches, ["aura/new0", "aura/waiting"]);
    assert_eq!(imported.added.len(), 2);
}

#[test]
fn a_queue_file_from_before_clears_loads() {
    let json = r#"{"version":1,"next_seq":1,"entries":[]}"#;
    let state: QueueState = serde_json::from_str(json).unwrap();
    assert_eq!(state.cleared, None);
    assert_eq!(state.history_from(), HistoryMark::default());
    assert!(!serde_json::to_string(&state).unwrap().contains("cleared"));
    assert_eq!(EntryId::from_seq(3).seq(), Some(3));
}
