//! What each of the open channel's five tabs draws, in the bar's order:
//! MEMBERS its members, QUEUE its merges, TASKS the project's plans, INFO
//! the channel's description and HISTORY the user's messages and the
//! merges that landed, newest first.

use super::channel_tasks::channel_tasks_app;
use super::*;
use crate::app::{PaneTab, SidePanelTab};
use crate::events::{
    ChannelCommand, ChannelPostAuthor, ChannelPostView, MergeEntryView, MergeQueueView,
    MergeStateView, UiCommand,
};
use crate::wall_clock::{local_ms, local_rfc3339};
use crossterm::event::{MouseButton, MouseEventKind};

/// A merge of `#zode`'s queue, `state`, finished at `finished_at`
/// (local time).
fn merge(id: &str, branch: &str, state: MergeStateView, finished_at: String) -> MergeEntryView {
    MergeEntryView {
        id: id.to_string(),
        branch: branch.to_string(),
        agent: Some("RUS3".to_string()),
        state,
        queued_at: local_rfc3339(2024, 1, 2, (12, 0, 0)),
        finished_at: Some(finished_at),
        ..MergeEntryView::default()
    }
}

/// [`channel_tasks_app`] with a message the user posted, a merge that
/// landed after it and one that failed.
fn busy_channel_app() -> crate::App {
    let mut app = channel_tasks_app();
    app.process_command(UiCommand::Channel(ChannelCommand::SetPosts {
        channel_id: "c1".to_string(),
        posts: vec![ChannelPostView {
            seq: 1,
            author: ChannelPostAuthor::User,
            text: "Kick off the footer work".to_string(),
            at_ms: local_ms(2024, 1, 2, (12, 53, 20)),
            ..ChannelPostView::default()
        }],
    }));
    app.process_command(UiCommand::Channel(ChannelCommand::SetMergeQueue {
        channel_id: "c1".to_string(),
        queue: MergeQueueView {
            target: "main".to_string(),
            entries: vec![
                merge(
                    "q2",
                    "broken-branch",
                    MergeStateView::Failed,
                    local_rfc3339(2024, 1, 2, (13, 40, 0)),
                ),
                merge(
                    "q1",
                    "fix-parser",
                    MergeStateView::Merged,
                    local_rfc3339(2024, 1, 2, (13, 30, 0)),
                ),
            ],
            ..MergeQueueView::default()
        },
    }));
    app
}

/// The side panel's column of the screen drawn on `tab`, from its tab
/// bar's left frame.
fn panel_on(app: &mut crate::App, tab: SidePanelTab) -> Vec<String> {
    app.select_pane_tab(PaneTab::Side(tab));
    assert_eq!(app.side_tab(), tab);
    let rows = render_rows_sized(app, 160, 50);
    let (bar, _) = header_bar(&rows, "QUEUE");
    let at = char_column(&rows[bar], "QUEUE").saturating_sub(10);
    rows.iter()
        .map(|row| row.chars().skip(at).collect())
        .collect()
}

#[test]
fn test_each_channel_tab_draws_its_own_section() {
    let mut app = busy_channel_app();
    let sections = [
        (SidePanelTab::ChannelMembers, "subagent"),
        (SidePanelTab::ChannelQueue, "Merges into main"),
        (SidePanelTab::Tasks, "Write the login handler"),
        (SidePanelTab::ChannelInfo, "Ship it"),
        (SidePanelTab::ChannelHistory, "Landed fix-parser"),
    ];
    assert_eq!(
        sections.map(|(tab, _)| tab),
        SidePanelTab::tabs(true),
        "in the bar's order"
    );
    for (tab, shows) in sections {
        let panel = panel_on(&mut app, tab).join("\n");
        assert!(panel.contains(shows), "{tab:?} shows {shows:?}:\n{panel}");
        for (other, theirs) in sections.iter().filter(|(other, _)| *other != tab) {
            assert!(
                !panel.contains(theirs),
                "{tab:?} shows {other:?}'s {theirs:?}:\n{panel}"
            );
        }
    }
}

#[test]
fn test_history_lists_a_landed_merge_above_older_messages_with_its_target() {
    let mut app = busy_channel_app();
    let rows = panel_on(&mut app, SidePanelTab::ChannelHistory);
    let landed = line_with(&rows, "Landed fix-parser");
    let message = line_with(&rows, "Kick off the footer work");
    assert!(landed < message, "newest first:\n{}", rows.join("\n"));
    // Where it went, cut to the panel's width: `13:30 · merged into
    // main · RUS3` in full where it fits.
    assert!(
        rows[landed + 1].contains("13:30 · merged into"),
        "{}",
        rows[landed + 1]
    );
    assert!(
        !rows.iter().any(|row| row.contains("broken-branch")),
        "a failed merge is QUEUE's alone"
    );
}

#[test]
fn test_picking_a_landed_merge_opens_its_entry() {
    let mut app = busy_channel_app();
    app.select_pane_tab(PaneTab::Side(SidePanelTab::ChannelHistory));
    let rows = render_rows_sized(&mut app, 160, 50);
    let y = line_with(&rows, "Landed fix-parser");
    let x = char_column(&rows[y], "Landed fix-parser");
    let at = |n: usize| u16::try_from(n).unwrap();
    mouse_at(
        &mut app,
        MouseEventKind::Down(MouseButton::Left),
        (at(x + 1), at(y)),
    );
    mouse_at(
        &mut app,
        MouseEventKind::Up(MouseButton::Left),
        (at(x + 1), at(y)),
    );
    let panel = app.merge_entry_panel().expect("the entry is open");
    assert_eq!(panel.entry_id, "q1");
}
