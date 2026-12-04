//! Where the input box sits in the Chat column ([`crate::app::InputSlot`]),
//! the rows a front end slides it along when the chat panel switches
//! between CHAT and TERMINAL. These are the two layouts it slides
//! between: the terminal itself switches at once.

use super::channel_member_chat::{channels_app_with_events, worker_chat_app};
use super::*;
use crate::app::{ChatTab, InputSlot, PaneTab};

/// The character of `rows` at column `x` of row `y`.
fn at(rows: &[String], x: u16, y: u16) -> char {
    rows[usize::from(y)]
        .chars()
        .nth(usize::from(x))
        .unwrap_or_else(|| panic!("no cell ({x}, {y}) in:\n{}", rows.join("\n")))
}

/// Draw `app` on `tab` and say where its input box sat.
fn draw_on(app: &mut crate::App, tab: ChatTab) -> (Vec<String>, InputSlot) {
    app.select_pane_tab(PaneTab::Chat(tab));
    assert_eq!(app.chat_tab(), tab);
    let rows = render_rows(app, 140);
    let slot = app
        .input_slot()
        .unwrap_or_else(|| panic!("no input slot in:\n{}", rows.join("\n")));
    (rows, slot)
}

/// On CHAT the rule is the `├──┤` right over the input's text and the
/// bottom row is the box's `└──┘`. On TERMINAL there is no rule, the old
/// rule row is the body's side border, and the column, the body's first
/// row and the bottom row are where they were.
fn check_both_layouts(app: &mut crate::App, placeholder: &str) {
    let (rows, chat) = draw_on(app, ChatTab::Chat);
    let screen = rows.join("\n");
    let rule = chat
        .rule
        .unwrap_or_else(|| panic!("no rule on CHAT:\n{screen}"));
    let right = chat.x + chat.width - 1;
    assert_eq!(at(&rows, chat.x, rule), '├', "{screen}");
    assert_eq!(at(&rows, right, rule), '┤', "{screen}");
    assert!(
        rows[usize::from(rule) + 1].contains(placeholder),
        "{screen}"
    );
    assert_eq!(at(&rows, chat.x, chat.bottom), '└', "{screen}");
    assert_eq!(at(&rows, right, chat.bottom), '┘', "{screen}");
    assert_eq!(at(&rows, chat.x + 1, chat.body - 1), '─', "{screen}");
    assert!(chat.body < rule && rule < chat.bottom, "{chat:?}");

    let (rows, terminal) = draw_on(app, ChatTab::Terminal);
    let screen = rows.join("\n");
    assert_eq!(terminal.rule, None, "{screen}");
    assert_eq!(
        InputSlot {
            rule: Some(rule),
            ..terminal
        },
        chat,
        "only the rule differs"
    );
    assert_eq!(at(&rows, terminal.x, rule), '│', "{screen}");
    assert_eq!(at(&rows, terminal.x, terminal.bottom), '└', "{screen}");

    let (_, again) = draw_on(app, ChatTab::Chat);
    assert_eq!(again, chat, "back on CHAT the box is where it was");
}

#[test]
fn an_agents_input_box_has_a_rule_on_chat_and_none_on_terminal() {
    let mut app = app_with_model(None);
    app.set_shell_prompt("$ ");
    check_both_layouts(&mut app, "Ask anything");
}

#[test]
fn a_channels_input_box_has_a_rule_on_chat_and_none_on_terminal() {
    let (mut app, _rx) = channels_app_with_events();
    app.set_shell_prompt("$ ");
    assert!(app.channel_open());
    check_both_layouts(&mut app, "");
}

#[test]
fn a_member_chats_input_box_has_a_rule_on_chat_and_none_on_terminal() {
    let (mut app, _rx) = worker_chat_app();
    app.set_shell_prompt("$ ");
    check_both_layouts(&mut app, "Message WK7");
}

/// With the to-do drawer open the rule is the drawer's bottom border, and
/// on TERMINAL the drawer closes the column on the bottom row.
#[test]
fn under_the_todo_drawer_the_rule_is_the_drawers_bottom_border() {
    use crate::events::{TodoState, UiCommand};
    let mut app = app_with_model(None);
    app.set_shell_prompt("$ ");
    app.process_command(UiCommand::SetTodos(vec![
        todo("Write the lexer", TodoState::InProgress),
        todo("Run the tests", TodoState::Pending),
    ]));
    check_both_layouts(&mut app, "Ask anything");

    let (rows, chat) = draw_on(&mut app, ChatTab::Chat);
    let rule = usize::from(chat.rule.expect("a rule"));
    let drawer = rows
        .iter()
        .position(|row| row.contains("Run the tests"))
        .unwrap_or_else(|| panic!("no drawer in:\n{}", rows.join("\n")));
    assert!(drawer < rule, "the drawer is above the box");

    let (rows, terminal) = draw_on(&mut app, ChatTab::Terminal);
    let drawer = rows
        .iter()
        .position(|row| row.contains("Run the tests"))
        .unwrap_or_else(|| panic!("no drawer in:\n{}", rows.join("\n")));
    assert!(drawer < usize::from(terminal.bottom));
}

#[test]
fn profile_has_no_input_slot() {
    let mut app = app_with_model(None);
    render_rows(&mut app, 140);
    assert!(app.input_slot().is_some());
    app.switch_shell_app(crate::ShellApp::Profile);
    render_rows(&mut app, 140);
    assert_eq!(app.input_slot(), None);
}
