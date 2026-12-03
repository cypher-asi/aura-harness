use super::*;
use crate::app::context_menu::MenuItem;
use crate::app::Pane;

/// Lay out the roster's rows from row 4 and "+ New agent" on row 14.
fn lay_out_roster(app: &mut App) {
    app.areas.swarm = Some(Rect::new(0, 0, 24, 20));
    app.set_definition_rows_area(Rect::new(1, 4, 22, 10));
    app.set_new_agent_area(Rect::new(1, 14, 22, 1));
}

/// Pick `item` from the menu of the roster's row `row`.
fn pick(app: &mut App, row: u16, item: MenuItem) {
    lay_out_roster(app);
    assert!(app.open_row_menu(Pane::Agents, 5, 4 + row));
    app.pick_menu_item(item);
}

#[test]
fn test_start_on_a_definition_instantiates_it() {
    let (mut app, mut rx) = app_with_definitions();

    pick(&mut app, 1, MenuItem::Start);

    assert!(matches!(
        rx.try_recv(),
        Ok(UiEvent::InstantiateDefinition(name)) if name == "reviewer"
    ));
}

#[test]
fn test_a_definitions_menu_edits_it() {
    let (mut app, mut rx) = app_with_definitions();

    pick(&mut app, 0, MenuItem::Edit);
    assert!(matches!(
        rx.try_recv(),
        Ok(UiEvent::EditDefinition(Some(name))) if name == "explorer"
    ));
    assert!(app.input().is_empty());
}

#[test]
fn test_letters_type_in_the_roster() {
    let (mut app, mut rx) = app_with_definitions();

    for letter in ['e', 'n', 'd'] {
        app.handle_key(key(KeyCode::Char(letter)));
    }

    assert!(rx.try_recv().is_err());
    assert_eq!(app.input(), "end");
}

#[test]
fn test_delete_definition_needs_confirmation() {
    let (mut app, mut rx) = app_with_definitions();

    pick(&mut app, 0, MenuItem::Delete);
    assert!(rx.try_recv().is_err());
    app.handle_key(key(KeyCode::Char('x')));
    assert!(rx.try_recv().is_err());
    assert!(app.input().is_empty(), "the key answered the prompt");

    pick(&mut app, 0, MenuItem::Delete);
    app.handle_key(key(KeyCode::Char('y')));
    assert!(matches!(
        rx.try_recv(),
        Ok(UiEvent::DeleteDefinition(name)) if name == "explorer"
    ));
}

#[test]
fn test_spawn_command_matches_name_case_insensitively() {
    let (mut app, mut rx) = app_with_definitions();

    app.handle_command("/spawn Reviewer");
    assert!(matches!(
        rx.try_recv(),
        Ok(UiEvent::InstantiateDefinition(name)) if name == "reviewer"
    ));

    app.handle_command("/spawn nobody");
    assert!(rx.try_recv().is_err());
    assert!(matches!(
        app.notification(),
        Some((_, NotificationType::Warning))
    ));
}

#[test]
fn test_spawn_allowed_while_processing() {
    let (mut app, mut rx) = app_with_definitions();
    app.chat_state = AppState::Processing;

    pick(&mut app, 0, MenuItem::Start);

    assert!(matches!(
        rx.try_recv(),
        Ok(UiEvent::InstantiateDefinition(_))
    ));
}

#[test]
fn test_open_editor_request_is_taken_once() {
    let (mut app, mut rx) = app_with_definitions();
    let path = std::path::PathBuf::from("/tmp/reviewer.md");

    app.process_command(UiCommand::OpenEditor(path.clone()));
    assert_eq!(app.take_editor_request(), Some(path.clone()));
    assert_eq!(app.take_editor_request(), None);

    app.editor_closed(path.clone(), &Ok(()));
    assert!(matches!(rx.try_recv(), Ok(UiEvent::DefinitionEdited(p)) if p == path));
}

#[test]
fn test_arrows_edit_input_instead_of_toggling_tabs_or_agents() {
    let (mut app, mut rx) = app_with_agents();

    for code in [KeyCode::Right, KeyCode::Left, KeyCode::Down, KeyCode::Up] {
        app.handle_key(key(code));
    }
    assert_eq!(app.agents_tab(), AgentsTab::Projects);
    assert!(rx.try_recv().is_err(), "no agent is switched to");

    app.handle_key(key(KeyCode::Char('a')));
    app.handle_key(key(KeyCode::Left));

    assert_eq!(app.agents_tab(), AgentsTab::Projects);
    assert_eq!(app.cursor_pos(), 0);
}

/// An instance of permanent agent `definition`, last active at `ms`.
fn instance(id: &str, definition: &str, ms: u64) -> crate::events::AgentSummary {
    crate::events::AgentSummary {
        definition: Some(definition.to_string()),
        last_active_ms: Some(ms),
        ..agent(id, &id.to_uppercase())
    }
}

