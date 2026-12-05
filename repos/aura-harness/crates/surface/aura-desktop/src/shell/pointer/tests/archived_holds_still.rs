//! Opening MEMBERS' ARCHIVED, and closing it again, leaves everything
//! above the header on the pixels it was painted on: ACTIVE, the members
//! at work and the header itself. Whether the archived list fits or is
//! long enough for the panel's scrollbar, the day headings it brings in
//! below never move a row above it.

use super::fold_motion::{channel, channel_stage, label_cell, painted, pane_area};
use super::*;
use aura_ui::design::FOLD;
use aura_ui_terminal::SidePanelTab;

/// The tops of the glyphs painted on the side panel, from the top down,
/// once any fold has settled.
fn settled_tops(stage: &mut Stage) -> Vec<i32> {
    stage.now += FOLD * 2;
    stage.draw();
    painted(stage, pane_area(stage, Pane::Side), 0)
}

/// Click the ARCHIVED header and let the fold settle.
fn click_archived(stage: &mut Stage) {
    let at = label_cell(stage, "ARCHIVED");
    super::support::click_at(stage, at);
}

#[test]
fn rows_above_archived_stay_put_as_it_opens_and_closes() {
    // 30 archived, each a day apart, overflow the panel: the scrollbar
    // shows as ARCHIVED opens and goes as it closes.
    for archived in [1, 3, 30] {
        let mut stage = channel_stage(SidePanelTab::ChannelMembers, channel(archived));
        // Folded, ARCHIVED is the list's last row: everything painted is
        // above it or on it.
        let folded = settled_tops(&mut stage);
        assert!(folded.len() >= 4, "{archived}: {folded:?}");
        click_archived(&mut stage);
        let opened = settled_tops(&mut stage);
        assert!(opened.len() > folded.len(), "{archived}: ARCHIVED opened");
        assert_eq!(
            opened[..folded.len()],
            folded[..],
            "{archived} archived: opening moved the rows above"
        );
        click_archived(&mut stage);
        let closed = settled_tops(&mut stage);
        assert_eq!(closed, folded, "{archived} archived: closing moved them");
    }
}
