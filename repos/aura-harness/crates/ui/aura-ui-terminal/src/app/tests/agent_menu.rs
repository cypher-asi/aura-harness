//! The agent menu: a right click on a channel member's row in MEMBERS,
//! on the bar over a member's chat or on an agent's code in the chat
//! opens it, its items fit the agent's state and placement, and each
//! sends the operation it names for that agent (`context_menu/agent`).

use super::*;
use crate::app::context_menu::{AgentAction, MenuItem, MenuTarget};
use crate::events::{AgentSummary, ChannelSummary};
use crate::host::{HostAction, PlacementState, PlacementView};
use crossterm::event::{MouseButton, MouseEventKind};

fn member(id: &str, code: &str, name: &str) -> AgentSummary {
    AgentSummary {
        id: id.to_string(),
        code: Some(code.to_string()),
        name: name.to_string(),
        ..AgentSummary::default()
    }
}

/// `#zode` open on its coordinator `co` (`CO1`), with the members
/// `members` and the archived `archived`, and a live event channel.
fn channel_app(
    members: Vec<AgentSummary>,
    archived: Vec<AgentSummary>,
) -> (tempfile::TempDir, App, mpsc::Receiver<UiEvent>) {
    let (dir, mut app, _rx) = app_with_workspace();
    let mut all = vec![member("co", "CO1", "Lead")];
    all.extend(members);
    app.process_command(UiCommand::SetChannels(vec![ChannelSummary {
        id: "c1".to_string(),
        slug: "zode".to_string(),
        coordinator_id: "co".to_string(),
        members: all,
        archived_members: archived,
        ..ChannelSummary::default()
    }]));
    app.process_command(UiCommand::SetActiveAgent("co".to_string()));
    app.open_channel_by_id("c1");
    app.process_command(UiCommand::SetActiveAgent("co".to_string()));
    let (tx, rx) = mpsc::channel(64);
    app.link.event_tx = Some(tx);
    (dir, app, rx)
}

/// Agent `id` runs on its own cloud machine, asleep or not.
fn place_in_cloud(app: &mut App, id: &str, asleep: bool) {
    app.process_command(UiCommand::SetPlacement {
        agent_id: id.to_string(),
        state: PlacementState {
            placement: PlacementView::Cloud,
            asleep,
            cloud_ready: true,
            ..PlacementState::default()
        },
    });
}

/// Right-click the MEMBERS row showing `code`, past the chat's columns.
fn right_click_member(app: &mut App, code: &str) {
    let drawn = drawn_text(app);
    let (row, column) = drawn
        .lines()
        .enumerate()
        .find_map(|(y, line)| {
            let at = line.rfind(code)?;
            let x = line[..at].chars().count();
            (x > 60).then_some((y, x))
        })
        .unwrap_or_else(|| panic!("no {code} in MEMBERS:\n{drawn}"));
    right_click(
        app,
        (u16::try_from(column).unwrap(), u16::try_from(row).unwrap()),
    );
}

fn right_click(app: &mut App, (column, row): (u16, u16)) {
    app.handle_mouse(mouse(MouseEventKind::Down(MouseButton::Right), column, row));
}

fn actions(app: &App) -> Vec<AgentAction> {
    menu_items(app)
        .into_iter()
        .filter_map(|item| match item {
            MenuItem::AgentAction(action) => Some(action),
            _ => None,
        })
        .collect()
}

fn menu_agent(app: &App) -> Option<String> {
    match &app.context_menu()?.target {
        MenuTarget::AgentActions(id) => Some(id.clone()),
        _ => None,
    }
}

fn drain(rx: &mut mpsc::Receiver<UiEvent>) -> Vec<UiEvent> {
    std::iter::from_fn(|| rx.try_recv().ok()).collect()
}

#[test]
fn a_members_row_offers_what_fits_its_state() {
    let running = AgentSummary {
        running: true,
        ..member("re", "RE36", "Reviewer")
    };
    let held = AgentSummary {
        held_on_plan_limit: true,
        held: true,
        ..member("hd", "HD7", "Held")
    };
    let (_dir, mut app, _rx) = channel_app(vec![running, held], Vec::new());
    right_click_member(&mut app, "RE36");
    assert_eq!(menu_agent(&app).as_deref(), Some("re"));
    assert_eq!(
        actions(&app),
        [
            AgentAction::OpenChat,
            AgentAction::Stop,
            AgentAction::Archive
        ]
    );
    app.handle_key(key(KeyCode::Esc));

    right_click_member(&mut app, "HD7");
    assert_eq!(
        actions(&app),
        [
            AgentAction::OpenChat,
            AgentAction::Stop,
            AgentAction::Retry,
            AgentAction::Archive
        ]
    );
    app.handle_key(key(KeyCode::Esc));

    // The coordinator keeps its channel: no Archive.
    right_click_member(&mut app, "CO1");
    assert!(!actions(&app).contains(&AgentAction::Archive));
}

