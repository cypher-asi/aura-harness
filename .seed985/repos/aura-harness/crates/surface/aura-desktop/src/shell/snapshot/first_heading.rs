//! The first heading of every channel tab is painted on the same pixels:
//! MEMBERS' ACTIVE, QUEUE's and TASKS' first day, INFO's CHANNEL and
//! HISTORY's first day each start on the body's first row and lead their band a
//! single-line row tall, whatever the rows under them, so switching tabs
//! leaves it where it was.

use super::panel_rest::{open, open_channel};
use super::panels::band_of;
use crate::shell::tests::{stage, Stage};
use aura_ui::events::{
    ChannelCommand, ChannelPostAuthor, ChannelPostView, MergeEntryView, MergeQueueView,
    MergeStateView, PlanView, UiCommand,
};
use aura_ui_terminal::{PaneTab, SidePanelTab};

/// The channel open with something in each of its tabs, all from today.
fn busy_channel() -> Stage {
    let mut h = stage();
    super::fixtures::seed(&mut h);
    open_channel(&mut h);
    let now = chrono::Utc::now();
    let now_ms = u64::try_from(now.timestamp_millis()).unwrap_or(0);
    h.apply([
        UiCommand::SetPlans(vec![PlanView {
            step: None,
            path: ".aura/plans/auth.plan.md".into(),
            name: "Auth rework".into(),
            todos: Vec::new(),
            changed_ms: Some(now_ms),
            stage: None,
        }]),
        UiCommand::Channel(ChannelCommand::SetPosts {
            channel_id: "c1".into(),
            posts: vec![ChannelPostView {
                seq: 1,
                author: ChannelPostAuthor::User,
                text: "Kick off the footer work".into(),
                at_ms: now_ms,
                ..ChannelPostView::default()
            }],
        }),
        UiCommand::Channel(ChannelCommand::SetMergeQueue {
            channel_id: "c1".into(),
            queue: MergeQueueView {
                target: "main".into(),
                entries: vec![MergeEntryView {
                    id: "q1".into(),
                    branch: "fix-parser".into(),
                    state: MergeStateView::Merged,
                    queued_at: now.to_rfc3339(),
                    ..MergeEntryView::default()
                }],
                ..MergeQueueView::default()
            },
        }),
    ]);
    h
}

/// Where `tab`'s first row is painted: its grid row and its top and
/// bottom in pixels below that row's top.
fn first_row(h: &mut Stage, tab: SidePanelTab) -> (u16, f32, f32) {
    open(h, PaneTab::Side(tab));
    let tui = &h.shell.tabs.front().tui;
    let view = (tui.pane_views().iter())
        .filter(|view| view.tab == PaneTab::Side(tab))
        .min_by_key(|view| view.rows.y)
        .unwrap_or_else(|| panic!("{tab:?} is not drawn from a view"));
    let band = band_of(tui.list_bands(), view).unwrap_or_else(|| panic!("{tab:?}: no band"));
    assert_eq!(
        band.heads.first(),
        Some(&0),
        "{tab:?} starts with a heading"
    );
    let grid = (h.shell.cells.as_slice(), usize::from(h.shell.cols));
    let (top, bottom) = crate::paint::band_row_span(band, h.shell.metrics, grid, 0);
    (band.rows.start, top, bottom)
}

#[test]
fn every_channel_tabs_first_heading_is_painted_on_the_same_pixels() {
    let mut h = busy_channel();
    let tall = f32::from(h.shell.metrics.list_pitch().tall(1));
    let (row, top, bottom) = first_row(&mut h, SidePanelTab::ChannelMembers);
    assert!((bottom - top - tall).abs() < 0.01, "{top}..{bottom}");
    for tab in [
        SidePanelTab::ChannelQueue,
        SidePanelTab::Tasks,
        SidePanelTab::ChannelInfo,
        SidePanelTab::ChannelHistory,
    ] {
        let (at, from, to) = first_row(&mut h, tab);
        assert_eq!(at, row, "{tab:?} on MEMBERS' row");
        assert!(
            (from - top).abs() < 0.01 && (to - bottom).abs() < 0.01,
            "{tab:?}: {from}..{to}, MEMBERS {top}..{bottom}"
        );
    }
}
