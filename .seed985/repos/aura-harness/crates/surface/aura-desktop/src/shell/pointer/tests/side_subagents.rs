//! A member's subagents show nested under it in MEMBERS while they
//! work and leave once the hub drops them, in the desktop as in the
//! terminal: the desktop draws the terminal's member rows.

use super::support::{click_on, row_of};
use super::*;
use aura_ui::events::{AgentSummary, ChannelSummary};
use aura_ui_terminal::{AgentsTab, SidePanelTab};

/// A member of the channel, `depth` levels under the one that spawned
/// it, working on `title`.
fn member(id: &str, title: &str, depth: usize) -> AgentSummary {
    AgentSummary {
        id: id.to_string(),
        name: format!("Agent {id}"),
        zns_id: format!("0://terminal/{id}"),
        title: Some(title.to_string()),
        depth,
        running: depth > 0,
        ..AgentSummary::default()
    }
}

/// `#zode`: its coordinator, a member `m2` with `subagents` under it,
/// and a member `m3`.
fn channel(subagents: &[(&str, &str)]) -> ChannelSummary {
    let mut members = vec![member("m1", "Run the channel", 0)];
    members.push(member("m2", "Fix parser escapes", 0));
    members.extend(subagents.iter().map(|(id, task)| member(id, task, 1)));
    members.push(member("m3", "Polish the footer", 0));
    ChannelSummary {
        id: "c1".into(),
        slug: "zode".into(),
        coordinator_id: "m1".into(),
        members,
        ..ChannelSummary::default()
    }
}

/// `#zode` with `subagents`, open on MEMBERS.
fn members_stage(subagents: &[(&str, &str)]) -> Stage {
    let mut stage = stage();
    let channels = vec![channel(subagents)];
    stage.shell.commands([UiCommand::SetChannels(channels)]);
    let tui = &mut stage.shell.tabs.front_mut().tui;
    tui.select_pane_tab(PaneTab::Agents(AgentsTab::Channels));
    stage.draw();
    click_on(&mut stage, "zode");
    let tui = &mut stage.shell.tabs.front_mut().tui;
    tui.select_pane_tab(PaneTab::Side(SidePanelTab::ChannelMembers));
    stage.draw();
    stage
}

/// The hub's next list of `#zode`, with `subagents` now.
fn relist(stage: &mut Stage, subagents: &[(&str, &str)]) {
    let channels = vec![channel(subagents)];
    stage.shell.commands([UiCommand::SetChannels(channels)]);
    stage.draw();
}

/// The column `needle` starts at on grid row `row`.
fn column_of(stage: &Stage, row: u16, needle: &str) -> usize {
    let text = stage.shell.text();
    let line = text.lines().nth(usize::from(row)).unwrap_or_default();
    let byte = line
        .find(needle)
        .unwrap_or_else(|| panic!("{needle} on {line}"));
    line[..byte].chars().count()
}

#[test]
fn a_subagent_shows_nested_under_its_member_and_clears_once_it_finished() {
    let mut stage = members_stage(&[]);
    let member = row_of(&stage, "Fix parser escapes");
    assert!(!stage.shell.text().contains("Write the tests"));

    relist(
        &mut stage,
        &[("s1", "Write the tests"), ("s2", "Read the lexer")],
    );
    let first = row_of(&stage, "Write the tests");
    let second = row_of(&stage, "Read the lexer");
    assert_eq!(first, member + 2, "right under its member's two rows");
    assert_eq!(second, first + 2);
    assert!(row_of(&stage, "Polish the footer") > second);
    assert!(
        column_of(&stage, first, "Write the tests") > column_of(&stage, member, "Fix parser"),
        "indented under its member"
    );

    relist(&mut stage, &[]);
    let text = stage.shell.text();
    assert!(!text.contains("Write the tests") && !text.contains("Read the lexer"));
    assert_eq!(row_of(&stage, "Polish the footer"), member + 2);
}
