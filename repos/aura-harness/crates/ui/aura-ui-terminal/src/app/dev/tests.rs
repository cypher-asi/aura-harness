//! Dev › Features: what is asked and when, the feed's order whatever
//! the pages and live records come in, the kind tags, and the keys.

use super::feed::{kind_tag, landed_date};
use super::*;
use crate::app::tests_support::{app_with_agents, screen};
use crate::components::release_feed::{FeedMore, TagTone};
use aura_core_types::release_feed::{
    Classification, FeedCursor, ReleaseFeedPage, ReleaseKind, ReleaseRecord,
};
use aura_ui::UiCommand;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use tokio::sync::mpsc::Receiver;

fn record(commit: &str, landed_ms: u64, kind: ReleaseKind) -> ReleaseRecord {
    ReleaseRecord {
        merge_commit: commit.to_string(),
        landed_ms,
        repo: "aura".to_string(),
        target: "main".to_string(),
        kind,
        title: format!("Change {commit}"),
        summary: format!("What {commit} changed."),
        area: "chat".to_string(),
        pr: Some(landed_ms),
        branch: None,
        author: None,
        entry: None,
        classified: Classification::Llm {
            model: "haiku".to_string(),
            at_ms: landed_ms,
        },
        reclassify: None,
    }
}

fn commits(state: &ReleaseFeedState) -> Vec<&str> {
    state
        .records
        .iter()
        .map(|r| r.merge_commit.as_str())
        .collect()
}

/// A state whose first page, of `records`, was read, with older pages
/// left to read when `more`.
fn loaded(records: Vec<ReleaseRecord>, more: bool) -> ReleaseFeedState {
    let mut state = ReleaseFeedState::default();
    let query = state.open().expect("the first page is asked");
    let next = more
        .then(|| records.last().map(ReleaseRecord::cursor))
        .flatten();
    state.apply(ReleaseFeedUpdate::Page {
        query,
        page: ReleaseFeedPage { records, next },
    });
    state
}

#[test]
fn a_live_record_takes_its_place_newest_first() {
    let first = || {
        vec![
            record("c", 300, ReleaseKind::Feature),
            record("b", 200, ReleaseKind::Fix),
            record("a", 100, ReleaseKind::Docs),
        ]
    };
    // (the record, older pages left, the order after)
    let cases: [(ReleaseRecord, bool, Vec<&str>); 6] = [
        (
            record("d", 400, ReleaseKind::Perf),
            true,
            vec!["d", "c", "b", "a"],
        ),
        (
            record("m", 250, ReleaseKind::Chore),
            true,
            vec!["c", "m", "b", "a"],
        ),
        (
            record("z", 50, ReleaseKind::Tests),
            false,
            vec!["c", "b", "a", "z"],
        ),
        // Older than the last read, with its page still to come: dropped.
        (
            record("z", 50, ReleaseKind::Tests),
            true,
            vec!["c", "b", "a"],
        ),
        // The same commit, reclassified: replaced in place.
        (
            record("b", 200, ReleaseKind::Feature),
            true,
            vec!["c", "b", "a"],
        ),
        // Landed at the same time: the merge commit orders them.
        (
            record("bb", 200, ReleaseKind::Fix),
            true,
            vec!["c", "bb", "b", "a"],
        ),
    ];
    for (changed, more, want) in cases {
        let mut state = loaded(first(), more);
        let commit = changed.merge_commit.clone();
        let kind = changed.kind;
        state.apply(ReleaseFeedUpdate::Changed(Box::new(changed)));
        assert_eq!(commits(&state), want, "{commit}");
        if let Some(shown) = state.records.iter().find(|r| r.merge_commit == commit) {
            assert_eq!(shown.kind, kind, "{commit}");
        }
    }
}

#[test]
fn a_page_out_of_order_is_read_newest_first() {
    let state = loaded(
        vec![
            record("a", 100, ReleaseKind::Docs),
            record("c", 300, ReleaseKind::Feature),
            record("b", 200, ReleaseKind::Fix),
        ],
        false,
    );
    assert_eq!(commits(&state), ["c", "b", "a"]);
    assert_eq!(state.status, FeedStatus::Loaded);
}

