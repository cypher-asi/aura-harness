use super::*;
use crate::entry::{EntryId, MergeStatus, Origin};
use chrono::DateTime;
use std::cell::RefCell;
use std::sync::Once;
use tracing::span;

fn entry(seq: u64) -> MergeEntry {
    MergeEntry {
        id: EntryId::from_seq(seq),
        branch: format!("aura/b{seq}"),
        head: format!("{seq:040}"),
        remote: Some("origin".to_string()),
        origin: Origin::default(),
        status: MergeStatus::Merged,
        enqueued_at: DateTime::from_timestamp(1_700_000_000, 0).unwrap_or_default(),
        pushed_at: None,
        started_at: None,
        finished_at: None,
        updated_at: None,
        attempts: 1,
        // Long enough that a page spans blocks.
        detail: Some("x".repeat(700)),
        merged: None,
        files: Vec::new(),
        commits: crate::commits::CommitLog::default(),
        commit_node: None,
        pr: None,
        failure: None,
        parked_at: None,
        superseded_by: None,
        tested_by: None,
        stages: Vec::new(),
        place: None,
    }
}

fn ids(entries: &[MergeEntry]) -> Vec<String> {
    entries.iter().map(|e| e.id.to_string()).collect()
}

#[test]
fn appended_entries_come_back_newest_first_in_pages() {
    let dir = tempfile::tempdir().unwrap();
    let history = History::new(dir.path());
    let mut mark = HistoryMark::default();
    for chunk in (1..=250).collect::<Vec<u64>>().chunks(30) {
        let entries: Vec<MergeEntry> = chunk.iter().map(|&seq| entry(seq)).collect();
        mark = history.append(mark, &entries).unwrap();
    }
    assert_eq!(mark.count, 250);
    let first = history.newest(mark, 0, 100).unwrap();
    assert_eq!(first.len(), 100);
    assert_eq!(first[0].id.to_string(), "q250");
    assert_eq!(first[99].id.to_string(), "q151");
    let mut all = Vec::new();
    let mut skip = 0;
    loop {
        let page = history.newest(mark, skip, 70).unwrap();
        if page.is_empty() {
            break;
        }
        skip += page.len() as u64;
        all.extend(page);
    }
    let expected: Vec<String> = (1..=250).rev().map(|seq| format!("q{seq}")).collect();
    assert_eq!(ids(&all), expected);
    assert_eq!(all[0], entry(250), "entries read back whole");
}

#[test]
fn an_append_whose_queue_file_was_never_saved_is_not_history() {
    let dir = tempfile::tempdir().unwrap();
    let history = History::new(dir.path());
    let mark = history.append(HistoryMark::default(), &[entry(1)]).unwrap();
    // A crash after this append, before the queue file saved its mark.
    let lost = history.append(mark, &[entry(2)]).unwrap();
    assert_eq!(lost.count, 2);
    assert_eq!(ids(&history.newest(mark, 0, 10).unwrap()), ["q1"]);
    // The entry is still in the queue file; it is archived again.
    let again = history.append(mark, &[entry(2), entry(3)]).unwrap();
    assert_eq!(again.count, 3);
    assert_eq!(
        ids(&history.newest(again, 0, 10).unwrap()),
        ["q3", "q2", "q1"]
    );
}

#[test]
fn a_file_shorter_than_its_mark_is_counted_again() {
    let dir = tempfile::tempdir().unwrap();
    let history = History::new(dir.path());
    let mark = history
        .append(HistoryMark::default(), &[entry(1), entry(2)])
        .unwrap();
    let path = dir.path().join(HISTORY_FILE);
    let text = std::fs::read(&path).unwrap();
    let first_line = text.iter().position(|&b| b == b'\n').unwrap() + 1;
    // Lost its last line and half of nothing else.
    let cut = &text[..first_line + 10];
    std::fs::write(&path, cut).unwrap();
    let after = history.append(mark, &[entry(3)]).unwrap();
    assert_eq!(
        after.count, 3,
        "one line, the torn one closed, one appended"
    );
    assert!(
        std::fs::read(&path).unwrap().starts_with(cut),
        "nothing cut"
    );
    let read = history.newest(after, 0, 10).unwrap();
    assert_eq!(ids(&read), ["q3", "q1"], "the torn line is skipped");
}

#[test]
fn archiving_never_shortens_the_file() {
    let committed = |count, bytes| HistoryMark { count, bytes };
    // Marks of a reset queue, a stale one, one past the end, one mid-line.
    let marks = [
        HistoryMark::default(),
        committed(1, 0),
        committed(1, 1),
        committed(99, 1_000_000),
    ];
    for mark in marks {
        let dir = tempfile::tempdir().unwrap();
        let history = History::new(dir.path());
        let real = history
            .append(HistoryMark::default(), &[entry(1), entry(2), entry(3)])
            .unwrap();
        let path = dir.path().join(HISTORY_FILE);
        let before = std::fs::read(&path).unwrap();
        let after_mark = history.append(mark, &[entry(4)]).unwrap();
        let after = std::fs::read(&path).unwrap();
        assert!(after.starts_with(&before), "{mark:?} kept the history");
        assert!(after.len() > before.len(), "{mark:?} appended");
        assert_eq!(after_mark.count, real.count + 1, "{mark:?} counted again");
        assert_eq!(after_mark.bytes, after.len() as u64);
        assert_eq!(
            ids(&history.newest(after_mark, 0, 10).unwrap()),
            ["q4", "q3", "q2", "q1"]
        );
    }
}

