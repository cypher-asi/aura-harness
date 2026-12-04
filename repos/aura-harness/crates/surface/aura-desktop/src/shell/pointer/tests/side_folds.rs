//! Every collapsible header on the side panel opens and closes with the
//! one fold motion (`aura_ui::design::FOLD`, eased by
//! `design::fold_progress`): MEMBERS' ACTIVE and ARCHIVED, an archived
//! day, and INFO's sections.

use super::support::{click_on, row_of};
use super::*;
use aura_ui::design::{fold_progress, FOLD};
use aura_ui::events::{AgentSummary, ChannelSummary};
use aura_ui_terminal::{AgentsTab, SidePanelTab};

/// A member of the channel, at work or archived `archived_at_ms`.
fn member(id: &str, archived_at_ms: Option<u64>) -> AgentSummary {
    AgentSummary {
        id: id.to_string(),
        name: format!("Agent {id}"),
        zns_id: format!("0://terminal/{id}"),
        title: Some(format!("Task of {id}")),
        archived_at_ms,
        ..AgentSummary::default()
    }
}

/// A channel with two members at work and `archived` archived today.
fn channel(archived: usize) -> ChannelSummary {
    let today = aura_core_types::time::now_ms();
    ChannelSummary {
        id: "c1".into(),
        slug: "zode".into(),
        coordinator_id: "m1".into(),
        members: vec![member("m1", None), member("m2", None)],
        archived_members: (0..archived)
            .map(|n| member(&format!("x{n}"), Some(today)))
            .collect(),
        ..ChannelSummary::default()
    }
}

/// `channel`, open, its side panel on `tab`.
fn channel_stage(tab: SidePanelTab, channel: ChannelSummary) -> Stage {
    let mut stage = stage();
    stage
        .shell
        .commands([UiCommand::SetChannels(vec![channel])]);
    let tui = &mut stage.shell.tabs.front_mut().tui;
    tui.select_pane_tab(PaneTab::Agents(AgentsTab::Channels));
    stage.draw();
    click_on(&mut stage, "zode");
    let tui = &mut stage.shell.tabs.front_mut().tui;
    tui.select_pane_tab(PaneTab::Side(tab));
    stage.draw();
    stage
}

/// Click the heading reading `label` and check its list moves with the
/// one fold motion, then settles.
fn folds_smoothly(stage: &mut Stage, label: &str) {
    let row = row_of(stage, label);
    let text = stage.shell.text();
    let line = text.lines().nth(usize::from(row)).unwrap_or_default();
    let at = line.rfind(label).map(|byte| line[..byte].chars().count());
    let col = u16::try_from(at.expect(label)).unwrap();
    stage
        .shell
        .pointer_moved(super::support::cell_point(stage, col, row));
    stage.shell.button(MouseButton::Left, true, stage.now);
    stage.shell.button(MouseButton::Left, false, stage.now);
    stage.draw();
    let turning = &stage.shell.pointer.turning;
    assert!(turning.active(), "{label}: the fold starts moving");
    let started = stage.now;
    for ms in [25, 75] {
        let now = started + Duration::from_millis(ms);
        let fold = stage.shell.pointer.turning.list(now);
        let at = fold.unwrap_or_else(|| panic!("{label}: no list moving")).at;
        let want = fold_progress(Duration::from_millis(ms));
        assert!((at - want).abs() < 1e-4, "{label} {ms} ms: {at} vs {want}");
    }
    stage.now = started + FOLD;
    stage.draw();
    assert!(
        !stage.shell.pointer.turning.active(),
        "{label}: settled after FOLD"
    );
}

#[test]
fn members_active_archived_and_an_archived_day_fold_with_the_one_motion() {
    let mut stage = channel_stage(SidePanelTab::ChannelMembers, channel(2));
    // ARCHIVED starts folded: it opens, then its day folds and ACTIVE.
    for label in ["ARCHIVED", "TODAY", "ACTIVE", "ACTIVE", "TODAY", "ARCHIVED"] {
        folds_smoothly(&mut stage, label);
    }
}

#[test]
fn info_sections_fold_with_the_one_motion() {
    let mut stage = channel_stage(SidePanelTab::ChannelInfo, channel(2));
    for label in ["COORDINATOR", "COORDINATOR", "AGENTS RUN", "AGENTS RUN"] {
        folds_smoothly(&mut stage, label);
    }
}

#[test]
fn archived_opens_smoothly_when_it_holds_more_than_the_panel_shows() {
    let mut stage = channel_stage(SidePanelTab::ChannelMembers, channel(30));
    for label in ["ARCHIVED", "ARCHIVED", "ACTIVE", "ACTIVE"] {
        folds_smoothly(&mut stage, label);
    }
}

#[test]
fn archived_members_of_no_known_day_and_on_cloud_machines_open_smoothly() {
    let mut quirky = channel(3);
    for member in &mut quirky.archived_members {
        member.archived_at_ms = None;
        member.cloud_machine = true;
    }
    quirky.members[1].depth = 1;
    let mut stage = channel_stage(SidePanelTab::ChannelMembers, quirky);
    for label in ["ARCHIVED", "ARCHIVED"] {
        folds_smoothly(&mut stage, label);
    }
}
