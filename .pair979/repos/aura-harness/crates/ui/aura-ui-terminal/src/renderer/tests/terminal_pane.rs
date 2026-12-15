use super::*;

#[test]
fn test_long_command_wraps_at_the_last_column() {
    let mut app = app_with_model(None);
    app.set_shell_prompt("$ ");
    submit_message(&mut app, "/swarm");
    let command = format!("echo {}", "x".repeat(200));
    submit_message(&mut app, &format!("${command}"));
    let rows = render_rows(&mut app, 120);

    let start = rows.iter().position(|r| r.contains("│  $ echo x")).unwrap();
    let chars: Vec<char> = rows[start].chars().collect();
    let left = rows[start]
        .find("│  $ echo")
        .map(|i| rows[start][..i].chars().count());
    let left = left.unwrap();
    let right = left + 1 + chars[left + 1..].iter().position(|c| *c == '│').unwrap();
    let (text_x, text_width) = (left + 3, right - left - 5);
    let shown: String = rows[start..]
        .iter()
        .take_while(|r| r.contains('x'))
        .map(|r| r.chars().skip(text_x).take(text_width).collect::<String>())
        .collect();
    assert_eq!(shown.trim_end(), format!("$ {command}"), "wrapped mid-word");
}

#[test]
fn test_pane_shows_the_running_command_and_the_prompt_under_it() {
    let mut app = app_with_model(None);
    app.set_shell_prompt("[u@h d]$ ");
    submit_message(&mut app, "$sleep 5");
    let rows = render_rows(&mut app, 120);
    let screen = rows.join("\n");
    assert_eq!(screen.matches("[u@h d]$ ").count(), 2, "{screen}");
    assert!(!screen.contains("running sleep"), "{screen}");
    let command = rows
        .iter()
        .position(|row| row.contains("[u@h d]$ sleep 5"))
        .unwrap();
    let (_, chat_left, _) = chat_panel(&rows);
    let typed: String = rows[command + 1].chars().skip(chat_left + 3).collect();
    assert!(typed.starts_with("[u@h d]$ "), "{:?}", rows[command + 1]);
    assert!(app.is_busy(), "the command runs");
    assert!(
        !typed.contains('■') && app.input_stop_area().is_none(),
        "the terminal shows no stop button: {typed:?}"
    );
}

/// The stop button is the CHAT tab's only: switching to TERMINAL mid-turn
/// hides it and gives its columns back to the prompt, and switching back
/// shows it again.
#[test]
fn test_stop_button_shows_in_chat_and_not_in_terminal() {
    use crate::app::{ChatTab, PaneTab};
    use crate::App;

    let mut app = app_with_model(None);
    app.set_shell_prompt("$ ");
    let show = |app: &mut App, tab: ChatTab| {
        app.select_pane_tab(PaneTab::Chat(tab));
        assert_eq!(app.chat_tab(), tab, "the switch to {tab:?} was taken");
        render_rows(app, 120);
    };
    show(&mut app, ChatTab::Terminal);
    let idle_width = app.areas.input_wrap.expect("the prompt's width");
    show(&mut app, ChatTab::Chat);

    submit_message(&mut app, "hi");
    assert!(app.is_busy());
    render_rows(&mut app, 120);
    assert!(app.input_stop_area().is_some(), "CHAT shows it mid-turn");

    show(&mut app, ChatTab::Terminal);
    assert_eq!(app.input_stop_area(), None, "TERMINAL does not");
    assert_eq!(
        app.areas.input_wrap,
        Some(idle_width),
        "and leaves no gap where it was"
    );

    show(&mut app, ChatTab::Chat);
    assert!(app.input_stop_area().is_some(), "back in CHAT it shows");
    assert!(app.is_busy());
}

#[test]
fn test_user_prompt_renders_markdown_under_its_header() {
    use crate::components::{Message, MessageRole};

    let mut app = app_with_model(None);
    app.add_message(Message::new(
        MessageRole::User,
        "Read-only. Use `git show` here.\n\n- **first** item\n- second item",
    ));
    let screen = render_rows(&mut app, 100).join("\n");
    assert!(
        screen.contains("Read-only. Use git show here.") && !screen.contains("→ Read"),
        "{screen}"
    );
    assert!(screen.contains("• first item"), "{screen}");
    assert!(screen.contains("• second item"), "{screen}");
    assert!(!screen.contains("**"), "{screen}");
    assert!(!screen.contains('`'), "{screen}");
}

#[test]
fn test_terminal_pane_shows_only_commands_and_chat_hides_them() {
    use crate::components::{Message, MessageRole};
    use crate::events::UiCommand;
    use crossterm::event::{KeyCode, KeyEvent};

    let mut app = app_with_model(None);
    app.add_message(Message::new(MessageRole::User, "hello agent"));
    submit_message(&mut app, "$echo hi");
    app.process_command(UiCommand::CommandFinished {
        output: "hi\n".to_string(),
        exit_code: None,
    });
    app.process_command(UiCommand::Complete);

    let screen = render_rows(&mut app, 120).join("\n");
    assert_eq!(app.chat_tab(), crate::app::ChatTab::Terminal);
    assert!(screen.contains("echo hi"), "{screen}");
    assert!(!screen.contains("hello agent"), "{screen}");

    app.handle_key(KeyEvent::from(KeyCode::Esc));
    let screen = render_rows(&mut app, 120).join("\n");
    assert_eq!(app.chat_tab(), crate::app::ChatTab::Chat);
    assert!(screen.contains("hello agent"), "{screen}");
    assert!(!screen.contains("echo hi"), "{screen}");

    type_text(&mut app, "$");
    let screen = render_rows(&mut app, 120).join("\n");
    assert!(screen.contains("echo hi"), "history kept: {screen}");
}

#[test]
fn test_empty_terminal_pane_spells_out_no_keys() {
    let mut app = app_with_model(None);
    type_text(&mut app, "$");
    let screen = render_rows(&mut app, 120).join("\n");
    assert!(!screen.contains("Esc returns to chat"), "{screen}");
}

#[test]
fn test_outer_text_is_inset_to_panel_borders() {
    let width = 100;
    let rows = render_with_user(None, width);
    let last_col = |row: &str| row.trim_end().chars().count() - 1;
    // The outer borders run through columns 1 and width - 2; the header
    // keeps a column inside them, as the footer does inside the chat's.
    let inner_right = usize::from(width) - 3;

    assert!(rows[0].starts_with("  AURA"), "{:?}", rows[0]);
    // The header ends in the side toggle, a small button whose padding
    // is the last blank.
    assert_eq!(last_col(&rows[0]) + 1, inner_right, "{:?}", rows[0]);
    let (_, _, chat_right) = chat_panel(&rows);
    let status: Vec<char> = rows[rows.len() - 1].chars().collect();
    // The placement switch (`💻 local`) ends the footer.
    assert_eq!(status[chat_right - 1], 'l', "{status:?}");
    assert_eq!(status[chat_right], ' ', "{status:?}");
}
