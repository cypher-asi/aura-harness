#![allow(clippy::unwrap_used)]

use super::*;
use aura_exec_merge_queue::{waits, ClaimState, MergeRequest, Origin, QueueState, QueuedPush};
use aura_ui::events::{PulseView, StageView, WaitingView};

fn at(minute: i64) -> DateTime<Utc> {
    Utc.timestamp_opt(1_700_000_000 + minute * 60, 0)
        .single()
        .unwrap()
}

/// `branches` queued at minute 0, oldest first.
fn page(branches: &[&str]) -> QueuePage {
    let mut state = QueueState::default();
    for branch in branches {
        let push = QueuedPush {
            branch: (*branch).to_string(),
            head: format!("{branch}1"),
            remote: Some("origin".to_string()),
        };
        state.enqueue(
            MergeRequest {
                push,
                origin: Origin::default(),
            },
            at(0),
        );
    }
    QueuePage {
        entries: state.entries,
        ..QueuePage::default()
    }
}

fn runner(alive: bool) -> RunnerLiveness {
    RunnerLiveness {
        machine: Some("aura-queue-8ca3".to_string()),
        state: if alive {
            "landing"
        } else {
            "unreachable: merges wait"
        },
        alive,
        hub_lands: false,
        starting: false,
        heard_at: Some(at(2).timestamp()),
        error: (!alive).then(|| "connection refused".to_string()),
        trouble: None,
    }
}

fn explained(page: &QueuePage, runner: Option<&RunnerLiveness>, now: i64) -> String {
    let mut said = waits(page, "main", at(now));
    explain_waits(&mut said, page, runner, at(now));
    said.remove(&EntryId::new("q1")).unwrap_or_default()
}

#[test]
fn no_runner_alive_is_said_before_its_last_note() {
    let mut page = page(&["aura/a"]);
    page.claims = Some(ClaimNote {
        state: ClaimState::NothingToStart,
        at: at(0),
        since: at(0),
    });
    assert_eq!(
        explained(&page, Some(&runner(false)), 3),
        "next in line, but no runner is alive: aura-queue-8ca3 is unreachable: merges wait, \
         last answered at 22:15 UTC (connection refused)"
    );
    let starting = RunnerLiveness {
        starting: true,
        heard_at: None,
        error: None,
        ..runner(false)
    };
    assert_eq!(
        explained(&page, Some(&starting), 3),
        "next in line, but no runner is alive yet: aura-queue-8ca3 is starting"
    );
}

#[test]
fn a_runner_alive_but_not_claiming_is_told_from_one_genuinely_waiting() {
    let page = page(&["aura/a", "aura/b"]);
    assert_eq!(
        explained(&page, Some(&runner(true)), 2),
        "next in line",
        "waiting"
    );
    assert_eq!(
        explained(&page, Some(&runner(true)), 6),
        "next in line, but aura-queue-8ca3 answers but has started nothing for 6 min"
    );
    let hub = RunnerLiveness {
        hub_lands: true,
        ..runner(false)
    };
    assert_eq!(
        explained(&page, Some(&hub), 6),
        "next in line",
        "the hub lands"
    );
    assert_eq!(explained(&page, None, 6), "next in line", "no runner");
    let mut said = waits(&page, "main", at(6));
    explain_waits(&mut said, &page, Some(&runner(false)), at(6));
    assert_eq!(
        said[&EntryId::new("q2")],
        "waits behind q1",
        "only the head"
    );
}

#[test]
fn an_idle_line_is_told_once_it_waited_a_few_minutes() {
    let page = page(&["aura/a"]);
    let mut said = waits(&page, "main", at(4));
    explain_waits(&mut said, &page, Some(&runner(false)), at(4));
    assert_eq!(stalls(&page, &said, &[], at(4)), [], "not yet");
    let mut said = waits(&page, "main", at(7));
    explain_waits(&mut said, &page, Some(&runner(false)), at(7));
    let told = stalls(&page, &said, &[], at(7));
    assert_eq!(told.len(), 1);
    assert_eq!(told[0].id, "q1");
    assert_eq!(
        told[0].line,
        "q1 has been next in line for 7 min and no run started: no runner is alive: \
         aura-queue-8ca3 is unreachable: merges wait, last answered at 22:15 UTC (connection \
         refused)"
    );
    let later = stalls(&page, &said, &[], at(9));
    assert_eq!(later[0].key, told[0].key, "the same spell, told once");
}

#[test]
fn a_quiet_land_step_is_told_with_what_it_waits_on() {
    let mut state = QueueState {
        entries: page(&["aura/a"]).entries,
        ..QueueState::default()
    };
    state.claim_next(at(0));
    let page = QueuePage {
        entries: state.entries,
        ..QueuePage::default()
    };
    let now = at(20).timestamp();
    let view = MergeLiveView {
        id: "q1".to_string(),
        running: true,
        started: Some(at(0).timestamp()),
        heard: Some(at(13).timestamp()),
        stages: vec![StageView {
            stage: "land".to_string(),
            started: Some(at(12).timestamp()),
            ..StageView::default()
        }],
        pulse: Some(PulseView {
            at: now - 5,
            every: 15,
            check: None,
            waiting: Some(WaitingView {
                what: "GitHub check cargo test on PR #889".to_string(),
                since: at(13).timestamp(),
            }),
        }),
        ..MergeLiveView::default()
    };
    let said = waits(&page, "main", at(20));
    let told = stalls(&page, &said, std::slice::from_ref(&view), at(20));
    assert_eq!(
        told,
        [Stall {
            id: "q1".to_string(),
            key: "quiet 1 land step".to_string(),
            line: "q1's land step went quiet: quiet 7 min, waiting 7 min on GitHub check \
                   cargo test on PR #889"
                .to_string(),
        }]
    );
    let early = stalls(&page, &said, &[view], at(16));
    assert_eq!(early, [], "quiet only 3 min");
}
