//! Each chat tab's prompt keeps its own draft: a message typed on CHAT
//! never shows at the TERMINAL prompt, a command typed there never shows
//! on CHAT, and neither is lost by switching tabs or agents.

use super::*;
use crate::events::{AgentSummary, QueuedItemView, UiCommand};
use crossterm::event::{KeyCode, KeyEvent};

/// Agents `aa` and `bb` with `aa` on screen.
fn two_agents() -> App {
    let mut app = App::new();
    let agent = |id: &str| AgentSummary {
        id: id.to_string(),
        name: id.to_uppercase(),
        ..AgentSummary::default()
    };
    app.process_command(UiCommand::SetAgents(vec![agent("aa"), agent("bb")]));
    app.process_command(UiCommand::SetActiveAgent("aa".to_string()));
    app
}

fn type_text(app: &mut App, text: &str) {
    for c in text.chars() {
        app.handle_key(KeyEvent::from(KeyCode::Char(c)));
    }
}

fn switch_to(app: &mut App, agent_id: &str) {
    app.process_command(UiCommand::SetActiveAgent(agent_id.to_string()));
}

#[test]
fn chat_and_terminal_each_keep_their_own_draft() {
    let mut app = two_agents();
    type_text(&mut app, "hello agent");
    app.input.cursor_pos = 5;

    app.show_chat_tab(ChatTab::Terminal);
    assert!(app.input_is_command());
    assert_eq!(app.input(), "", "the message does not follow to TERMINAL");
    type_text(&mut app, "ls -la");

    app.show_chat_tab(ChatTab::Chat);
    assert!(!app.input_is_command());
    assert_eq!(app.input(), "hello agent", "CHAT shows its own draft");
    assert_eq!(app.input.cursor_pos, 5, "the cursor is where it was left");

    app.show_chat_tab(ChatTab::Terminal);
    assert_eq!(app.input(), "ls -la", "TERMINAL shows its own draft");
    assert_eq!(app.input.cursor_pos, "ls -la".len());
}

#[test]
fn leaving_the_terminal_with_esc_keeps_its_command_for_dollar() {
    let mut app = two_agents();
    app.handle_key(KeyEvent::from(KeyCode::Char('$')));
    type_text(&mut app, "make");
    app.handle_key(KeyEvent::from(KeyCode::Esc));
    assert_eq!(app.chat_tab(), ChatTab::Chat);
    assert_eq!(app.input(), "");

    app.handle_key(KeyEvent::from(KeyCode::Char('$')));
    assert_eq!(app.chat_tab(), ChatTab::Terminal);
    assert_eq!(app.input(), "make");
}

#[test]
fn the_tabs_that_send_messages_share_the_chat_draft() {
    let mut app = two_agents();
    type_text(&mut app, "a message");
    for tab in [ChatTab::Graph, ChatTab::Time, ChatTab::Log] {
        app.show_chat_tab(tab);
        assert_eq!(app.input(), "a message", "{tab:?}");
    }
    app.show_chat_tab(ChatTab::Terminal);
    assert_eq!(app.input(), "");
    app.show_chat_tab(ChatTab::Log);
    assert_eq!(app.input(), "a message");
}

#[test]
fn each_agent_keeps_both_drafts_across_switches() {
    let mut app = two_agents();
    type_text(&mut app, "aa message");
    app.show_chat_tab(ChatTab::Terminal);
    type_text(&mut app, "aa command");

    // From aa's TERMINAL to bb, never shown: CHAT, empty.
    switch_to(&mut app, "bb");
    assert_eq!(app.chat_tab(), ChatTab::Chat);
    assert_eq!(app.input(), "");
    type_text(&mut app, "bb message");
    app.show_chat_tab(ChatTab::Terminal);
    assert_eq!(app.input(), "", "aa's command stays with aa");
    type_text(&mut app, "bb command");

    // Terminal to terminal.
    switch_to(&mut app, "aa");
    assert_eq!(app.chat_tab(), ChatTab::Terminal);
    assert_eq!(app.input(), "aa command");
    app.show_chat_tab(ChatTab::Chat);
    assert_eq!(app.input(), "aa message");

    // Chat (aa) to terminal (bb), then chat to chat.
    switch_to(&mut app, "bb");
    assert_eq!(app.chat_tab(), ChatTab::Terminal);
    assert_eq!(app.input(), "bb command");
    app.show_chat_tab(ChatTab::Chat);
    assert_eq!(app.input(), "bb message");
    switch_to(&mut app, "aa");
    assert_eq!(app.input(), "aa message");
    app.show_chat_tab(ChatTab::Terminal);
    assert_eq!(app.input(), "aa command");
}

#[test]
fn a_draft_cleared_on_its_tab_stays_cleared() {
    let mut app = two_agents();
    type_text(&mut app, "gone soon");
    app.show_chat_tab(ChatTab::Terminal);
    app.show_chat_tab(ChatTab::Chat);
    app.input.text.clear();
    app.input.cursor_pos = 0;
    app.show_chat_tab(ChatTab::Terminal);
    app.show_chat_tab(ChatTab::Chat);
    assert_eq!(app.input(), "");
}

#[test]
fn a_queued_message_edit_is_given_up_not_carried_to_the_terminal() {
    let mut app = two_agents();
    app.process_command(UiCommand::SetQueue(vec![QueuedItemView {
        id: 1,
        text: "queued".to_string(),
        editable: true,
        urgent: false,
    }]));
    type_text(&mut app, "draft");
    app.start_queue_edit(1);
    assert!(app.editing_queued());
    assert_eq!(app.input(), "queued");

    app.show_chat_tab(ChatTab::Terminal);
    assert!(!app.editing_queued());
    assert_eq!(app.input(), "");
    app.show_chat_tab(ChatTab::Chat);
    assert_eq!(app.input(), "draft", "the draft the edit set aside");
}

#[test]
fn a_switch_drops_the_selection_of_the_text_it_put_aside() {
    let mut app = two_agents();
    type_text(&mut app, "select me");
    app.handle_key(KeyEvent::new(
        KeyCode::Char('a'),
        crossterm::event::KeyModifiers::CONTROL,
    ));
    assert!(app.input.selection.is_some());
    app.show_chat_tab(ChatTab::Terminal);
    assert!(app.input.selection.is_none());
}
