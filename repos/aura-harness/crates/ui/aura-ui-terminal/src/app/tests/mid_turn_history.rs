//! Opening a member whose turn started before the UI heard of it: the
//! chat the UI made of it off screen is only a stub (a stray `policy:`
//! line), so the switch asks for its history, which the session sends
//! marked busy; the load keeps what is live of the turn.

use super::*;
use crate::components::{Activity, ToolStatus};
use crate::events::ToolData;

const MEMBER: &str = "bb";

fn to_member(command: UiCommand) -> UiCommand {
    for_agent(MEMBER, command)
}

/// A finished `read_file` call of the record, use id `id`.
fn finished_call(id: &str) -> MessageData {
    MessageData {
        activity: Some(ActivityData::Tool {
            id: id.to_string(),
            name: "read_file".to_string(),
            args: "{}".to_string(),
            result: Some("contents".to_string()),
            is_error: false,
            duration_ms: Some(5),
            policy: Some("allowed by user_default.full_access".to_string()),
        }),
        ..MessageData::new(MessageRole::Assistant, "")
    }
}

/// The member's chat as its record has it: its task, a reply and a call.
fn history() -> Vec<MessageData> {
    vec![
        MessageData::new(MessageRole::User, "fix the bug"),
        MessageData::new(MessageRole::Assistant, "looking into it"),
        finished_call("t1"),
    ]
}

/// What the session sends for a busy agent the UI asked for.
fn load_busy(app: &mut App) {
    app.process_command(to_member(UiCommand::TurnStarted { prompt: None }));
    app.process_command(to_member(UiCommand::LoadConversation(history())));
}

/// The status and use id of every tool call on screen.
fn calls(app: &App) -> Vec<(String, ToolStatus)> {
    (app.messages.iter())
        .filter_map(|m| match m.activity_step() {
            Some(Activity::Tool(tool)) => Some((tool.id.clone(), tool.status)),
            _ => None,
        })
        .collect()
}

fn has_policy_line(app: &App) -> bool {
    app.messages
        .iter()
        .any(|m| m.content().starts_with("policy: "))
}

/// `aa` on screen; member `bb`, at work, heard of only through a policy
/// decision whose call the UI never saw.
fn app_with_stub_member() -> (App, mpsc::Receiver<UiEvent>) {
    let (mut app, rx) = app_with_agents();
    app.process_command(to_member(UiCommand::ToolPolicy {
        id: "t2".to_string(),
        tool: "run_command".to_string(),
        decision: "allowed by user_default.full_access".to_string(),
    }));
    (app, rx)
}

#[test]
fn opening_a_working_member_shows_its_history_not_its_stub() {
    let (mut app, mut rx) = app_with_stub_member();
    assert!(app.switch_on_screen(MEMBER));
    let asked = std::iter::from_fn(|| rx.try_recv().ok())
        .any(|event| matches!(&event, UiEvent::SelectAgent(id) if id == MEMBER));
    assert!(
        asked,
        "the stub chat is not its history, so it is asked for"
    );

    app.process_command(UiCommand::SetActiveAgent(MEMBER.to_string()));
    load_busy(&mut app);

    assert!(app.is_busy(), "its turn is in flight");
    assert!(!app.chat_loading(), "the history ends the wait");
    assert!(!has_policy_line(&app), "the stub goes");
    let shown: Vec<&str> = app.messages.iter().map(|m| m.content()).collect();
    assert_eq!(&shown[..2], ["fix the bug", "looking into it"]);
    assert_eq!(calls(&app), [("t1".to_string(), ToolStatus::Success)]);
}

#[test]
fn a_history_loaded_mid_turn_keeps_the_running_call() {
    let (mut app, _rx) = app_with_stub_member();
    assert!(app.switch_on_screen(MEMBER));
    app.process_command(UiCommand::SetActiveAgent(MEMBER.to_string()));
    load_busy(&mut app);
    app.process_command(to_member(UiCommand::ShowTool(ToolData {
        id: "t2".to_string(),
        name: "run_command".to_string(),
        args: "{}".to_string(),
    })));

    // A load again while it runs, as a cloud turn's copy reload does.
    app.process_command(to_member(UiCommand::LoadConversation(history())));
    assert_eq!(
        calls(&app),
        [
            ("t1".to_string(), ToolStatus::Success),
            ("t2".to_string(), ToolStatus::Running)
        ],
        "the running call stays, once, after the history"
    );
    assert!(!has_policy_line(&app));

    app.process_command(to_member(UiCommand::CompleteTool {
        id: "t2".to_string(),
        result: "ok".to_string(),
        success: true,
    }));
    assert_eq!(calls(&app)[1], ("t2".to_string(), ToolStatus::Success));
}

#[test]
fn a_history_loaded_while_idle_replaces_the_chat() {
    let (mut app, _rx) = app_with_agents();
    app.process_command(UiCommand::ShowTool(ToolData {
        id: "old".to_string(),
        name: "run_command".to_string(),
        args: "{}".to_string(),
    }));
    app.process_command(UiCommand::LoadConversation(history()));
    assert_eq!(app.messages.len(), 3);
    assert_eq!(calls(&app), [("t1".to_string(), ToolStatus::Success)]);
}

/// `#zode` open on its coordinator, then member `re`'s chat opened by a
/// click on its MEMBERS row, with nothing of it held: a member whose
/// turn began before the app started, as the session confirms it.
fn member_opened_from_members() -> (tempfile::TempDir, App) {
    let (dir, mut app, mut rx) = super::channel_member_chat::app_in_channel_with_events("co");
    app.set_channel_member_rows_area(Rect::new(81, 5, 28, 12));
    app.click_channel_member(88, 9);
    let asked: Vec<UiEvent> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
    assert!(
        asked
            .iter()
            .any(|event| matches!(event, UiEvent::SelectAgent(id) if id == "re")),
        "a chat not held is asked for, not focused: {asked:?}"
    );
    app.process_command(UiCommand::SetActiveAgent("re".to_string()));
    (dir, app)
}

/// The blank pane of a working member opened from MEMBERS: a session
/// that answers its select with only `ChatReady` (as before it sent a
/// working agent's history) leaves the chat empty and not busy, so it
/// says there are no messages while the member's row says it works.
/// The answer it sends now, busy then the history, shows the history.
#[test]
fn a_working_member_opened_from_members_is_never_a_blank_chat() {
    let (_dir, mut app) = member_opened_from_members();
    app.process_command(for_agent("re", UiCommand::ChatReady));
    assert_eq!(
        app.chat_empty_note(false),
        Some(crate::app::EMPTY_CHAT),
        "only ChatReady is the blank pane the user saw"
    );

    let (_dir, mut app) = member_opened_from_members();
    app.process_command(for_agent("re", UiCommand::TurnStarted { prompt: None }));
    app.process_command(for_agent("re", UiCommand::LoadConversation(history())));
    assert_eq!(app.member_chat().map(|m| m.id.as_str()), Some("re"));
    assert!(app.agent_busy("re"), "its turn is in flight");
    assert!(!app.chat_loading(), "the history ends the wait");
    assert_eq!(app.chat_empty_note(false), None);
    let shown: Vec<&str> = app.messages.iter().map(|m| m.content()).collect();
    assert_eq!(&shown[..2], ["fix the bug", "looking into it"]);
}
