#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;
use crate::entry::{MergeRequest, Origin, QueuedPush};
use crate::report::{Hold, HoldKind};
use crate::state::{Paused, RunOutcome};
use chrono::Duration;

fn push(branch: &str) -> MergeRequest {
    MergeRequest {
        push: QueuedPush {
            branch: branch.to_string(),
            head: format!("{branch}1"),
            remote: None,
        },
        origin: Origin::default(),
    }
}

/// A queue of `branches`, oldest first.
fn queue(branches: &[&str], now: DateTime<Utc>) -> QueueState {
    let mut state = QueueState::default();
    for branch in branches {
        state.enqueue(push(branch), now);
    }
    state
}

fn page_of(state: &QueueState) -> QueuePage {
    QueuePage {
        entries: state.entries.clone(),
        ..QueuePage::default()
    }
}

fn said(page: &QueuePage, id: &str, now: DateTime<Utc>) -> Option<String> {
    waits(page, "main", now).remove(&EntryId::new(id))
}

fn hold(kind: HoldKind, now: DateTime<Utc>) -> Hold {
    Hold {
        reason: "GitHub can't be reached".to_string(),
        kind,
        since: now,
        retry_at: now + Duration::minutes(5),
        target_tip: None,
        tests: Vec::new(),
        excerpt: None,
        suspects: Vec::new(),
    }
}

#[test]
fn each_open_entry_says_plainly_what_it_waits_for() {
    let now = Utc::now();
    let mut state = queue(&["a", "b", "c", "d"], now);
    state.claim_next(now);
    let mut page = page_of(&state);
    let cases = [
        ("q1", Some("being built and tested here")),
        ("q2", Some("next, after q1 finishes testing")),
        ("q3", Some("waits behind q2")),
        ("q4", Some("waits behind q2 and 1 more")),
    ];
    for (id, want) in cases {
        assert_eq!(said(&page, id, now).as_deref(), want, "{id}");
    }

    page.entries[0].tested_by = Some("runner:m1".to_string());
    assert_eq!(
        said(&page, "q1", now).as_deref(),
        Some("being built and tested on the cloud runner")
    );
    page.entries[1].parked_at = Some("feedc0de".to_string());
    assert_eq!(
        said(&page, "q2", now).as_deref(),
        Some("waits for main to be fixed")
    );
    assert_eq!(
        said(&page, "q3", now).as_deref(),
        Some("next, after q1 finishes testing"),
        "a parked entry is not ahead of anyone"
    );
}

#[test]
fn holds_and_a_failing_branch_say_why_nothing_starts() {
    let now = Utc::now();
    let state = queue(&["a"], now);
    let mut page = page_of(&state);
    assert_eq!(said(&page, "q1", now).as_deref(), Some("next in line"));

    page.hold = Some(hold(HoldKind::ForgeUnavailable, now));
    assert_eq!(
        said(&page, "q1", now).as_deref(),
        Some("waits: GitHub can't be reached")
    );
    page.hold = Some(hold(HoldKind::TargetBroken, now));
    assert_eq!(
        said(&page, "q1", now).as_deref(),
        Some("next in line"),
        "a broken target holds only the parked"
    );
    page.paused = Some(Paused {
        by: "RUS1".to_string(),
        reason: "release".to_string(),
        since: now,
    });
    assert_eq!(
        said(&page, "q1", now).as_deref(),
        Some("waits: the queue is held by RUS1: release")
    );
}

#[test]
fn a_branch_that_keeps_failing_says_until_when_it_waits() {
    let now = Utc::now();
    let mut state = QueueState::default();
    for head in ["h1", "h2"] {
        let mut request = push("x");
        request.push.head = head.to_string();
        state.enqueue(request, now);
        let id = state.claim_next(now).unwrap().id;
        state.finish(&id, RunOutcome::Failed("tests failed".into()), now);
    }
    let mut request = push("x");
    request.push.head = "h3".to_string();
    let id = state.enqueue(request, now).id().clone();
    let page = page_of(&state);
    let line = said(&page, id.as_str(), now).unwrap();
    assert!(line.starts_with("waits until "), "{line}");
    assert!(line.ends_with("x failed 2 times in a row"), "{line}");
    assert_eq!(
        said(&page, "q1", now),
        None,
        "finished: nothing to wait for"
    );
}
