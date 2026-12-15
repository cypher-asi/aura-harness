//! "Send to channel": the submenu of the other channels, reached by the
//! pointer and the keys, a running message or to-do that can't move
//! until stopped, and the mark a moved message keeps.

use super::*;
use crate::events::{
    ChannelCommand, ChannelSummary, MessageData, MessageRole, MoveItem, MovedTo, QueuedItemView,
    TodoState, TodoView, ToolData,
};

fn channel(id: &str, slug: &str, coordinator: &str) -> ChannelSummary {
    ChannelSummary {
        id: id.into(),
        slug: slug.into(),
        title: slug.into(),
        coordinator_id: coordinator.into(),
        ..ChannelSummary::default()
    }
}

/// [`app`] with channels `#ops` (coordinated by `bb`, the agent on
/// screen), `#general`, `#release` and an archived `#old`.
fn channel_app() -> (App, mpsc::Receiver<UiEvent>) {
    let (mut app, rx) = app();
    let old = ChannelSummary {
        archived: true,
        ..channel("c4", "old", "co")
    };
    app.process_command(UiCommand::SetChannels(vec![
        channel("c0", "ops", "bb"),
        channel("c1", "general", "cg"),
        channel("c2", "release", "cr"),
        old,
    ]));
    app.process_command(UiCommand::SetActiveAgent("bb".into()));
    (app, rx)
}

fn events(rx: &mut mpsc::Receiver<UiEvent>) -> Vec<UiEvent> {
    std::iter::from_fn(|| rx.try_recv().ok()).collect()
}

fn sent_moves(rx: &mut mpsc::Receiver<UiEvent>) -> Vec<(String, String, MoveItem)> {
    (events(rx).into_iter())
        .filter_map(|event| match event {
            UiEvent::SendToChannel(moved) => Some((moved.agent_id, moved.channel_id, moved.item)),
            _ => None,
        })
        .collect()
}

fn channel_entries(app: &App) -> Vec<SubmenuEntry> {
    submenu(app)
        .map(|submenu| submenu.entries.clone())
        .unwrap_or_default()
}

fn items(app: &App) -> Vec<MenuItem> {
    app.context_menu()
        .map(|menu| menu.items.clone())
        .unwrap_or_default()
}

fn user_says(app: &mut App, text: &str) -> u64 {
    app.process_command(UiCommand::ShowMessage(MessageData::new(
        MessageRole::User,
        text,
    )));
    (app.messages.iter().rev())
        .find(|message| message.content() == text)
        .map(|message| message.version().0)
        .unwrap()
}

fn release() -> MovedTo {
    MovedTo {
        channel_id: "c2".into(),
        slug: "release".into(),
    }
}

#[test]
fn a_queued_message_moves_by_keys_through_the_submenu_of_the_other_channels() {
    let (mut app, mut rx) = channel_app();
    app.process_command(UiCommand::SetQueue(vec![QueuedItemView {
        id: 7,
        text: "tag the release".into(),
        editable: true,
        urgent: false,
    }]));
    screen(&mut app, 40);
    app.handle_key(KeyEvent::new(KeyCode::Up, KeyModifiers::SHIFT));
    app.handle_key(key(KeyCode::Menu));
    assert_eq!(
        items(&app),
        [MenuItem::Edit, MenuItem::SendToChannel, MenuItem::Delete]
    );
    app.handle_key(key(KeyCode::Down));
    app.handle_key(key(KeyCode::Right));
    // Every channel but the item's own, in the list's order, the
    // archived one left out.
    assert_eq!(
        channel_entries(&app),
        [
            SubmenuEntry::Channel("c1".into()),
            SubmenuEntry::Channel("c2".into())
        ]
    );
    let drawn = screen(&mut app, 40).join("\n");
    assert!(
        drawn.contains("#general") && drawn.contains("#release"),
        "{drawn}"
    );
    app.handle_key(key(KeyCode::Down));
    app.handle_key(key(KeyCode::Enter));
    assert!(app.context_menu().is_none());
    assert_eq!(
        sent_moves(&mut rx),
        [(
            "bb".to_string(),
            "c2".to_string(),
            MoveItem::Queued { id: 7 }
        )]
    );
}

