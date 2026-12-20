//! What an entry next in line says when nothing runs, from the
//! processor's last look for work.

#![allow(clippy::unwrap_used)]

use super::*;
use crate::entry::{MergeRequest, Origin, QueuedPush};
use chrono::Duration;

fn at(minute: u32) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(&format!("2026-12-10T10:{minute:02}:00Z"))
        .map(|at| at.with_timezone(&Utc))
        .unwrap()
}

/// A page of one entry `q1` queued at 10:00, with `claims`.
fn page(claims: Option<ClaimNote>) -> QueuePage {
    let mut state = QueueState::default();
    let push = QueuedPush {
        branch: "aura/a".to_string(),
        head: "a1".to_string(),
        remote: None,
    };
    let origin = Origin::default();
    state.enqueue(MergeRequest { push, origin }, at(0));
    QueuePage {
        entries: state.entries,
        claims,
        ..QueuePage::default()
    }
}

fn note(state: ClaimState, since: u32, at_minute: u32) -> ClaimNote {
    ClaimNote {
        state,
        at: at(at_minute),
        since: at(since),
    }
}

fn said(claims: Option<ClaimNote>, now: u32) -> String {
    waits(&page(claims), "main", at(now))
        .remove(&EntryId::new("q1"))
        .unwrap_or_default()
}

#[test]
fn a_fresh_look_about_to_start_it_says_only_its_place() {
    assert_eq!(said(None, 5), "next in line", "no look yet");
    let stepping = Some(note(ClaimState::Stepping, 5, 5));
    assert_eq!(said(stepping, 5), "next in line");
    let early = Some(note(ClaimState::NothingToStart, 0, 0));
    assert_eq!(
        said(early, 1),
        "next in line",
        "a look from before it was queued"
    );
}

#[test]
fn a_runner_alive_but_not_claiming_says_why() {
    let cases = [
        (
            ClaimState::LeaseHeld {
                holder: "hub:9f".to_string(),
                until: at(20),
            },
            "next in line, but the landing lease is held by hub:9f until 10:20 UTC, free to take from 10:22 UTC unless renewed (since 10:02 UTC)",
        ),
        (
            ClaimState::LoginRefused,
            "next in line, but the queue's GitHub login is refused (since 10:02 UTC)",
        ),
        (
            ClaimState::Drained,
            "next in line, but the queue is drained for an update (since 10:02 UTC)",
        ),
        (
            ClaimState::Failed {
                error: "no space left on device".to_string(),
            },
            "next in line, but its last step failed: no space left on device (since 10:02 UTC)",
        ),
        (
            ClaimState::NothingToStart,
            "next in line, but the queue's processor found nothing to start at 10:05 UTC: it may \
             not have this entry",
        ),
    ];
    for (state, want) in cases {
        assert_eq!(said(Some(note(state, 2, 5)), 6), want);
    }
}

#[test]
fn a_processor_that_stopped_looking_says_when_it_last_did() {
    let stale = Some(note(ClaimState::NothingToStart, 1, 2));
    assert_eq!(
        said(stale, 14),
        "next in line, but the queue's processor last looked for work 12 min ago"
    );
    let stuck = Some(note(ClaimState::Stepping, 3, 3));
    assert_eq!(
        said(stuck, 10),
        "next in line, but the queue's processor started a step 7 min ago and hasn't started it"
    );
    let held = Some(note(ClaimState::Standby, 1, 2));
    assert_eq!(
        said(held, 10),
        "next in line, but the queue's processor last looked for work 8 min ago (the landing \
         lease is free, but no runner has taken it)"
    );
}

#[test]
fn only_the_head_of_an_idle_line_says_why() {
    let mut page = page(Some(note(ClaimState::Drained, 2, 5)));
    let mut second = page.entries[0].clone();
    second.id = EntryId::new("q2");
    second.branch = "aura/b".to_string();
    second.enqueued_at = at(1) + Duration::seconds(1);
    page.entries.push(second);
    let said = waits(&page, "main", at(6));
    assert_eq!(said[&EntryId::new("q2")], "waits behind q1");
    assert!(said[&EntryId::new("q1")].starts_with("next in line, but"));
}