#[test]
fn test_the_agents_app_shows_the_latest_instance_and_projects_gets_its_agent_back() {
    let (mut app, mut rx) = app_with_agents();
    app.process_command(UiCommand::SetAgents(vec![
        agent("aa", "Terminal Agent"),
        instance("r1", "reviewer", 10),
        instance("r2", "reviewer", 20),
        instance("x1", "explorer", 5),
    ]));
    app.process_command(UiCommand::SetArchivedAgents(vec![instance(
        "x0", "explorer", 50,
    )]));
    app.process_command(UiCommand::SetAgentDefinitions(vec![
        crate::events::AgentDefinitionSummary {
            name: "explorer".to_string(),
            ..Default::default()
        },
        crate::events::AgentDefinitionSummary {
            name: "reviewer".to_string(),
            ..Default::default()
        },
    ]));

    // Coming to AGENTS shows the highlighted one's latest instance, an
    // archived one included.
    app.show_agents_tab(AgentsTab::Roster);
    assert_eq!(app.active_agent_id(), "x0");
    assert!(!app.app_empty());
    assert!(matches!(rx.try_recv(), Ok(UiEvent::SelectAgent(id)) if id == "x0"));

    // Clicking another shows its latest.
    app.open_definition("reviewer");
    assert_eq!(app.active_agent_id(), "r2");

    // PROJECTS gets back the agent it was left on, AGENTS the one it showed.
    app.show_agents_tab(AgentsTab::Projects);
    assert_eq!(app.active_agent_id(), "aa");
    app.show_agents_tab(AgentsTab::Roster);
    assert_eq!(app.active_agent_id(), "r2");
}

#[test]
fn test_the_agents_app_with_no_instance_shows_nothing_and_refuses_to_send() {
    let (mut app, mut rx) = app_with_definitions();
    assert!(rx.try_recv().is_err(), "nothing to show");
    assert_eq!(app.active_agent_id(), "aa");
    assert!(app.app_empty());
    assert!(!app.sandbox_panel_visible());
    assert_eq!(
        app.app_placeholder().as_deref(),
        Some("Pick a permanent agent")
    );
    app.input.text = "hello".to_string();
    app.input.cursor_pos = app.input.text.len();
    app.submit_input();
    assert_eq!(app.input(), "hello", "the draft is kept");
    assert!(rx.try_recv().is_err(), "nothing is sent");
}

#[test]
fn test_spawning_from_roster_shows_projects() {
    let (mut app, mut rx) = app_with_definitions();

    pick(&mut app, 0, MenuItem::Start);

    assert!(matches!(
        rx.try_recv(),
        Ok(UiEvent::InstantiateDefinition(_))
    ));
    assert_eq!(app.agents_tab(), AgentsTab::Projects);
}

/// The channel `#zode`, coordinated by `co`, an instance of `coordinator`
/// the projects list leaves out.
fn coordinated_zode() -> crate::events::ChannelSummary {
    crate::events::ChannelSummary {
        members: vec![instance("co", "coordinator", 10)],
        ..zode("co")
    }
}

/// AGENTS in front, listing `coordinator` and `reviewer`, with `channels`.
fn app_with_coordinator(
    channels: Vec<crate::events::ChannelSummary>,
) -> (App, mpsc::Receiver<UiEvent>) {
    let (mut app, rx) = app_with_agents();
    let definition = |name: &str| crate::events::AgentDefinitionSummary {
        name: name.to_string(),
        ..Default::default()
    };
    app.process_command(UiCommand::SetAgentDefinitions(vec![
        definition("coordinator"),
        definition("reviewer"),
    ]));
    app.process_command(UiCommand::SetChannels(channels));
    app.show_agents_tab(AgentsTab::Roster);
    (app, rx)
}

#[test]
fn test_the_agents_app_opens_a_channel_coordinator_the_projects_list_leaves_out() {
    let (mut app, mut rx) = app_with_coordinator(vec![coordinated_zode()]);

    assert!(matches!(rx.try_recv(), Ok(UiEvent::SelectAgent(id)) if id == "co"));
    assert_eq!(app.active_agent_id(), "co");
    assert!(!app.app_empty());

    // The session confirming it keeps AGENTS in front, showing it.
    app.process_command(UiCommand::SetActiveAgent("co".to_string()));
    assert_eq!(app.agents_tab(), AgentsTab::Roster);
    assert_eq!(app.active_agent_id(), "co");
    assert!(!app.app_empty());
}