#[test]
fn stop_waits_for_y_and_names_the_member() {
    let running = AgentSummary {
        running: true,
        ..member("re", "RE36", "Reviewer")
    };
    let (_dir, mut app, mut rx) = channel_app(vec![running], Vec::new());
    let action = AgentAction::Stop;
    right_click_member(&mut app, "RE36");
    drain(&mut rx);
    app.pick_menu_item(MenuItem::AgentAction(action));
    assert!(drain(&mut rx).is_empty(), "{action:?} waits for y");
    assert_eq!(
        app.notification().map(|(text, _)| text.as_str()),
        Some("Stop RE36? Press y to confirm")
    );
    app.handle_key(key(KeyCode::Char('n')));
    assert!(drain(&mut rx).is_empty(), "n cancels {action:?}");

    right_click_member(&mut app, "RE36");
    app.pick_menu_item(MenuItem::AgentAction(action));
    app.handle_key(key(KeyCode::Char('y')));
    let events = format!("{:?}", drain(&mut rx));
    assert!(events.contains("Cancel(\"re\")"), "{action:?}: {events}");
}

#[test]
fn archive_runs_at_once_with_no_y() {
    let running = AgentSummary {
        running: true,
        ..member("re", "RE36", "Reviewer")
    };
    let (_dir, mut app, mut rx) = channel_app(vec![running], Vec::new());
    right_click_member(&mut app, "RE36");
    drain(&mut rx);
    app.pick_menu_item(MenuItem::AgentAction(AgentAction::Archive));
    let events = format!("{:?}", drain(&mut rx));
    assert!(events.contains("ArchiveAgent(\"re\")"), "{events}");
    // No question is left waiting for a key.
    assert!(app
        .notification()
        .is_none_or(|(text, _)| !text.contains("Press y")));
}

#[test]
fn idle_and_starting_members_can_receive_a_stop_request() {
    for starting in [false, true] {
        let reviewer = AgentSummary {
            starting,
            ..member("re", "RE36", "Reviewer")
        };
        let (_dir, mut app, mut rx) = channel_app(vec![reviewer], Vec::new());
        right_click_member(&mut app, "RE36");
        assert!(actions(&app).contains(&AgentAction::Stop));
        drain(&mut rx);
        app.pick_menu_item(MenuItem::AgentAction(AgentAction::Stop));
        assert!(drain(&mut rx).is_empty());
        app.handle_key(key(KeyCode::Char('y')));
        assert!(matches!(drain(&mut rx).as_slice(), [UiEvent::Cancel(id)] if id == "re"));
        assert_eq!(app.notification().unwrap().0, "Stop requested: re");
    }
}

#[test]
fn a_cloud_members_machine_commands_go_to_that_member() {
    let (_dir, mut app, mut rx) = channel_app(vec![member("re", "RE36", "Reviewer")], Vec::new());
    place_in_cloud(&mut app, "re", true);
    right_click_member(&mut app, "RE36");
    assert_eq!(
        actions(&app),
        [
            AgentAction::OpenChat,
            AgentAction::Stop,
            AgentAction::Archive,
            AgentAction::PullChanges,
            AgentAction::WakeMachine,
            AgentAction::RunHere,
            AgentAction::ReplaceMachine,
            AgentAction::DestroyMachine,
        ]
    );
    for (action, expected) in [
        (AgentAction::WakeMachine, HostAction::Wake),
        (AgentAction::ReplaceMachine, HostAction::Replace),
        (AgentAction::DestroyMachine, HostAction::Destroy),
    ] {
        right_click_member(&mut app, "RE36");
        drain(&mut rx);
        app.pick_menu_item(MenuItem::AgentAction(action));
        let events = drain(&mut rx);
        assert!(
            events.iter().any(|event| matches!(
                event,
                UiEvent::HostAction { agent_id, action } if agent_id == "re" && *action == expected
            )),
            "{action:?}: {events:?}"
        );
    }
    right_click_member(&mut app, "RE36");
    app.pick_menu_item(MenuItem::AgentAction(AgentAction::RunHere));
    let events = drain(&mut rx);
    assert!(
        events.iter().any(|event| matches!(
            event,
            UiEvent::SetPlacement { agent_id, placement: PlacementView::Local } if agent_id == "re"
        )),
        "{events:?}"
    );
}