#[test]
fn a_running_message_offers_stop_and_moves_only_once_stopped() {
    let (mut app, mut rx) = channel_app();
    let id = user_says(&mut app, "ship the release notes");
    app.process_command(UiCommand::TurnStarted { prompt: None });
    assert!(app.open_chat_message_menu(id, (2, 2), None));
    assert_eq!(
        items(&app),
        [
            MenuItem::Reply,
            MenuItem::Copy,
            MenuItem::Stop,
            MenuItem::SendToChannel
        ]
    );
    let menu = app.context_menu().unwrap();
    assert!(menu.is_disabled(MenuItem::Copy), "nothing is selected");
    assert!(menu.is_disabled(MenuItem::SendToChannel));
    assert_eq!(
        app.menu_detail(menu, MenuItem::SendToChannel),
        "  stop it first"
    );
    app.open_submenu();
    assert!(submenu(&app).is_none(), "a disabled item opens nothing");

    app.pick_menu_item(MenuItem::Stop);
    assert!(
        matches!(events(&mut rx).as_slice(), [UiEvent::Cancel(agent)] if agent == "bb"),
        "Stop stops this agent's turn alone"
    );
    app.process_command(UiCommand::Complete);

    assert!(app.open_chat_message_menu(id, (2, 2), None));
    assert_eq!(
        items(&app),
        [MenuItem::Reply, MenuItem::Copy, MenuItem::SendToChannel]
    );
    // Down passes the greyed Copy, from Reply to "Send to channel".
    app.handle_key(key(KeyCode::Down));
    app.handle_key(key(KeyCode::Right));
    app.handle_key(key(KeyCode::Down));
    app.handle_key(key(KeyCode::Enter));
    let moves = sent_moves(&mut rx);
    assert!(
        matches!(moves.as_slice(), [(_, channel, MoveItem::Sent { text, .. })]
            if channel == "c2" && text == "ship the release notes"),
        "{moves:?}"
    );
}

#[test]
fn an_older_message_offers_stop_while_the_agent_works() {
    let (mut app, mut rx) = channel_app();
    let older = user_says(&mut app, "ship the release notes");
    user_says(&mut app, "and tag it");
    app.process_command(UiCommand::TurnStarted { prompt: None });
    assert!(app.open_chat_message_menu(older, (2, 2), None));
    assert_eq!(
        items(&app),
        [
            MenuItem::Reply,
            MenuItem::Copy,
            MenuItem::Stop,
            MenuItem::SendToChannel
        ],
        "the greyed item's own menu stops what blocks it"
    );
    app.pick_menu_item(MenuItem::Stop);
    assert!(
        matches!(events(&mut rx).as_slice(), [UiEvent::Cancel(agent)] if agent == "bb"),
        "Stop stops this agent's turn alone"
    );
}

#[test]
fn a_moved_message_stays_greyed_with_a_link_that_opens_the_channel() {
    let (mut app, _rx) = channel_app();
    let id = user_says(&mut app, "ship the release notes");
    let at_ms = app.user_message(id).unwrap().timestamp_ms();
    let moved = |text: &str, at_ms| UiCommand::ForAgent {
        agent_id: "bb".into(),
        command: Box::new(UiCommand::Channel(ChannelCommand::Moved {
            text: text.into(),
            at_ms,
            to: release(),
        })),
    };
    app.process_command(moved("ship the release notes", Some(at_ms)));
    app.process_command(moved("queued words", None));
    assert_eq!(app.user_message(id).unwrap().moved(), Some(&release()));
    let rows = screen(&mut app, 40);
    // The chat ends on the queued message's own greyed row and its mark.
    let at = |text: &str| rows.iter().position(|row| row.contains(text));
    let mark = at("↪ moved to #release").unwrap_or_else(|| panic!("{}", rows.join("\n")));
    assert!(at("queued words").is_some_and(|row| row < mark));
    assert!(
        !app.open_chat_message_menu(id, (2, 2), None),
        "a moved message moves no more"
    );

    let (column, row) = cell_of(&rows, "#release");
    press(&mut app, MouseButton::Left, (column + 1, row));
    app.handle_mouse(MouseEvent {
        kind: MouseEventKind::Up(MouseButton::Left),
        column: column + 1,
        row,
        modifiers: KeyModifiers::NONE,
    });
    assert_eq!(app.open_channel().map(|c| c.id.as_str()), Some("c2"));
}

#[test]
fn a_right_click_on_a_sent_message_in_the_grid_opens_its_menu() {
    let (mut app, _rx) = channel_app();
    user_says(&mut app, "ship the release notes");
    let rows = screen(&mut app, 40);
    press(
        &mut app,
        MouseButton::Right,
        cell_of(&rows, "ship the release"),
    );
    assert_eq!(
        items(&app),
        [MenuItem::Reply, MenuItem::Copy, MenuItem::SendToChannel]
    );
}

