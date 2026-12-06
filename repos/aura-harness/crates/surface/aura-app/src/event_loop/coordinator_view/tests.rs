//! The coordinator's views: `queue_status` reads what the QUEUE tab
//! shows, filters and cuts it; `channel_tasks` lists the drawer's tasks
//! and the members' stages; landings, failures and parks reach each
//! coordinator once.

use super::notify::{notice_text, outcome_line, Notes};
use super::queue::{queue_status, QueueQuery};
use super::tasks::{channel_tasks, MemberStage};
use crate::event_loop::factory::Stage;
use aura_core_types::AgentId;
use aura_exec_merge_queue::{
    Failure, FailureKind, MergeEntry, MergeRequest, Origin, PrRef, QueuePage, QueueState,
    QueuedPush, RunOutcome,
};
use aura_ui::events::{TaskState, TaskView, TodoState, TodoView};
use chrono::{DateTime, TimeZone, Utc};
use std::path::Path;

fn at(seconds: i64) -> DateTime<Utc> {
    Utc.timestamp_opt(1_700_000_000 + seconds, 0)
        .single()
        .unwrap_or_default()
}

fn request(branch: &str, who: &str) -> MergeRequest {
    MergeRequest {
        push: QueuedPush {
            branch: branch.to_string(),
            head: format!("{branch}-head"),
            remote: Some("origin".to_string()),
        },
        origin: Origin {
            agent_name: Some(who.to_string()),
            ..Origin::default()
        },
    }
}

/// A queue with one landed, one failed, one under test and one waiting
/// entry.
fn queue() -> QueueState {
    let mut state = QueueState::default();
    for (n, (branch, who)) in [
        ("aura/a-rus1", "RUS1"),
        ("aura/b-rus2", "RUS2"),
        ("aura/c-rus3", "RUS3"),
        ("aura/d-rus4", "RUS4"),
    ]
    .into_iter()
    .enumerate()
    {
        state.enqueue(
            request(branch, who),
            at(i64::try_from(n).unwrap_or_default()),
        );
    }
    let first = state
        .claim_next(at(10))
        .map_or_else(|| panic!("a"), |e| e.id);
    state.finish(
        &first,
        RunOutcome::Merged {
            merged: "1a2b3c4d5e6f".to_string(),
            note: "ok".to_string(),
            pr: Some(PrRef {
                number: 226,
                url: "https://github.com/o/r/pull/226".to_string(),
            }),
        },
        at(20),
    );
    let second = state
        .claim_next(at(30))
        .map_or_else(|| panic!("b"), |e| e.id);
    state.finish(
        &second,
        RunOutcome::Failed(Failure {
            tests: vec!["t1".into(), "t2".into(), "t3".into(), "t4".into()],
            excerpt: Some("x".repeat(1_000)),
            ..Failure::new(FailureKind::Check, "test `cargo test` ended with exit 101")
        }),
        at(40),
    );
    state.claim_next(at(50));
    state
}

fn page(state: &QueueState) -> QueuePage {
    QueuePage {
        entries: state.entries.clone(),
        older: 0,
        held: None,
        hold: None,
        paused: None,
        cleared: None,
    }
}

fn query(limit: usize) -> QueueQuery {
    QueueQuery {
        limit,
        ..QueueQuery::default()
    }
}

#[test]
fn queue_status_has_what_the_queue_tab_shows() {
    let state = queue();
    let status = queue_status("main", "aura-harness", &page(&state), &query(30), at(60));
    let tab = crate::event_loop::factory::view::queue_view("main", "/r", &state.entries, 0, None);
    let listed = status["entries"].as_array().cloned().unwrap_or_default();
    assert_eq!(listed.len(), tab.entries.len());
    for shown in &tab.entries {
        let ours = listed
            .iter()
            .find(|e| e["id"] == shown.id.as_str())
            .unwrap_or_else(|| panic!("{} listed", shown.id));
        assert_eq!(ours["branch"], shown.branch.as_str());
        assert_eq!(ours["owner"].as_str(), shown.agent.as_deref());
        let state = match shown.state {
            aura_ui::events::MergeStateView::Queued => "queued",
            aura_ui::events::MergeStateView::Running => "testing",
            aura_ui::events::MergeStateView::Merged => "landed",
            aura_ui::events::MergeStateView::Failed => "failed",
            aura_ui::events::MergeStateView::Superseded => "superseded",
        };
        assert_eq!(ours["state"], state);
    }
    let landed = &status["recent_landings"][0];
    assert_eq!(landed["pr"], 226);
    assert_eq!(landed["merged"], "1a2b3c4d");
    assert_eq!(
        status["testing"]["entries"].as_array().map(Vec::len),
        Some(1)
    );
    let failed = listed
        .iter()
        .find(|e| e["state"] == "failed")
        .cloned()
        .unwrap_or_default();
    assert_eq!(failed["failure"]["tests"].as_array().map(Vec::len), Some(3));
    assert_eq!(
        failed["failure"]["excerpt"].as_str().map(str::len),
        Some(400)
    );
}

