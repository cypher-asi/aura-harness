//! The plan-mode `(P)` after an agent's name, in PROJECTS and in a
//! channel's MEMBERS: set with the name in the content face, so it stays
//! right after the name the desktop sets narrower than its cells.

use super::fixtures::{agent, seed};
use super::support::snapshot;
use crate::shell::tests::{stage, Stage};
use aura_ui::events::{AgentSummary, ChannelSummary, UiCommand};
use aura_ui::mode_command::PermissionMode;
use aura_ui_terminal::components::PLAN_BADGE;
use aura_ui_terminal::LastSelection;
use ratatui::buffer::Cell;

/// Put agent `id` in plan mode.
fn planning(h: &mut Stage, id: &str) {
    h.apply([UiCommand::ForAgent {
        agent_id: id.into(),
        command: Box::new(UiCommand::SetMode(PermissionMode::Plan)),
    }]);
}

/// Whether `name` and the `(P)` after it on the grid are one run of the
/// content face.
fn badge_in_names_run(h: &Stage, name: &str) -> bool {
    let shell = &h.shell;
    let text: Vec<String> = format!("{name}{PLAN_BADGE}")
        .chars()
        .map(String::from)
        .collect();
    let spells = |cells: &[Cell]| {
        let symbols = cells.iter().map(Cell::symbol);
        symbols.eq(text.iter().map(String::as_str))
    };
    let at = (0..shell.rows).find_map(|y| {
        let x = shell.shown_row(y).windows(text.len()).position(spells)?;
        Some((usize::from(y), x))
    });
    let (y, x) = at.unwrap_or_else(|| panic!("no {name}{PLAN_BADGE}"));
    let span = x..x + text.len();
    // A hosted panel's words are set from its view, so its runs are the
    // list's; anything else is set from the grid's runs.
    let in_list = shell.lists.iter().any(|list| {
        let row = u16::try_from(y).unwrap_or(u16::MAX);
        let content = list.content(row);
        content
            .iter()
            .any(|run| run.start <= span.start && span.end <= run.end)
    });
    in_list
        || shell.content.iter().any(|run| {
            let (start, end) = (usize::from(run.x), usize::from(run.x + run.width));
            usize::from(run.y) == y && start <= span.start && span.end <= end
        })
}

#[test]
fn a_members_plan_badge_follows_its_name() {
    let mut h = stage();
    h.shell.tabs.remember(LastSelection {
        channels_in_front: true,
        channel: Some("c1".into()),
        projects: Vec::new(),
        ..LastSelection::default()
    });
    let coordinator = AgentSummary {
        id: "kk".into(),
        name: "Coordinator".into(),
        definition: Some("coordinator".into()),
        code: Some("CO".into()),
        ..AgentSummary::default()
    };
    let member = |id: &str, code: &str, title: &str| AgentSummary {
        id: id.into(),
        name: format!("{code}: {title}"),
        definition: Some("rust-engineer".into()),
        code: Some(code.into()),
        title: Some(title.into()),
        ..AgentSummary::default()
    };
    let members = vec![
        coordinator.clone(),
        member("r1", "RUS200", "Plan row"),
        member("r2", "RUS201", "Postgres Phase 5: workflows"),
    ];
    h.apply([
        UiCommand::SetAgents(vec![coordinator]),
        UiCommand::SetChannels(vec![ChannelSummary {
            id: "c1".into(),
            slug: "zode".into(),
            title: "Zode release".into(),
            description: "Ship it".into(),
            coordinator_id: "kk".into(),
            members,
            ..ChannelSummary::default()
        }]),
        UiCommand::SetActiveAgent("kk".into()),
    ]);
    planning(&mut h, "r1");
    // A member's row is named by its task.
    assert!(badge_in_names_run(&h, "Plan row"), "{}", h.screen());
    snapshot("members-plan", &mut h);
}

#[test]
fn an_agents_plan_badge_follows_its_name() {
    let mut h = stage();
    seed(&mut h);
    h.apply([UiCommand::SetAgents(vec![
        agent("a1", "Agent01", 0, Some("aura-harness")),
        agent("a3", "rust-engineer", 0, Some("aura-harness")),
    ])]);
    planning(&mut h, "a3");
    assert!(badge_in_names_run(&h, "rust-engineer"), "{}", h.screen());
    snapshot("projects-plan", &mut h);
}
