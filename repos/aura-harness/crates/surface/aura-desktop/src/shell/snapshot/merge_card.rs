//! The pointer on a merge's title in a channel's QUEUE, or on a landed
//! merge's name in its HISTORY, underlines it and opens the merge's
//! hover card: drawn by the terminal UI over the chat in the member
//! card's popup, painted from the grid with the popup's hosted edge, and
//! gone once the pointer leaves the title.

use super::panel_docs::{find_text, point_of};
use super::panel_rest::{open, open_channel};
use super::panels::same_both_ways;
use crate::shell::tests::{stage, Stage};
use aura_ui::events::{
    ChannelCommand, EntryCommitView, MergeEntryView, MergeQueueView, MergeStateView, UiCommand,
};
use aura_ui::popup::PopupEdge;
use aura_ui_terminal::{PaneTab, SidePanelTab};
use ratatui::style::Modifier;

const QUEUE: PaneTab = PaneTab::Side(SidePanelTab::ChannelQueue);
const HISTORY: PaneTab = PaneTab::Side(SidePanelTab::ChannelHistory);

/// `#zode` open with one merge landed through PR #844, two commits.
fn landed(h: &mut Stage) {
    open_channel(h);
    let entry = MergeEntryView {
        id: "q1383".into(),
        branch: "aura/retry-cleanup-rus655".into(),
        head: "39b3d424".into(),
        agent: Some("RUS655".into()),
        state: MergeStateView::Merged,
        queued_at: "2025-11-11T12:00:00Z".into(),
        started_at: Some("2025-11-11T12:04:00Z".into()),
        finished_at: Some("2025-11-11T12:13:00Z".into()),
        merged: Some("c9827ec7".into()),
        pr: Some("https://github.com/o/r/pull/844".into()),
        tested_on: Some("aura-queue-8ca31cee".into()),
        commits: vec![
            EntryCommitView {
                sha: "39b3d424".into(),
                subject: "Retry archive of finished members".into(),
            },
            EntryCommitView {
                sha: "40144964".into(),
                subject: "Keep untracked plan files distinct".into(),
            },
        ],
        commit_count: 2,
        ..MergeEntryView::default()
    };
    h.apply([UiCommand::Channel(ChannelCommand::SetMergeQueue {
        channel_id: "c1".into(),
        queue: MergeQueueView {
            target: "main".into(),
            entries: vec![entry],
            ..MergeQueueView::default()
        },
    })]);
}

/// Whether the window shows `text` along a row of the grid.
fn grid_says(h: &Stage, text: &str) -> bool {
    (0..h.shell.rows).any(|y| {
        let line: String = h
            .shell
            .shown_row(y)
            .iter()
            .map(|cell| cell.symbol())
            .collect();
        line.contains(text)
    })
}

fn card_open(h: &Stage) -> bool {
    grid_says(h, "Commits · 2")
}

/// Whether each cell of `text`, where the window shows it first, is
/// underlined.
fn underlined(h: &Stage, text: &str) -> bool {
    let (x, y) = find_text(h, text).unwrap_or_else(|| panic!("no {text:?} on screen"));
    let row = h.shell.shown_row(u16::try_from(y).unwrap_or(u16::MAX));
    (x..x + text.chars().count()).all(|x| row[x].modifier.contains(Modifier::UNDERLINED))
}

fn hover(h: &mut Stage, text: &str) {
    h.shell.pointer_moved(point_of(h, text));
    h.shell.frame(h.now);
}

#[test]
fn the_pointer_on_a_queue_title_underlines_it_and_opens_the_merge_card() {
    let mut h = stage();
    super::fixtures::seed(&mut h);
    landed(&mut h);
    open(&mut h, QUEUE);
    assert!(!card_open(&h), "closed at rest");
    assert!(!underlined(&h, "retry-cleanup-rus655"), "plain at rest");

    hover(&mut h, "retry-cleanup-rus655");
    assert!(card_open(&h), "the card opened");
    assert!(
        underlined(&h, "retry-cleanup-rus655"),
        "the title underlines"
    );
    for text in [
        "q1383 retry-cleanup-rus655",
        "39b3d424 Retry archive of finished members",
        "PR       #844",
        "Tested   waited 4 min · ran 9 min",
        "Merge    c9827ec7",
        "Runner   aura-queue-8ca31cee",
    ] {
        assert!(grid_says(&h, text), "no {text:?} in the card");
    }
    assert!(
        grid_says(&h, PopupEdge::TopLeft.hosted()),
        "the popup's edge"
    );
    same_both_ways("channel-queue-merge-card", &mut h);

    hover(&mut h, "q1383 · landed");
    assert!(!card_open(&h), "gone off the title");
    h.shell.pointer_left();
    h.shell.frame(h.now);
    assert!(!card_open(&h));
}

#[test]
fn the_pointer_on_a_landed_merge_in_history_opens_the_same_card() {
    let mut h = stage();
    super::fixtures::seed(&mut h);
    landed(&mut h);
    open(&mut h, HISTORY);
    assert!(!card_open(&h), "closed at rest");
    hover(&mut h, "Landed aura/retry");
    assert!(card_open(&h), "the card opened");
    assert!(grid_says(&h, "q1383 retry-cleanup-rus655"));
    same_both_ways("channel-history-merge-card", &mut h);
}