#[test]
fn queue_status_says_how_long_an_entry_has_been_testing() {
    let state = queue();
    // The entry under test started at `at(50)`.
    let now = at(50 + 400 * 60);
    let status = queue_status("main", "r", &page(&state), &query(30), now);
    assert_eq!(status["testing"]["since"], at(50).to_rfc3339());
    assert_eq!(status["testing"]["minutes"], 400);
    let listed = status["entries"].as_array().cloned().unwrap_or_default();
    let testing = listed
        .iter()
        .find(|e| e["state"] == "testing")
        .cloned()
        .unwrap_or_default();
    assert_eq!(testing["testing_since"], at(50).to_rfc3339());
    assert_eq!(testing["testing_minutes"], 400);
    let waiting = listed
        .iter()
        .find(|e| e["state"] == "queued")
        .cloned()
        .unwrap_or_default();
    assert!(waiting["testing_minutes"].is_null());
    let testing_id = testing["id"].as_str().unwrap_or_default().to_string();
    assert_eq!(
        waiting["waiting_for"],
        format!("next, after {testing_id} finishes testing")
    );
    assert_eq!(testing["waiting_for"], "being built and tested here");
    let landed = listed
        .iter()
        .find(|e| e["state"] == "landed")
        .cloned()
        .unwrap_or_default();
    assert!(
        landed["waiting_for"].is_null(),
        "finished: waits for nothing"
    );
}

#[test]
fn queue_status_filters_by_state_and_time_and_cuts_to_the_limit() {
    let state = queue();
    let page = page(&state);
    let only = |q: QueueQuery| queue_status("main", "r", &page, &q, at(60));
    let failed = only(QueueQuery {
        state: Some("failed".into()),
        ..query(30)
    });
    assert_eq!(failed["entries"].as_array().map(Vec::len), Some(1));
    let cut = only(query(2));
    assert_eq!(cut["entries"].as_array().map(Vec::len), Some(2));
    assert_eq!(cut["more"], 2);
    let recent = only(QueueQuery {
        since: Some(at(35)),
        ..query(30)
    });
    let ids: Vec<String> = recent["entries"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|e| e["state"].as_str().unwrap_or_default().to_string())
        .collect();
    assert!(
        !ids.contains(&"landed".to_string()),
        "landed at 20, before 35: {ids:?}"
    );
    assert!(ids.contains(&"failed".to_string()), "{ids:?}");
}

#[test]
fn queue_status_reports_a_hold_made_by_hand() {
    let mut state = queue();
    let hold = aura_exec_merge_queue::QueueAction::Hold {
        reason: "fixing main".into(),
    };
    assert!(state.act(&hold, "COO2", at(70)).is_ok());
    let mut held = page(&state);
    held.paused.clone_from(&state.paused);

    let status = queue_status("main", "r", &held, &query(30), at(80));

    assert_eq!(status["held"], "held by COO2: fixing main");
    assert_eq!(status["paused"]["by"], "COO2");
    assert_eq!(status["paused"]["reason"], "fixing main");
    assert_eq!(status["paused"]["since"], at(70).to_rfc3339());
    let free = queue_status("main", "r", &page(&queue()), &query(30), at(80));
    assert!(free["held"].is_null() && free["paused"].is_null());
}

