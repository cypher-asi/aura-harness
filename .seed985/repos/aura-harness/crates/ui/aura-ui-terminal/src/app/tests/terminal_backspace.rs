//! Backspace at the TERMINAL prompt is the prompt's alone, as in a
//! terminal: it deletes before the cursor, or nothing on an empty line,
//! and never switches the chat panel back to CHAT. Esc and the tabs do.

use super::*;

/// Whether `app` still shows the TERMINAL tab with its prompt.
fn in_terminal(app: &App) -> bool {
    app.chat_tab() == ChatTab::Terminal && app.terminal_pane() && app.input_is_command()
}

#[test]
fn test_backspace_on_an_empty_terminal_line_stays_in_the_terminal() {
    let mut app = App::new();
    app.handle_key(key(KeyCode::Char('$')));
    app.handle_key(key(KeyCode::Char('l')));
    app.handle_key(key(KeyCode::Backspace));
    assert_eq!(app.input(), "");
    assert!(in_terminal(&app), "deleting text stays at the prompt");

    app.handle_key(key(KeyCode::Backspace));
    assert!(in_terminal(&app), "an empty line deletes nothing and stays");
    for modifiers in [KeyModifiers::CONTROL, KeyModifiers::ALT] {
        app.handle_key(KeyEvent::new(KeyCode::Backspace, modifiers));
        assert!(in_terminal(&app), "{modifiers:?}+Backspace stays too");
    }
    assert_eq!(app.input(), "");
}

#[test]
fn test_esc_leaves_the_terminal_prompt_and_its_draft_waits_there() {
    let mut app = App::new();
    app.handle_key(key(KeyCode::Char('$')));
    app.handle_key(key(KeyCode::Char('l')));
    app.handle_key(key(KeyCode::Esc));
    assert!(!app.input_is_command());
    assert!(!app.terminal_pane(), "back to the chat pane");
    assert_eq!(app.chat_tab(), ChatTab::Chat);
    assert_eq!(app.input(), "", "the command stays with TERMINAL");
    app.handle_key(key(KeyCode::Char('$')));
    assert!(in_terminal(&app));
    assert_eq!(app.input(), "l", "and comes back with it");
}

/// Backspace on an empty CHAT line deletes nothing and opens nothing:
/// `$` is the chat's one key into TERMINAL.
#[test]
fn test_backspace_on_an_empty_chat_line_stays_in_the_chat() {
    let mut app = App::new();
    app.handle_key(key(KeyCode::Backspace));
    assert_eq!(app.chat_tab(), ChatTab::Chat);
    assert!(!app.terminal_pane());
}

#[test]
fn test_backspace_in_a_members_empty_terminal_keeps_the_terminal_and_the_member() {
    let (_dir, mut app, _rx) = super::channel_member_chat::app_in_channel_with_events("co");
    app.open_channel_member(1);
    assert_eq!(app.member_chat().map(|m| m.id.as_str()), Some("re"));
    app.select_pane_tab(PaneTab::Chat(ChatTab::Terminal));
    assert!(in_terminal(&app));

    app.handle_key(key(KeyCode::Backspace));
    assert!(in_terminal(&app), "the member's terminal stays");
    assert_eq!(app.member_chat().map(|m| m.id.as_str()), Some("re"));
    assert_eq!(app.active_agent_id(), "re");
}
