//! AGENTS with the programmed agents' instances under their definitions
//! paints from its view as from the grid, as it comes, under the pointer
//! and with an instance's panel open over the chat.

use super::fixtures::seed;
use super::panels::{list_of, on_row, same_both_ways};
use crate::shell::tests::{stage, Stage};
use aura_ui::events::{
    AgentDefinitionSummary, InstancePlace, InstanceState, ProgrammedAgent, ProgrammedInstance,
    UiCommand,
};
use aura_ui_terminal::components::CellState;
use aura_ui_terminal::view::ListRow;
use aura_ui_terminal::{AgentsTab, PaneTab};
use winit::event::MouseButton;

const AGENTS: PaneTab = PaneTab::Agents(AgentsTab::Roster);

fn definition(
    name: &str,
    abbreviation: &str,
    programmed: Option<ProgrammedAgent>,
) -> AgentDefinitionSummary {
    AgentDefinitionSummary {
        name: name.into(),
        description: format!("What {name} does"),
        abbreviation: Some(abbreviation.into()),
        programmed,
    }
}

fn instances() -> Vec<ProgrammedInstance> {
    let mut runner =
        ProgrammedInstance::new(ProgrammedAgent::MergeLeader, "MLE1", "/r", "aura-harness");
    runner.state = InstanceState::Running;
    runner.place = InstancePlace::Cloud {
        machine: "aura-queue-8ca3".into(),
    };
    runner.title = "Landing on aura-queue-8ca3".into();
    let mut supervisor =
        ProgrammedInstance::new(ProgrammedAgent::Supervisor, "SUP1", "app", "desktop app");
    supervisor.state = InstanceState::Running;
    supervisor.title = "Watching the app".into();
    vec![runner, supervisor]
}

/// The row of AGENTS that holds the item `name`.
fn row_named(h: &Stage, name: &str) -> u16 {
    let row = list_of(h, AGENTS)
        .rows
        .iter()
        .position(|row| row.item().is_some_and(|item| item.name == name));
    u16::try_from(row.unwrap_or_else(|| panic!("no {name}"))).unwrap_or(u16::MAX)
}

#[test]
fn agents_paints_programmed_instances_from_its_view() {
    let mut h = stage();
    seed(&mut h);
    h.apply([
        UiCommand::SetAgentDefinitions(vec![
            definition("reviewer", "REV", None),
            definition("merge-leader", "MLE", Some(ProgrammedAgent::MergeLeader)),
            definition("supervisor", "SUP", Some(ProgrammedAgent::Supervisor)),
        ]),
        UiCommand::SetProgrammedInstances(instances()),
    ]);
    h.shell.tabs.front_mut().tui.select_pane_tab(AGENTS);
    h.shell.frame(h.now);
    let names: Vec<String> = list_of(&h, AGENTS)
        .rows
        .iter()
        .filter_map(ListRow::item)
        .map(|item| item.name.clone())
        .collect();
    assert_eq!(
        names,
        [
            "reviewer",
            "merge-leader",
            "aura-harness",
            "supervisor",
            "desktop app"
        ]
    );
    same_both_ways("lists-agents-programmed", &mut h);

    let supervisor = row_named(&h, "desktop app");
    h.shell.pointer_moved(on_row(&h, AGENTS, supervisor));
    h.shell.frame(h.now);
    let items: Vec<CellState> = list_of(&h, AGENTS)
        .rows
        .iter()
        .filter_map(ListRow::item)
        .map(|item| item.state)
        .collect();
    assert_eq!(items[usize::from(supervisor)], CellState::Hovered);
    same_both_ways("lists-agents-programmed-hovered", &mut h);

    h.shell.button(MouseButton::Left, true, h.now);
    h.shell.button(MouseButton::Left, false, h.now);
    h.shell.frame(h.now);
    assert_eq!(h.shell.tabs.front_mut().tui.instance_panel(), Some("SUP1"));
    same_both_ways("lists-agents-programmed-panel", &mut h);
}