#[test]
fn channel_tasks_lists_the_drawer_and_each_members_stage() {
    let item = |state| TodoView {
        id: None,
        content: "x".into(),
        state,
        assignee: None,
        task: None,
        ready: false,
        proof: None,
    };
    let tasks = vec![TaskView {
        id: "t1".into(),
        title: "Improve the factory".into(),
        state: TaskState::Running,
        agent_id: "aa".into(),
        agent_name: "RUS207".into(),
        plan: Some(".aura/plans/p.plan.md".into()),
        builds: true,
        items: vec![item(TodoState::Completed), item(TodoState::Pending)],
        ..TaskView::default()
    }];
    let members = vec![
        MemberStage {
            agent: "aa".into(),
            name: "RUS207".into(),
            stage: Some(Stage::Building),
            plan: Some(".aura/plans/p.plan.md".into()),
            progress: None,
            work: None,
        },
        MemberStage {
            agent: "bb".into(),
            name: "RUS208".into(),
            stage: None,
            plan: None,
            progress: None,
            work: None,
        },
    ];
    let view = channel_tasks(&tasks, &members, 40);
    assert_eq!(view["tasks"][0]["title"], "Improve the factory");
    assert_eq!(view["tasks"][0]["done"], 1);
    assert_eq!(view["tasks"][0]["total"], 2);
    assert_eq!(view["members"][0]["stage"], "building");
    assert_eq!(view["members"][0]["progress"]["done"], 1);
    assert_eq!(view["members"][1]["stage"], "idle");
}

fn entry_of(state: &QueueState, outcome: &str) -> MergeEntry {
    state
        .entries
        .iter()
        .find(|e| super::queue::state_of(e) == outcome)
        .cloned()
        .unwrap_or_else(|| panic!("{outcome}"))
}

/// The entry under test lands; the waiting one parks behind a broken
/// main.
fn land_one_and_park_one(state: &mut QueueState) {
    let running = state
        .entries
        .iter()
        .find(|e| super::queue::state_of(e) == "testing")
        .map(|e| e.id.clone());
    if let Some(id) = running {
        state.finish(
            &id,
            RunOutcome::Merged {
                merged: "beefcafe00".into(),
                note: "ok".into(),
                pr: None,
            },
            at(60),
        );
    }
    if let Some(waiting) = state
        .entries
        .iter_mut()
        .find(|e| super::queue::state_of(e) == "queued")
    {
        waiting.parked_at = Some("t1".into());
        waiting.detail = Some("waiting: main is broken".into());
    }
}

#[test]
fn landings_failures_and_parks_reach_each_coordinator_once() {
    let mut state = queue();
    let coordinator = AgentId::new([7; 32]);
    let notes = Notes::default();
    let common = Path::new("/repo/.git");
    // The first look learns the queue's past without telling it.
    assert!(!notes.look(common, &state.entries, &[coordinator]));
    assert!(notes.take().is_empty());

    land_one_and_park_one(&mut state);
    assert!(
        notes.look(common, &state.entries, &[coordinator]),
        "a notice to schedule"
    );
    assert!(
        !notes.look(common, &state.entries, &[coordinator]),
        "seen again: nothing new"
    );
    let told = notes.take();
    assert_eq!(told.len(), 1);
    let lines = &told[0].1;
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(
        lines
            .iter()
            .any(|l| l.contains("landed") && l.contains("beefcafe")),
        "{lines:?}"
    );
    assert!(
        lines
            .iter()
            .any(|l| l.contains("parked") && l.contains("main is broken")),
        "{lines:?}"
    );
    let (shown, prompt) = notice_text(lines);
    assert_eq!(shown, "Merge queue: 2 changes");
    assert!(prompt.contains("queue_status"));
    assert!(notes.take().is_empty(), "taken once");
}

#[test]
fn an_outcome_line_names_the_entry_pr_owner_and_why() {
    let state = queue();
    let (outcome, line) = outcome_line(&entry_of(&state, "landed")).unwrap_or_default();
    assert_eq!(outcome, "landed");
    assert!(
        line.contains("landed: #226 RUS1 aura/a-rus1 (merge 1a2b3c4d)"),
        "{line}"
    );
    let (_, failed) = outcome_line(&entry_of(&state, "failed")).unwrap_or_default();
    assert!(
        failed.contains("failed: RUS2 aura/b-rus2: test `cargo test`"),
        "{failed}"
    );
    assert!(outcome_line(&entry_of(&state, "queued")).is_none());
}

#[test]
fn a_landed_line_carries_the_marker_that_proves_its_todos_done() {
    let state = queue();
    let entry = entry_of(&state, "landed");
    let (_, line) = outcome_line(&entry).unwrap_or_default();
    let landings = aura_exec_tools::todo::queue_landings(&line);
    assert_eq!(
        landings,
        [(
            entry.branch.clone(),
            entry.merged.clone().unwrap_or_default()
        )]
    );
    let (shown, prompt) = notice_text(std::slice::from_ref(&line));
    assert!(!shown.contains("queue_landed"), "{shown}");
    assert!(prompt.contains("<queue_landed "), "{prompt}");
}

