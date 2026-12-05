//! MEMBERS with more members at work than its panel shows: folding ACTIVE
//! brings ARCHIVED up from off screen, and opening it pushes ARCHIVED back
//! off. No row under ACTIVE is on screen both before and after the click,
//! so what was there and what comes are both drawn moving, and neither
//! appears or goes in one frame.

use super::fold_motion::{channel_stage, fold_at, label_cell, painted, pane_area};
use super::support::cell_point;
use super::*;
use aura_ui::design::FOLD;
use aura_ui::events::{AgentSummary, ChannelSummary};
use aura_ui_terminal::SidePanelTab;

/// A member of the channel, at work or archived today.
fn member(id: &str, archived: bool) -> AgentSummary {
    AgentSummary {
        id: id.to_string(),
        name: format!("Agent {id}"),
        zns_id: format!("0://terminal/{id}"),
        title: Some(format!("Task of {id}")),
        archived_at_ms: archived.then(aura_core_types::time::now_ms),
        ..AgentSummary::default()
    }
}

/// A channel with `active` members at work and `archived` archived.
fn crowded(active: usize, archived: usize) -> ChannelSummary {
    ChannelSummary {
        id: "c1".into(),
        slug: "zode".into(),
        coordinator_id: "m0".into(),
        members: (0..active)
            .map(|n| member(&format!("m{n}"), false))
            .collect(),
        archived_members: (0..archived)
            .map(|n| member(&format!("x{n}"), true))
            .collect(),
        ..ChannelSummary::default()
    }
}

/// Click `label` on the side panel and check its rows move smoothly.
fn folds_smoothly(stage: &mut Stage, label: &str) {
    let area = pane_area(stage, Pane::Side);
    let at = label_cell(stage, label);
    fold_at(stage, at, area).assert_smooth(label);
}

#[test]
fn active_folds_and_opens_smoothly_when_its_members_run_past_the_panel() {
    let mut stage = channel_stage(SidePanelTab::ChannelMembers, crowded(30, 3));
    assert!(
        !stage.shell.text().contains("ARCHIVED"),
        "ACTIVE's members fill the panel"
    );
    folds_smoothly(&mut stage, "ACTIVE");
    assert!(stage.shell.text().contains("ARCHIVED"), "ARCHIVED came up");
    folds_smoothly(&mut stage, "ARCHIVED");
    folds_smoothly(&mut stage, "ACTIVE");
    folds_smoothly(&mut stage, "ACTIVE");
}

#[test]
fn active_opens_smoothly_after_a_member_joined_while_it_was_folded() {
    let mut stage = channel_stage(SidePanelTab::ChannelMembers, crowded(30, 3));
    folds_smoothly(&mut stage, "ACTIVE");
    stage
        .shell
        .commands([UiCommand::SetChannels(vec![crowded(31, 3)])]);
    stage.draw();
    folds_smoothly(&mut stage, "ACTIVE");
}

#[test]
fn active_turned_back_part_way_goes_back_from_where_it_got_to() {
    let mut stage = channel_stage(SidePanelTab::ChannelMembers, crowded(30, 3));
    let area = pane_area(&stage, Pane::Side);
    let at = label_cell(&stage, "ACTIVE");
    stage.shell.pointer_moved(cell_point(&stage, at.x, at.y));
    stage.draw();
    let click = |stage: &mut Stage| {
        stage.shell.button(MouseButton::Left, true, stage.now);
        stage.shell.button(MouseButton::Left, false, stage.now);
        stage.draw();
    };
    click(&mut stage);
    stage.now += FOLD / 3;
    stage.draw();
    let part_way = painted(&stage, area, 0);
    click(&mut stage);
    let turned = painted(&stage, area, 0);
    let near = part_way.len() == turned.len()
        && part_way
            .iter()
            .zip(&turned)
            .all(|(a, b)| a.abs_diff(*b) <= 1);
    assert!(
        near,
        "jumped as it was turned back\n{part_way:?}\n{turned:?}"
    );
    stage.now += FOLD;
    stage.draw();
    assert!(
        stage.shell.pointer.turning.motion().is_none(),
        "settled within FOLD"
    );
}
