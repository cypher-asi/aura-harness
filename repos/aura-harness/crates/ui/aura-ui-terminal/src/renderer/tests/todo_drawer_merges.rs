//! The merges of the to-do drawer: the merge queue's own work beside the
//! agents' items, owned by MQ, open while they wait or run and under the
//! history once they ended, each after the item shipped with its branch.

use super::channel_queue::{entry, send_queue, zode_queue};
use super::channels::channels_app;
use super::*;
use crate::events::{
    MergeEntryView, MergeLiveView, MergeQueueView, MergeStateView, StageView, TodoProof, TodoState,
    TodoView, UiCommand,
};

/// A time a minute ago, as the queue writes it.
pub(super) fn just_now() -> String {
    (chrono::Utc::now() - chrono::Duration::minutes(1))
        .format("%Y-%m-%dT%H:%M:%SZ")
        .to_string()
}

/// `id` of `branch` in `state`, pushed from `#zode`.
pub(super) fn ours(id: &str, branch: &str, state: MergeStateView) -> MergeEntryView {
    MergeEntryView {
        channel: Some("c1".to_string()),
        ..entry(id, branch, state)
    }
}

/// `#zode`'s queue at `now` (Unix seconds), newest first: `q9` waiting
/// second in line, `q3` under test, `q1` landed a minute ago and `q0` a
/// year ago, and `q7` pushed from another channel.
fn drawer_queue(now: i64) -> MergeQueueView {
    let landed = |id: &str, branch: &str, at: String| MergeEntryView {
        finished_at: Some(at),
        merged: Some("9f8e7d6".to_string()),
        ..ours(id, branch, MergeStateView::Merged)
    };
    MergeQueueView {
        entries: vec![
            ours("q9", "feat/tokens", MergeStateView::Queued),
            entry("q7", "feat/other", MergeStateView::Running),
            ours("q3", "feat/lexer", MergeStateView::Running),
            landed("q1", "docs/readme", just_now()),
            landed("q0", "docs/old", "2024-11-27T20:44:00Z".to_string()),
        ],
        live: vec![
            MergeLiveView {
                id: "q3".to_string(),
                running: true,
                started: Some(now - 240),
                stages: vec![StageView {
                    stage: "test".to_string(),
                    started: Some(now - 60),
                    ..StageView::default()
                }],
                tests: Some((812, 2115)),
                heard: Some(now),
                ..MergeLiveView::default()
            },
            MergeLiveView {
                id: "q9".to_string(),
                place: Some(2),
                starts: Some(now + 14 * 60),
                ..MergeLiveView::default()
            },
        ],
        ..zode_queue()
    }
}

fn shipped(content: &str, branch: &str) -> TodoView {
    TodoView {
        proof: Some(TodoProof::Shipped {
            branches: vec![branch.to_string()],
        }),
        ..todo(content, TodoState::Completed)
    }
}

/// `#zode`'s coordinator chat with its queue and its items: one still to
/// do, and two shipped, the readme before the lexer. Its clock is pinned
/// to the queue's `now`, so each frame reads `~14 min` and `4m` however
/// long the test takes.
pub(super) fn drawer_app() -> crate::App {
    let mut app = channels_app();
    let now = chrono::Utc::now().timestamp();
    app.pin_clock(now);
    app.process_command(UiCommand::SetActiveAgent("co".to_string()));
    app.process_command(UiCommand::ForAgent {
        agent_id: "co".to_string(),
        command: Box::new(UiCommand::SetTodos(vec![
            shipped("Write the readme", "docs/readme"),
            shipped("Write the lexer", "feat/lexer"),
            todo("Wire the tokens", TodoState::Pending),
        ])),
    });
    send_queue(&mut app, drawer_queue(now));
    app
}

fn find(rows: &[String], needle: &str) -> usize {
    rows.iter()
        .position(|row| row.contains(needle))
        .unwrap_or_else(|| panic!("no {needle:?} in:\n{}", rows.join("\n")))
}