#[test]
fn a_mismatch_is_warned_about_and_the_history_kept() {
    let dir = tempfile::tempdir().unwrap();
    let history = History::new(dir.path());
    let (mark, agreeing) = warnings(|| history.append(HistoryMark::default(), &[entry(1)]));
    let mark = mark.unwrap();
    assert_eq!(agreeing, Vec::<String>::new(), "an empty file agrees");
    let (mark, agreeing) = warnings(|| history.append(mark, &[entry(2)]));
    let mark = mark.unwrap();
    assert_eq!(agreeing, Vec::<String>::new(), "a matching mark agrees");
    // A reset queue file says nothing is committed.
    let (after, warned) = warnings(|| history.append(HistoryMark::default(), &[entry(3)]));
    let after = after.unwrap();
    assert_eq!(warned.len(), 1, "{warned:?}");
    assert!(warned[0].contains("disagree"), "{warned:?}");
    assert_eq!(after.count, mark.count + 1);
    assert_eq!(
        ids(&history.newest(after, 0, 10).unwrap()),
        ["q3", "q2", "q1"]
    );
}

#[test]
fn a_warning_is_kept_when_another_thread_hit_its_warn_first() {
    let mismatch = || {
        let dir = tempfile::tempdir().unwrap();
        let history = History::new(dir.path());
        history.append(HistoryMark::default(), &[entry(1)]).unwrap();
        history.append(HistoryMark::default(), &[entry(2)]).unwrap();
    };
    let ((), warned) = warnings(|| {
        std::thread::spawn(mismatch).join().unwrap();
        mismatch();
    });
    assert_eq!(warned.len(), 1, "only this thread's: {warned:?}");
}

#[test]
fn a_fresh_queue_commits_the_whole_lines_on_disk() {
    let dir = tempfile::tempdir().unwrap();
    let history = History::new(dir.path());
    assert_eq!(history.committed().unwrap(), Committed::default());
    let mark = history
        .append(HistoryMark::default(), &[entry(3), entry(9), entry(5)])
        .unwrap();
    let whole = Committed {
        mark,
        highest_seq: 9,
    };
    assert_eq!(history.committed().unwrap(), whole);
    let path = dir.path().join(HISTORY_FILE);
    let mut file = OpenOptions::new().append(true).open(&path).unwrap();
    file.write_all(b"{\"id\":\"q99\"").unwrap();
    assert_eq!(history.committed().unwrap(), whole, "a torn line isn't");
}

/// What `run` returned, and the warnings it logged.
///
/// `tracing` caches each callsite's interest for every thread, and while a
/// single subscriber is registered it takes that interest from the default
/// of whichever thread asks: a test thread with none, hitting the same
/// `warn!` first, cached it as "never" under a scoped subscriber. So one
/// global subscriber answers for every thread, and keeps the warnings of a
/// thread while it is in here.
fn warnings<T>(run: impl FnOnce() -> T) -> (T, Vec<String>) {
    static GLOBAL: Once = Once::new();
    GLOBAL.call_once(|| {
        tracing::subscriber::set_global_default(Warnings).expect("no other global subscriber");
        // For a callsite another thread registered as it was being set.
        tracing::callsite::rebuild_interest_cache();
    });
    SEEN.with_borrow_mut(|seen| *seen = Some(Vec::new()));
    let out = run();
    let seen = SEEN.with_borrow_mut(Option::take).unwrap_or_default();
    (out, seen)
}

thread_local! {
    /// The warnings this thread logged while in [`warnings`].
    static SEEN: RefCell<Option<Vec<String>>> = const { RefCell::new(None) };
}

/// The global subscriber: it keeps the message of every warning a thread
/// logs while in [`warnings`].
struct Warnings;

impl tracing::Subscriber for Warnings {
    fn register_callsite(
        &self,
        _: &'static tracing::Metadata<'static>,
    ) -> tracing::subscriber::Interest {
        tracing::subscriber::Interest::sometimes()
    }
    fn enabled(&self, metadata: &tracing::Metadata<'_>) -> bool {
        *metadata.level() == tracing::Level::WARN && SEEN.with_borrow(Option::is_some)
    }
    fn new_span(&self, _: &span::Attributes<'_>) -> span::Id {
        span::Id::from_u64(1)
    }
    fn record(&self, _: &span::Id, _: &span::Record<'_>) {}
    fn record_follows_from(&self, _: &span::Id, _: &span::Id) {}
    fn event(&self, event: &tracing::Event<'_>) {
        let mut message = Message::default();
        event.record(&mut message);
        SEEN.with_borrow_mut(|seen| {
            if let Some(seen) = seen {
                seen.push(message.0);
            }
        });
    }
    fn enter(&self, _: &span::Id) {}
    fn exit(&self, _: &span::Id) {}
}

#[derive(Default)]
struct Message(String);

impl tracing::field::Visit for Message {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            self.0 = format!("{value:?}");
        }
    }
}

#[test]
fn no_file_is_no_history() {
    let dir = tempfile::tempdir().unwrap();
    let history = History::new(dir.path());
    let mark = HistoryMark {
        count: 5,
        bytes: 500,
    };
    assert!(history.newest(mark, 0, 10).unwrap().is_empty());
}