#[test]
fn retry_sends_the_held_members_retry_at_once() {
    let held = AgentSummary {
        held: true,
        ..member("hd", "HD7", "Held")
    };
    let (_dir, mut app, mut rx) = channel_app(vec![held], Vec::new());
    right_click_member(&mut app, "HD7");
    drain(&mut rx);
    app.pick_menu_item(MenuItem::AgentAction(AgentAction::Retry));
    let events = drain(&mut rx);
    assert!(
        events
            .iter()
            .any(|event| matches!(event, UiEvent::RetryAgent(id) if id == "hd")),
        "no y to wait for: {events:?}"
    );
}

#[test]
fn another_users_cloud_member_gets_no_machine_commands() {
    let (_dir, mut app, _rx) = channel_app(vec![member("re", "RE36", "Reviewer")], Vec::new());
    app.process_command(UiCommand::SetPlacement {
        agent_id: "re".to_string(),
        state: PlacementState {
            placement: PlacementView::Cloud,
            owner: Some("alice".to_string()),
            ..PlacementState::default()
        },
    });
    right_click_member(&mut app, "RE36");
    assert_eq!(actions(&app), [AgentAction::OpenChat]);
}

#[test]
fn unarchiving_an_archived_member_stays_in_the_channel() {
    let old = AgentSummary {
        archived_at_ms: Some(1_700_000_000_000),
        ..member("old", "OLD3", "Retired")
    };
    let (_dir, mut app, mut rx) = channel_app(Vec::new(), vec![old]);
    app.toggle_members_section(true);
    right_click_member(&mut app, "OLD3");
    assert_eq!(
        actions(&app),
        [AgentAction::OpenChat, AgentAction::Unarchive]
    );
    drain(&mut rx);
    app.pick_menu_item(MenuItem::AgentAction(AgentAction::Unarchive));
    let events = format!("{:?}", drain(&mut rx));
    assert!(events.contains("RestoreAgent(\"old\")"), "{events}");
    assert_eq!(app.agents_tab(), AgentsTab::Channels);
    assert!(app.channel_open());
}

#[test]
fn the_bar_over_a_members_chat_opens_that_members_menu() {
    let (_dir, mut app, _rx) = channel_app(vec![member("re", "RE36", "Reviewer")], Vec::new());
    app.process_command(UiCommand::SetActiveAgent("re".to_string()));
    assert!(app.member_chat().is_some());
    drawn_text(&mut app);
    let bar = app.areas.chat_tabs.expect("the bar is drawn");
    right_click(&mut app, (bar.x + bar.width.saturating_sub(2), bar.y));
    assert_eq!(menu_agent(&app).as_deref(), Some("re"));
    assert_eq!(
        actions(&app),
        [AgentAction::Stop, AgentAction::Archive],
        "it is on screen"
    );

    // The channel's own chat is the channel's: its bar has no agent menu.
    app.handle_key(key(KeyCode::Esc));
    app.process_command(UiCommand::SetActiveAgent("co".to_string()));
    drawn_text(&mut app);
    let bar = app.areas.chat_tabs.expect("the bar is drawn");
    right_click(&mut app, (bar.x + bar.width.saturating_sub(2), bar.y));
    assert_eq!(menu_agent(&app), None);
}

#[test]
fn an_agent_code_in_the_chat_opens_its_menu_and_plain_text_the_text_menu() {
    let (_dir, mut app, _rx) = channel_app(vec![member("re", "RE36", "Reviewer")], Vec::new());
    app.add_message(crate::components::Message::new(
        crate::components::MessageRole::Assistant,
        "Ask RE36 to review the parser.",
    ));
    right_click_on_where(&mut app, "RE36", |row| row.contains("review the parser"));
    assert_eq!(menu_agent(&app).as_deref(), Some("re"));
    assert_eq!(
        actions(&app),
        [
            AgentAction::OpenChat,
            AgentAction::Stop,
            AgentAction::Archive
        ]
    );

    app.handle_key(key(KeyCode::Esc));
    right_click_on_where(&mut app, "parser", |_| true);
    assert!(matches!(
        app.context_menu().map(|menu| &menu.target),
        Some(MenuTarget::Text(_))
    ));
}