#[test]
fn test_the_coordinator_opens_its_latest_and_offers_no_start() {
    let (mut app, mut rx) = app_with_coordinator(Vec::new());
    assert!(app.app_empty());
    assert_eq!(
        app.app_empty_message(),
        "No coordinator has run yet. Make a channel to start one."
    );

    // Only the session starts one, for a new channel.
    lay_out_roster(&mut app);
    assert!(app.open_row_menu(Pane::Agents, 5, 4));
    assert_eq!(menu_items(&app), [MenuItem::Edit, MenuItem::Delete]);
    app.handle_key(key(KeyCode::Esc));
    assert!(rx.try_recv().is_err(), "nothing is started");

    // A channel's coordinator opens on a click, and AGENTS stays.
    app.process_command(UiCommand::SetChannels(vec![coordinated_zode()]));
    app.click_definition_row(5, 4);
    assert!(matches!(rx.try_recv(), Ok(UiEvent::SelectAgent(id)) if id == "co"));
    assert!(rx.try_recv().is_err(), "no InstantiateDefinition");
    assert_eq!(app.agents_tab(), AgentsTab::Roster);
    assert_eq!(app.active_agent_id(), "co");
    assert!(!app.app_empty());
}

#[test]
fn test_clicking_tab_bar_switches_tabs() {
    let (mut app, _rx) = app_with_agents();
    app.areas.swarm = Some(Rect::new(0, 0, 24, 20));
    app.set_agent_tabs_area(Rect::new(0, 0, 24, 3));
    let start = |tab: AgentsTab| {
        AgentsTab::layout(24)
            .cells
            .into_iter()
            .find(|cell| cell.tab == tab)
            .unwrap()
            .start
    };

    app.handle_mouse(mouse(
        MouseEventKind::Down(MouseButton::Left),
        start(AgentsTab::Roster),
        0,
    ));
    assert_eq!(app.agents_tab(), AgentsTab::Roster);

    let divider = start(AgentsTab::Roster) - 1;
    app.handle_mouse(mouse(MouseEventKind::Down(MouseButton::Left), divider, 1));
    assert_eq!(app.agents_tab(), AgentsTab::Roster);

    let projects = start(AgentsTab::Projects);
    app.handle_mouse(mouse(MouseEventKind::Down(MouseButton::Left), projects, 2));
    assert_eq!(app.agents_tab(), AgentsTab::Projects);

    let channels = start(AgentsTab::Channels);
    app.handle_mouse(mouse(MouseEventKind::Down(MouseButton::Left), channels, 1));
    assert_eq!(app.agents_tab(), AgentsTab::Channels);
}

/// Section headings on rows `rows`, one per section in order, across
/// columns 0 to 24.
fn headings_on(app: &mut App, rows: [u16; 7]) {
    app.set_section_headings(rows.map(|y| Some(Rect::new(0, y, 24, 1))));
}

#[test]
fn test_clicking_a_section_heading_opens_it() {
    let (mut app, _rx) = app_with_agents();
    app.areas.swarm = Some(Rect::new(0, 0, 24, 30));
    headings_on(&mut app, [1, 2, 3, 24, 25, 26, 27]);
    let row = |tab: AgentsTab| [1, 2, 3, 24, 25, 26, 27][tab.section_index()];

    app.handle_mouse(mouse(
        MouseEventKind::Down(MouseButton::Left),
        5,
        row(AgentsTab::Roster),
    ));
    assert_eq!(app.agents_tab(), AgentsTab::Roster);
    // A click on the open heading changes nothing.
    app.handle_mouse(mouse(MouseEventKind::Down(MouseButton::Left), 9, 3));
    assert_eq!(app.agents_tab(), AgentsTab::Roster);

    for tab in [AgentsTab::Archive, AgentsTab::Bench, AgentsTab::Channels] {
        app.handle_mouse(mouse(MouseEventKind::Down(MouseButton::Left), 5, row(tab)));
        assert_eq!(app.agents_tab(), tab);
    }
}