#[test]
fn an_older_page_is_appended_and_a_stale_answer_dropped() {
    let mut state = loaded(
        vec![
            record("c", 300, ReleaseKind::Feature),
            record("b", 200, ReleaseKind::Fix),
        ],
        true,
    );
    let more = state.more().expect("an older page to read");
    assert_eq!(
        more.before,
        Some(FeedCursor {
            landed_ms: 200,
            merge_commit: "b".to_string()
        })
    );
    assert!(state.more().is_none(), "one page in flight at a time");
    // An answer to a query nobody is waiting on changes nothing.
    state.apply(ReleaseFeedUpdate::Page {
        query: ReleaseFeedQuery::newest(Some(ReleaseKind::Fix)),
        page: ReleaseFeedPage {
            records: vec![record("x", 999, ReleaseKind::Fix)],
            next: None,
        },
    });
    assert_eq!(commits(&state), ["c", "b"]);
    state.apply(ReleaseFeedUpdate::Page {
        query: more,
        page: ReleaseFeedPage {
            records: vec![record("a", 100, ReleaseKind::Docs)],
            next: None,
        },
    });
    assert_eq!(commits(&state), ["c", "b", "a"]);
    assert!(state.more().is_none(), "the oldest is read");
}

#[test]
fn a_failed_first_page_says_why_and_coming_back_asks_again() {
    let mut state = ReleaseFeedState::default();
    let query = state.open().expect("asked");
    assert!(state.open().is_none(), "asked once while loading");
    state.apply(ReleaseFeedUpdate::Failed {
        query,
        message: "store closed".to_string(),
    });
    assert_eq!(state.status, FeedStatus::Failed("store closed".to_string()));
    assert!(state.open().is_some(), "a failure is asked again");
    assert_eq!(state.status, FeedStatus::Loading);
}

#[test]
fn a_failed_older_page_keeps_the_entries_and_says_so_under_them() {
    let mut state = loaded(vec![record("b", 200, ReleaseKind::Fix)], true);
    let more = state.more().expect("asked");
    assert_eq!(state.more_line(), FeedMore::Loading);
    state.apply(ReleaseFeedUpdate::Failed {
        query: more,
        message: "store closed".to_string(),
    });
    assert_eq!(commits(&state), ["b"]);
    assert_eq!(state.status, FeedStatus::Loaded);
    assert!(matches!(state.more_line(), FeedMore::Failed(why) if why.contains("store closed")));
}

#[test]
fn each_kind_has_its_tag() {
    let want = [
        (ReleaseKind::Feature, "feature", TagTone::Accent),
        (ReleaseKind::Fix, "bug fix", TagTone::Error),
        (ReleaseKind::Perf, "perf", TagTone::Warning),
        (ReleaseKind::Refactor, "refactor", TagTone::Muted),
        (ReleaseKind::Docs, "docs", TagTone::Muted),
        (ReleaseKind::Tests, "tests", TagTone::Muted),
        (ReleaseKind::Chore, "chore", TagTone::Muted),
    ];
    assert_eq!(want.len(), ReleaseKind::ALL.len());
    for (kind, label, tone) in want {
        let tag = kind_tag(kind);
        assert_eq!((tag.label, tag.tone), (label, tone), "{kind:?}");
        assert!(
            tag.label.len() < crate::components::release_feed::TAG_COLUMNS,
            "{label} leaves a blank before the title"
        );
    }
}

#[test]
fn an_entry_reads_its_date_pr_short_commit_and_area() {
    // 2025-06-15 15:06:40 UTC
    let mut shown = record("a1b2c3d4e5f6", 1_750_000_000_000, ReleaseKind::Fix);
    shown.pr = Some(312);
    let entry = feed_entry(&shown);
    assert_eq!(entry.date, "Jun 15, 2025");
    assert_eq!(entry.meta, "PR #312 · a1b2c3d · chat");
    assert_eq!(entry.tag.label, "bug fix");
    shown.pr = None;
    shown.area = String::new();
    assert_eq!(feed_entry(&shown).meta, "a1b2c3d");
    assert_eq!(landed_date(0), "Jan 1, 1970");
}

/// The next request sent to the session.
fn asked(rx: &mut Receiver<UiEvent>) -> Option<ReleaseFeedQuery> {
    std::iter::from_fn(|| rx.try_recv().ok()).find_map(|event| match event {
        UiEvent::ReleaseFeed(ReleaseFeedRequest::Page(query)) => Some(query),
        _ => None,
    })
}

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::empty())
}

