//! Programmed agents in AGENTS: their behavior is code and only the app
//! starts them, so nothing in the terminal UI starts, edits or deletes
//! one.

use super::*;
use crate::app::Pane;
use crate::events::{AgentDefinitionSummary, ProgrammedAgent};

/// AGENTS listing `reviewer` and the programmed `supervisor`, its rows
/// laid out from row 4.
fn app_with_programmed() -> (App, mpsc::Receiver<UiEvent>) {
    let (mut app, rx) = app_with_agents();
    app.process_command(UiCommand::SetAgentDefinitions(vec![
        AgentDefinitionSummary {
            name: "reviewer".to_string(),
            ..AgentDefinitionSummary::default()
        },
        AgentDefinitionSummary {
            name: "supervisor".to_string(),
            abbreviation: Some("SUP".to_string()),
            programmed: Some(ProgrammedAgent::Supervisor),
            ..AgentDefinitionSummary::default()
        },
    ]));
    app.show_agents_tab(AgentsTab::Roster);
    app.areas.swarm = Some(Rect::new(0, 0, 24, 20));
    app.set_definition_rows_area(Rect::new(1, 4, 22, 10));
    app.set_new_agent_area(Rect::new(1, 14, 22, 1));
    (app, rx)
}

#[test]
fn a_programmed_definition_has_no_start_edit_or_delete() {
    let (mut app, mut rx) = app_with_programmed();
    assert!(app.open_row_menu(Pane::Agents, 5, 4), "reviewer's menu");
    assert!(!menu_items(&app).is_empty());
    app.handle_key(key(KeyCode::Esc));
    assert!(
        !app.open_row_menu(Pane::Agents, 5, 5),
        "the supervisor has no menu"
    );
    assert!(menu_items(&app).is_empty());
    assert!(rx.try_recv().is_err(), "nothing is sent");
}

#[test]
fn spawn_and_agent_refuse_a_programmed_agent() {
    let (mut app, mut rx) = app_with_programmed();
    app.input.text = "/spawn supervisor".to_string();
    app.input.cursor_pos = app.input.text.len();
    app.submit_input();
    let sent: Vec<UiEvent> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
    assert!(
        !sent
            .iter()
            .any(|event| matches!(event, UiEvent::InstantiateDefinition(_))),
        "{sent:?}"
    );
    app.instantiate_definition("supervisor");
    app.add_definition_to_project("supervisor");
    assert!(rx.try_recv().is_err(), "the app alone starts it");
    app.input.text = "/agent sup".to_string();
    app.input.cursor_pos = app.input.text.len();
    assert!(app.agent_picks().is_empty(), "not offered to add");
}

#[test]
fn an_instances_menu_opens_it_and_stops_it_while_it_may_be() {
    use crate::app::context_menu::MenuItem;
    use crate::events::{ProgrammedAction, ProgrammedInstance};
    let (mut app, mut rx) = app_with_programmed();
    let mut stuck =
        ProgrammedInstance::new(ProgrammedAgent::Supervisor, "SUP1", "app", "desktop app");
    stuck.stoppable = true;
    let fixed = ProgrammedInstance::new(ProgrammedAgent::Supervisor, "SUP2", "app2", "desktop app");
    app.process_command(UiCommand::SetProgrammedInstances(vec![stuck, fixed]));
    // reviewer on row 4, supervisor on 5, its instances on 6 and 7.
    assert!(app.open_row_menu(Pane::Agents, 5, 6));
    assert_eq!(menu_items(&app), [MenuItem::Open, MenuItem::Stop]);
    app.pick_menu_item(MenuItem::Stop);
    assert!(matches!(
        rx.try_recv(),
        Ok(UiEvent::Programmed(ProgrammedAction::Stop { code })) if code == "SUP1"
    ));
    assert!(app.open_row_menu(Pane::Agents, 5, 7));
    assert_eq!(menu_items(&app), [MenuItem::Open]);
    app.pick_menu_item(MenuItem::Open);
    assert_eq!(app.instance_panel(), Some("SUP2"));
    assert!(rx.try_recv().is_err());
}