#[test]
fn test_mouse_move_hovers_clickable_items() {
    use crossterm::event::{MouseButton, MouseEventKind};

    let (mut app, _rx) = app_with_agent_areas();
    headings_on(&mut app, [0, 1, 2, 16, 17, 18, 19]);

    app.handle_mouse(mouse(MouseEventKind::Moved, 5, 4));
    assert_eq!(app.hover(), Some(HoverTarget::ProjectRow(0)));
    app.handle_mouse(mouse(MouseEventKind::Moved, 5, 5));
    assert_eq!(app.hover(), Some(HoverTarget::ProjectRow(1)));

    // The next project's header sits right under the first project's
    // agent, with no blank row between; below the list nothing is hovered.
    app.handle_mouse(mouse(MouseEventKind::Moved, 5, 6));
    assert_eq!(app.hover(), Some(HoverTarget::ProjectRow(2)));
    app.handle_mouse(mouse(MouseEventKind::Moved, 5, 8));
    assert_eq!(app.hover(), None);

    app.handle_mouse(mouse(MouseEventKind::Moved, 5, 1));
    assert_eq!(
        app.hover(),
        Some(HoverTarget::AgentTab(AgentsTab::Projects))
    );

    app.handle_mouse(mouse(MouseEventKind::Moved, 30, 0));
    assert_eq!(app.hover(), None);

    app.handle_mouse(mouse(MouseEventKind::Moved, 5, 5));
    app.handle_mouse(mouse(MouseEventKind::Down(MouseButton::Left), 5, 5));
    app.handle_mouse(mouse(MouseEventKind::Drag(MouseButton::Left), 8, 5));
    assert_eq!(app.hover(), None);

    app.chat_state = AppState::AwaitingApproval;
    app.handle_mouse(mouse(MouseEventKind::Moved, 5, 5));
    assert_eq!(app.hover(), None);

    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("notes.md"), "").unwrap();
    let mut app = App::new();
    app.process_command(UiCommand::SetSandboxRoot(dir.path().to_path_buf()));
    app.set_sandbox_rows_area(Rect::new(81, 11, 28, 8), 0);
    app.handle_mouse(mouse(MouseEventKind::Moved, 85, 11));
    assert_eq!(app.hover(), Some(HoverTarget::SandboxRow(0)));
    app.handle_mouse(mouse(MouseEventKind::Moved, 0, 0));
    assert_eq!(app.hover(), None);

    app.process_command(tool_data("t1", "read_file"));
    app.process_command(tool_data("t2", "read_file"));
    let ids: Vec<u64> = app.messages().iter().map(|m| m.version().0).collect();
    app.set_chat_text_area(Rect::new(2, 1, 56, 18));
    app.set_chat_layout(step_rows(&ids), 0);
    app.handle_mouse(mouse(MouseEventKind::Moved, 10, 2));
    assert_eq!(
        app.hover(),
        Some(HoverTarget::Activity(ToggleTarget::Step(ids[1])))
    );
}

#[test]
fn test_hidden_tab_ignores_clicks_on_its_old_rows() {
    let (mut app, mut rx) = app_with_definitions();
    app.areas.swarm = Some(Rect::new(0, 0, 24, 20));
    headings_on(&mut app, [0, 1, 2, 16, 17, 18, 19]);
    app.set_agent_rows_area(Rect::new(1, 3, 22, 10));
    app.set_definition_rows_area(Rect::new(1, 3, 22, 10));

    app.handle_mouse(mouse(MouseEventKind::Down(MouseButton::Left), 3, 4));

    assert_eq!(app.selected_definition(), 1);
    assert!(rx.try_recv().is_err());
}

#[test]
fn test_pinned_new_agent_row_creates_agent() {
    let (mut app, mut rx) = app_with_definitions();
    app.areas.swarm = Some(Rect::new(0, 0, 24, 20));
    app.set_definition_rows_area(Rect::new(1, 3, 22, 10));
    app.set_new_agent_area(Rect::new(1, 13, 22, 1));

    // Below the two listed agents is empty list space, not "+ New agent".
    app.handle_mouse(mouse(MouseEventKind::Moved, 3, 5));
    assert_eq!(app.hover(), None);
    app.handle_mouse(mouse(MouseEventKind::Down(MouseButton::Left), 3, 5));
    assert!(rx.try_recv().is_err());

    app.handle_mouse(mouse(MouseEventKind::Moved, 3, 13));
    assert_eq!(app.hover(), Some(HoverTarget::DefinitionRow(2)));
    app.handle_mouse(mouse(MouseEventKind::Down(MouseButton::Left), 3, 13));
    assert_eq!(app.selected_definition(), 2);
    assert!(matches!(rx.try_recv(), Ok(UiEvent::EditDefinition(None))));
}

#[test]
fn test_refolding_project_keeps_active_agent_selected() {
    use crossterm::event::{MouseButton, MouseEventKind};
    let (mut app, mut rx) = app_with_agent_areas();
    let active = app.selected_agent();
    assert_eq!(
        app.project_rows()[active],
        ProjectListRow::Agent { index: 0 }
    );

    // The active agent's project is on line 4: close it, then open it.
    app.handle_mouse(mouse(MouseEventKind::Down(MouseButton::Left), 5, 4));
    app.handle_mouse(mouse(MouseEventKind::Up(MouseButton::Left), 5, 4));
    assert!(matches!(
        app.project_rows()[0],
        ProjectListRow::Project {
            expanded: false,
            ..
        }
    ));
    app.handle_mouse(mouse(MouseEventKind::Down(MouseButton::Left), 5, 4));
    app.handle_mouse(mouse(MouseEventKind::Up(MouseButton::Left), 5, 4));

    assert_eq!(app.selected_agent(), active);
    assert!(rx.try_recv().is_err());
}