#[test]
fn the_coordinator_gets_the_notice_word_for_word() {
    let lines = [
        "q1 landed: #226 RUS1 aura/a-rus1 (merge 1a2b3c4d)\n\
         <queue_landed branch=\"aura/a-rus1\" merge=\"1a2b3c4d5e6f\"/>"
            .to_string(),
        "q2 failed: RUS2 aura/b-rus2: test `cargo test`".to_string(),
    ];
    let (_, prompt) = notice_text(&lines);
    assert_eq!(
        prompt,
        "Merge queue changes since the last notice:\n\
         - q1 landed: #226 RUS1 aura/a-rus1 (merge 1a2b3c4d)\n\
         <queue_landed branch=\"aura/a-rus1\" merge=\"1a2b3c4d5e6f\"/>\n\
         - q2 failed: RUS2 aura/b-rus2: test `cargo test`\n\
         \nUpdate your status from these if you track it; call queue_status for the whole \
         queue. Nothing here needs an answer."
    );
}

#[test]
fn the_chat_reads_the_notice_as_a_line_per_change() {
    let state = queue();
    let lines: Vec<String> = ["landed", "failed"]
        .into_iter()
        .filter_map(|outcome| outcome_line(&entry_of(&state, outcome)).map(|(_, line)| line))
        .collect();
    let (_, prompt) = notice_text(&lines);
    let told = format!("{}{prompt}", aura_ui::inbox::HARNESS_LABEL);
    let shown = aura_ui::notice::readable(&told).unwrap_or_default();
    assert_eq!(shown.len(), 2, "{shown:?}");
    assert!(shown[0].starts_with("Merge queue: ") && shown[0].contains("landed: #226 RUS1"));
    assert!(shown[1].contains("failed: RUS2 aura/b-rus2: test `cargo test`"));
    let all = shown.join("\n");
    assert!(
        !all.contains("queue_landed") && !all.contains("queue_status"),
        "{all}"
    );
}

#[test]
fn each_queue_action_tool_reads_its_arguments() {
    use super::actions::ActionKind;
    use aura_exec_merge_queue::QueueAction;
    let id = serde_json::json!({"id": " q7 "});
    for (kind, wanted) in [
        (ActionKind::Requeue, "requeue"),
        (ActionKind::Cancel, "cancel"),
        (ActionKind::Prioritize, "prioritize"),
        (ActionKind::Unpark, "unpark"),
    ] {
        let action = kind.action_for_test(&id).unwrap_or_else(|e| panic!("{e}"));
        let text = serde_json::to_value(&action).unwrap_or_default();
        assert_eq!(text["action"], wanted);
        assert_eq!(text["id"], "q7", "trimmed");
        assert!(
            kind.action_for_test(&serde_json::json!({})).is_err(),
            "{wanted} needs an id"
        );
    }
    let hold = ActionKind::Hold.action_for_test(&serde_json::json!({"reason": "fixing main"}));
    assert!(matches!(hold, Ok(QueueAction::Hold { reason }) if reason == "fixing main"));
    assert!(
        ActionKind::Hold
            .action_for_test(&serde_json::json!({}))
            .is_err(),
        "a hold says why"
    );
    assert_eq!(
        ActionKind::Resume.action_for_test(&serde_json::json!({})),
        Ok(QueueAction::Resume)
    );
    let names: Vec<&str> = ActionKind::ALL
        .iter()
        .map(|kind| kind.tool_name())
        .collect();
    for name in &names {
        assert!(
            crate::agent_definitions::COORDINATOR_TOOLS.contains(name),
            "{name} is a coordinator tool"
        );
    }
}

/// A cloud member has no task here: its progress is its plan's steps as
/// the hub followed them, still there once it shipped.
#[test]
fn channel_tasks_shows_a_cloud_members_plan_progress_without_a_task() {
    let members = [MemberStage {
        agent: "cc".into(),
        name: "RUS253".into(),
        stage: None,
        plan: Some(".aura/plans/bench.plan.md".into()),
        progress: Some((7, 7)),
        work: None,
    }];
    let view = channel_tasks(&[], &members, 40);
    assert_eq!(view["members"][0]["plan"], ".aura/plans/bench.plan.md");
    assert_eq!(view["members"][0]["progress"]["done"], 7);
    assert_eq!(view["members"][0]["progress"]["total"], 7);
}