#[test]
fn test_the_channels_open_merges_follow_its_items_with_how_each_stands() {
    let mut app = drawer_app();
    let rows = render_rows_sized(&mut app, 160, 40);
    let screen = rows.join("\n");
    let header = find(&rows, "0 active · 1 ready · 2 in queue · 3 done");
    let item = find(&rows, "Wire the tokens");
    let lexer = find(&rows, "Land lexer (q3)");
    let tokens = find(&rows, "Land tokens (q9)");
    assert!(header < item && item < lexer && lexer < tokens, "{screen}");
    assert!(
        rows[lexer + 1].contains("MQ · test 812/2115 · 4m"),
        "{screen}"
    );
    assert!(
        rows[tokens + 1].contains("MQ · #2 in line · ~14 min"),
        "{screen}"
    );
    assert!(!screen.contains("(q7)"), "another channel's: {screen}");
    assert!(!screen.contains("readme (q1)"), "ended: {screen}");
    find(&rows, "Finished to-dos  3");
}

#[test]
fn test_an_ended_merge_sits_in_the_history_after_the_item_it_lands() {
    let mut app = drawer_app();
    let _ = app.toggle_todo_history();
    assert!(app.todo_history_open());
    app.toggle_todo_maximized();
    let rows = render_rows_sized(&mut app, 160, 40);
    let screen = rows.join("\n");
    let readme = find(&rows, "Write the readme");
    let landed = find(&rows, "Land readme (q1)");
    let lexer = find(&rows, "Write the lexer");
    assert_eq!(landed, readme + 2, "{screen}");
    assert!(landed < lexer, "{screen}");
    assert!(rows[landed + 1].contains("MQ · landed 9f8e7d6"), "{screen}");
    assert!(!screen.contains("(q0)"), "a year ago: {screen}");
}

#[test]
fn test_a_members_chat_lists_the_merges_it_pushed() {
    let mut app = channels_app();
    let mut channels = app.channels().to_vec();
    channels[0].members[1].code = Some("WK7".to_string());
    app.process_command(UiCommand::SetChannels(channels));
    app.process_command(UiCommand::SetActiveAgent("wk".to_string()));
    let now = chrono::Utc::now().timestamp();
    app.pin_clock(now);
    let mut queue = drawer_queue(now);
    queue.entries[2].agent = Some("WK7".to_string());
    send_queue(&mut app, queue);
    let rows = render_rows_sized(&mut app, 160, 40);
    let screen = rows.join("\n");
    find(&rows, "0 active · 1 in queue");
    find(&rows, "Land lexer (q3)");
    assert!(!screen.contains("(q9)"), "pushed by RE36: {screen}");
}

#[test]
fn test_a_silent_run_and_a_parked_merge_say_why() {
    let mut app = drawer_app();
    let now = app.unix_now();
    let mut queue = drawer_queue(now);
    queue.live[0].heard = Some(now - 12 * 60);
    queue.entries[0] = MergeEntryView {
        state: MergeStateView::Queued,
        parked: true,
        detail: Some("main is broken\nmore".to_string()),
        ..queue.entries[0].clone()
    };
    send_queue(&mut app, queue);
    let rows = render_rows_sized(&mut app, 160, 40);
    let lexer = find(&rows, "Land lexer (q3)");
    assert!(
        rows[lexer + 1].contains("MQ · no word for 12 min"),
        "{}",
        rows[lexer + 1]
    );
    let tokens = find(&rows, "Land tokens (q9)");
    assert!(
        rows[tokens + 1].contains("MQ · parked: main is broken"),
        "{}",
        rows[tokens + 1]
    );
}

#[test]
fn test_clicking_a_merge_opens_the_runner_panel_at_its_run() {
    use crossterm::event::{MouseButton, MouseEventKind};
    let mut app = drawer_app();
    let rows = render_rows_sized(&mut app, 160, 40);
    let y = find(&rows, "Land lexer (q3)");
    let x = rows[y]
        .find("Land lexer")
        .map_or(0, |at| rows[y][..at].chars().count());
    let at = (u16::try_from(x).unwrap_or(0), u16::try_from(y).unwrap_or(0));
    mouse_at(&mut app, MouseEventKind::Down(MouseButton::Left), at);
    assert!(app.runner_panel().is_none(), "a drag may still follow");
    mouse_at(&mut app, MouseEventKind::Up(MouseButton::Left), at);
    let panel = app.runner_panel().map(|panel| panel.focus.clone());
    assert_eq!(panel, Some(Some("q3".to_string())));
    let rows = render_rows_sized(&mut app, 160, 40);
    find(&rows, "MERGE RUNNER");
}