#[test]
fn reply_on_the_users_own_sent_message_starts_a_reply_quoting_it() {
    let (mut app, _rx) = channel_app();
    user_says(&mut app, "ship the release notes");
    let rows = screen(&mut app, 40);
    press(
        &mut app,
        MouseButton::Right,
        cell_of(&rows, "ship the release"),
    );
    assert_eq!(items(&app).first(), Some(&MenuItem::Reply));
    app.pick_menu_item(MenuItem::Reply);
    assert!(app.context_menu().is_none());
    let reply = app.shown_reply().expect("the reply card");
    assert_eq!(reply.quote, "ship the release notes");
}

fn todo(id: &str, content: &str, state: TodoState) -> TodoView {
    TodoView {
        id: Some(id.into()),
        content: content.into(),
        state,
        assignee: None,
        task: None,
        proof: None,
        blocked_by: None,
        ready: false,
    }
}

#[test]
fn a_plan_cards_todo_moves_while_its_agent_is_at_rest() {
    let (mut app, mut rx) = channel_app();
    let args = r#"{"name":"Ship","overview":"Ship it.","todos":[{"id":"parse","content":"Parse"},{"id":"tag","content":"Tag it"}]}"#;
    app.process_command(UiCommand::ShowTool(ToolData {
        id: "t1".into(),
        name: "create_plan".into(),
        args: args.into(),
    }));
    app.process_command(UiCommand::CompleteTool {
        id: "t1".into(),
        result: "saved".into(),
        success: true,
    });
    app.process_command(UiCommand::SetTodos(vec![
        todo("parse", "Parse", TodoState::Completed),
        todo("tag", "Tag it", TodoState::InProgress),
    ]));
    let card = (app.messages.iter().rev())
        .find(|message| message.activity_step().is_some())
        .map(|message| message.version().0)
        .unwrap();
    assert!(!app.open_plan_todo_menu(card, 0, (2, 2)), "a closed to-do");
    app.process_command(UiCommand::TurnStarted { prompt: None });
    assert!(app.open_plan_todo_menu(card, 1, (2, 2)));
    assert_eq!(items(&app), [MenuItem::Stop, MenuItem::SendToChannel]);
    assert!(app
        .context_menu()
        .unwrap()
        .is_disabled(MenuItem::SendToChannel));
    app.process_command(UiCommand::Complete);

    assert!(app.open_plan_todo_menu(card, 1, (2, 2)));
    app.handle_key(key(KeyCode::Right));
    app.handle_key(key(KeyCode::Enter));
    let moves = sent_moves(&mut rx);
    let expected = MoveItem::Todo {
        todo_id: "tag".into(),
        text: "Tag it".into(),
    };
    assert_eq!(moves, [("bb".to_string(), "c1".to_string(), expected)]);

    app.process_command(UiCommand::SetTodos(vec![todo(
        "tag",
        "Tag it (moved to #general)",
        TodoState::Cancelled,
    )]));
    assert!(!app.open_plan_todo_menu(card, 1, (2, 2)), "moved already");
}

#[test]
fn a_pending_todo_offers_stop_while_its_agent_works() {
    let (mut app, mut rx) = channel_app();
    let args = r#"{"name":"Ship","overview":"Ship it.","todos":[{"id":"parse","content":"Parse"},{"id":"tag","content":"Tag it"}]}"#;
    app.process_command(UiCommand::ShowTool(ToolData {
        id: "t1".into(),
        name: "create_plan".into(),
        args: args.into(),
    }));
    app.process_command(UiCommand::CompleteTool {
        id: "t1".into(),
        result: "saved".into(),
        success: true,
    });
    app.process_command(UiCommand::SetTodos(vec![
        todo("parse", "Parse", TodoState::InProgress),
        todo("tag", "Tag it", TodoState::Pending),
    ]));
    let card = (app.messages.iter().rev())
        .find(|message| message.activity_step().is_some())
        .map(|message| message.version().0)
        .unwrap();
    app.process_command(UiCommand::TurnStarted { prompt: None });
    assert!(app.open_plan_todo_menu(card, 1, (2, 2)));
    assert_eq!(items(&app), [MenuItem::Stop, MenuItem::SendToChannel]);
    app.pick_menu_item(MenuItem::Stop);
    assert!(
        matches!(events(&mut rx).as_slice(), [UiEvent::Cancel(agent)] if agent == "bb"),
        "Stop stops this agent's turn alone"
    );
}