#[test]
fn coming_to_dev_asks_once_and_the_answer_shows_newest_first() {
    let (mut app, mut rx) = app_with_agents();
    app.switch_shell_app(ShellApp::Dev);
    let query = asked(&mut rx).expect("the first page asked");
    assert!(screen(&mut app).contains("Loading what shipped"));
    app.switch_shell_app(ShellApp::Home);
    app.switch_shell_app(ShellApp::Dev);
    assert!(asked(&mut rx).is_none(), "still loading: not asked again");
    app.process_command(UiCommand::ReleaseFeed(ReleaseFeedUpdate::Page {
        query,
        page: ReleaseFeedPage {
            records: vec![
                record("older", 100, ReleaseKind::Docs),
                record("newer", 200, ReleaseKind::Feature),
            ],
            next: None,
        },
    }));
    let drawn = screen(&mut app);
    let (newer, older) = (drawn.find("Change newer"), drawn.find("Change older"));
    assert!(newer.is_some() && older.is_some(), "{drawn}");
    assert!(newer < older, "newest first:\n{drawn}");
    assert!(
        drawn.contains("feature") && drawn.contains("docs"),
        "{drawn}"
    );
}

#[test]
fn the_keys_pick_entries_copy_a_commit_and_r_reads_again() {
    let (mut app, mut rx) = app_with_agents();
    app.switch_shell_app(ShellApp::Dev);
    let query = asked(&mut rx).expect("asked");
    app.release_feed_update(ReleaseFeedUpdate::Page {
        query,
        page: ReleaseFeedPage {
            records: vec![
                record("c", 300, ReleaseKind::Feature),
                record("b", 200, ReleaseKind::Fix),
            ],
            next: None,
        },
    });
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(app.feed_picked(), Some(0), "into the feed on its newest");
    app.handle_key(key(KeyCode::Down));
    app.handle_key(key(KeyCode::Down));
    assert_eq!(app.feed_picked(), Some(1), "stops at the last");
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(app.select.copy_pending_text.as_deref(), Some("b"));
    app.handle_key(key(KeyCode::Char('r')));
    assert!(asked(&mut rx).is_some_and(|q| q.before.is_none()));
    let drawn = screen(&mut app);
    assert!(drawn.contains("Change c"), "kept while it reads:\n{drawn}");
    app.handle_key(key(KeyCode::Esc));
    assert_eq!(app.feed_picked(), None);
    app.handle_key(key(KeyCode::Esc));
    assert_eq!(app.shell_app(), ShellApp::Home);
}

#[test]
fn nearing_the_last_entry_read_asks_for_the_next_page() {
    let (mut app, mut rx) = app_with_agents();
    app.switch_shell_app(ShellApp::Dev);
    let query = asked(&mut rx).expect("asked");
    let records: Vec<ReleaseRecord> = (0..20)
        .map(|i| record(&format!("r{i:02}"), 1000 - i, ReleaseKind::Chore))
        .collect();
    let next = records.last().map(ReleaseRecord::cursor);
    app.release_feed_update(ReleaseFeedUpdate::Page {
        query,
        page: ReleaseFeedPage { records, next },
    });
    app.pick_feed_entry(3);
    assert!(asked(&mut rx).is_none(), "far from the end");
    app.handle_key(key(KeyCode::End));
    let more = asked(&mut rx).expect("the next page asked");
    assert_eq!(more.before.map(|c| c.merge_commit), Some("r19".to_string()));
    assert!(screen(&mut app).contains("Loading older changes"));
}

#[test]
fn a_failure_says_why_and_r_asks_again() {
    let (mut app, mut rx) = app_with_agents();
    app.switch_shell_app(ShellApp::Dev);
    let query = asked(&mut rx).expect("asked");
    app.release_feed_update(ReleaseFeedUpdate::Failed {
        query,
        message: "The release feed needs the agent database".to_string(),
    });
    let drawn = screen(&mut app);
    assert!(drawn.contains("needs the agent database"), "{drawn}");
    assert!(drawn.contains("press r to try again"), "{drawn}");
    app.handle_key(key(KeyCode::Char('r')));
    assert!(asked(&mut rx).is_some());
    assert!(screen(&mut app).contains("Loading what shipped"));
}
