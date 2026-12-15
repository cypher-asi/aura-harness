use super::*;

#[test]
fn test_scrolled_chat_stays_put_while_reply_streams() {
    use crate::components::{Message, MessageRole};
    use crate::events::UiCommand;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    let mut app = crate::App::new();
    for i in 0..40 {
        app.add_message(Message::new(
            MessageRole::Assistant,
            &format!("note {i:02}"),
        ));
    }
    render_rows(&mut app, 100);
    app.scroll_up(12);
    let notes = |rows: Vec<String>| -> Vec<(usize, String)> {
        rows.into_iter()
            .enumerate()
            .filter_map(|(y, row)| row.find("note ").map(|i| (y, row[i..i + 7].to_string())))
            .collect()
    };
    let before = render_rows(&mut app, 100);
    assert!(before.join("\n").contains("lines below"));

    app.process_command(UiCommand::StartStreaming);
    app.process_command(UiCommand::AppendText("first\nsecond\nthird".to_string()));
    let after = render_rows(&mut app, 100);
    let screen = after.join("\n");
    assert!(!screen.contains("third"), "{screen}");
    assert!(screen.contains("lines below"), "{screen}");
    assert_eq!(notes(after), notes(before));

    app.handle_key(KeyEvent::new(KeyCode::End, KeyModifiers::CONTROL));
    let screen = render_rows(&mut app, 100).join("\n");
    assert!(screen.contains("third"), "{screen}");
    assert!(!screen.contains("lines below"), "{screen}");
}

#[test]
fn test_cached_chat_lines_follow_message_edits() {
    use crate::components::{Message, MessageRole};
    use crate::events::UiCommand;

    let mut app = crate::App::new();
    app.process_command(UiCommand::StartStreaming);
    app.process_command(UiCommand::AppendText("draft".to_string()));
    render_rows(&mut app, 100);
    app.process_command(UiCommand::AppendText(" reply".to_string()));
    app.add_message(Message::new(MessageRole::User, "next"));
    app.scroll_chat_to_top();
    let screen = render_rows(&mut app, 100).join("\n");
    assert!(screen.contains("draft reply"), "{screen}");
    assert!(screen.contains("next"), "{screen}");

    let narrow = render_rows(&mut app, 60).join("\n");
    assert!(narrow.contains("draft reply"), "{narrow}");
}

/// The rows the runway under the chat's end keeps blank at least, as
/// last drawn.
fn least_runway(app: &crate::App) -> usize {
    let text = app.areas.chat_text.expect("the chat is drawn");
    usize::from(text.height) / crate::view::chat::RUNWAY_SHARE
}

#[test]
fn test_chat_bottom_puts_the_latest_prompt_on_top_with_the_runway_under() {
    use crate::components::{Message, MessageRole};

    let mut app = crate::App::new();
    for i in 0..40 {
        app.add_message(Message::new(
            MessageRole::Assistant,
            &format!("note {i:02}"),
        ));
    }
    app.add_message(Message::new(MessageRole::User, "latest prompt"));
    app.add_message(Message::new(MessageRole::Assistant, "short reply"));
    let rows = render_rows(&mut app, 100);
    let screen = rows.join("\n");
    assert!(
        rows_under(&rows, "short reply").1 > least_runway(&app),
        "{screen}"
    );
    assert!(screen.contains("latest prompt"), "{screen}");
    assert!(
        !screen.contains("note 39"),
        "the history above the prompt:\n{screen}"
    );
    assert!(!screen.contains("lines below"), "{screen}");

    // The runway is part of what scrolls, and no line below: scrolled up
    // a little, the history comes back and nothing counts below.
    app.scroll_up(4);
    let screen = render_rows(&mut app, 100).join("\n");
    assert!(screen.contains("note 39"), "{screen}");
    assert!(!screen.contains("lines below"), "{screen}");
}

/// The row of `needle` in `rows`, and how many blank rows lie between it
/// and the chat's bottom border.
pub(super) fn rows_under(rows: &[String], needle: &str) -> (usize, usize) {
    let screen = rows.join("\n");
    let row = rows
        .iter()
        .position(|row| row.contains(needle))
        .unwrap_or_else(|| panic!("{needle:?} not in:\n{screen}"));
    let column = rows[row][..rows[row].find(needle).unwrap()].chars().count();
    let border = (row + 1..rows.len())
        .find(|&y| rows[y].chars().nth(column) == Some('─'))
        .unwrap_or_else(|| panic!("no border below {needle:?}:\n{screen}"));
    let blank = |row: &String| {
        row.chars()
            .skip(column)
            .take(needle.chars().count())
            .all(|c| c == ' ')
    };
    assert!(
        rows[row + 1..border].iter().all(blank),
        "only blank rows below {needle:?}:\n{screen}"
    );
    (row, border - row - 1)
}

#[test]
fn test_a_streaming_reply_ends_the_runway_over_the_bottom_border_once_it_fills_it() {
    use crate::components::{Message, MessageRole};
    use crate::events::UiCommand;

    let mut app = crate::App::new();
    app.add_message(Message::new(MessageRole::User, "fix the login bug"));
    app.process_command(UiCommand::StartStreaming);
    app.process_command(UiCommand::AppendText("line 00".to_string()));
    let rows = render_rows(&mut app, 100);
    let (_, under) = rows_under(&rows, "line 00");
    assert!(under > 1, "a short reply leaves the rest blank");

    let mut filled = false;
    for i in 1..40 {
        app.process_command(UiCommand::AppendText(format!("\n\nline {i:02}")));
        let rows = render_rows(&mut app, 100);
        let screen = rows.join("\n");
        let (_, under) = rows_under(&rows, &format!("line {i:02}"));
        assert!(!screen.contains("lines below"), "{screen}");
        let runway = least_runway(&app);
        if filled {
            assert_eq!(under, runway, "it follows the end:\n{screen}");
        }
        assert!(under >= runway, "the runway under it:\n{screen}");
        filled |= under == runway;
    }
    assert!(filled, "the reply filled the chat down to the runway");

    // Under the last line is the runway, then the border: scrolled up
    // past it, the lines under the view are counted.
    app.scroll_up(least_runway(&app) + 2);
    let screen = render_rows(&mut app, 100).join("\n");
    assert!(screen.contains(" ↓ 2 lines below "), "{screen}");
    assert!(!screen.contains("line 39"), "{screen}");
}

#[test]
fn test_terminal_output_runs_to_the_bottom_row() {
    use crate::events::UiCommand;

    let mut app = app_with_model(None);
    submit_message(&mut app, "$seq");
    let output: String = (0..60).map(|n| format!("line {n:02}\n")).collect();
    app.process_command(UiCommand::CommandFinished {
        output,
        exit_code: None,
    });
    app.process_command(UiCommand::Complete);
    assert_eq!(app.chat_tab(), crate::app::ChatTab::Terminal);
    let rows = render_rows(&mut app, 120);
    let screen = rows.join("\n");
    // The last line, then the prompt on the body's last row, then the
    // panel's bottom border.
    let last = rows.iter().position(|row| row.contains("line 59")).unwrap();
    assert!(rows[last + 1].contains("]$ "), "{screen}");
    let column = rows[last][..rows[last].find("line 59").unwrap()]
        .chars()
        .count();
    assert_eq!(rows[last + 2].chars().nth(column), Some('─'), "{screen}");
}

#[test]
fn test_chat_runs_from_under_its_top_border_to_the_bottom_border() {
    use crate::components::{Message, MessageRole};

    let mut app = crate::App::new();
    app.add_message(Message::new(MessageRole::User, "prompt"));
    let reply: Vec<String> = (0..60).map(|i| format!("line {i:02}")).collect();
    app.add_message(Message::new(MessageRole::Assistant, &reply.join("\n\n")));
    let rows = render_rows(&mut app, 100);
    let screen = rows.join("\n");
    let last = rows
        .iter()
        .position(|row| row.contains("line 59"))
        .unwrap_or_else(|| panic!("last line not in:\n{screen}"));
    let column = rows[last][..rows[last].find("line 59").unwrap()]
        .chars()
        .count();
    let border = |row: &String| row.chars().nth(column) == Some('─');
    let runway = least_runway(&app);
    assert!(
        (last + 1..=last + runway).all(|y| rows[y].chars().nth(column) == Some(' ')),
        "the runway under the last line:\n{screen}"
    );
    assert!(
        border(&rows[last + runway + 1]),
        "the runway down to the border:\n{screen}"
    );
    assert!(!screen.contains("lines below"), "{screen}");

    // Scrolled up past the runway, the text runs down to the border.
    app.scroll_up(runway + 1);
    let rows = render_rows(&mut app, 100);
    let screen = rows.join("\n");
    let shown = rows
        .iter()
        .rposition(|row| row.contains("line "))
        .unwrap_or_else(|| panic!("the reply:\n{screen}"));
    assert!(
        border(&rows[shown + 1]) || border(&rows[shown + 2]),
        "down to the border:\n{screen}"
    );

    app.scroll_chat_to_top();
    let rows = render_rows(&mut app, 100);
    let screen = rows.join("\n");
    let first = rows
        .iter()
        .position(|row| row.contains("prompt"))
        .unwrap_or_else(|| panic!("the prompt at the top:\n{screen}"));
    // Above the prompt: its header, then the panel's top border. The
    // body starts on the row under that border.
    assert!(rows[first - 1].contains("You "), "headed:\n{screen}");
    assert!(
        border(&rows[first - 3]),
        "a gap between the top border and the header:\n{screen}"
    );
    assert!(!border(&rows[first - 2]), "{screen}");
}

#[test]
fn test_command_input_is_highlighted() {
    let theme = test_theme();
    let mut app = app_with_model(None);
    type_text(&mut app, "$echo -n hi");
    let buffer = render_buffer(&mut app, 120);
    let input_y = row_of(&buffer, "]$ echo -n hi");

    let (_, program) = find_cell(&buffer, input_y, "echo").unwrap();
    assert_eq!(program.fg, Some(theme.colors.success));
    assert!(!program.add_modifier.contains(Modifier::BOLD));
    let (_, flag) = find_cell(&buffer, input_y, "-n").unwrap();
    assert_eq!(flag.fg, Some(theme.colors.warning));
}

#[test]
fn test_prose_input_is_in_the_reply_color() {
    let theme = test_theme();
    let mut app = app_with_model(None);
    type_text(&mut app, "please explain");
    let buffer = render_buffer(&mut app, 120);

    let (_, style) = find_cell(&buffer, buffer.area.height - 3, "please").unwrap();
    assert_eq!(style.fg, Some(theme.colors.text));
}

#[test]
fn test_command_output_renders_like_a_terminal() {
    use crate::events::UiCommand;

    let theme = test_theme();
    let mut app = app_with_model(None);
    app.set_shell_prompt("[u@h d]$ ");
    submit_message(&mut app, "$ls -la");
    app.process_command(UiCommand::CommandFinished {
        output: "total 0\ndrwxr-xr-x  2 u u  40 \x1b[01;34msrc\x1b[0m\n".to_string(),
        exit_code: None,
    });
    app.process_command(UiCommand::Complete);

    let buffer = render_buffer(&mut app, 120);
    let rows = render_rows(&mut app, 120);
    let screen = rows.join("\n");
    let echo = rows
        .iter()
        .position(|r| r.contains("[u@h d]$ ls -la"))
        .unwrap();
    assert!(!screen.contains("YOU  "), "{screen}");
    let total = &rows[echo + 1];
    let listing = &rows[echo + 2];
    assert!(total.contains("total 0"), "{total:?}");
    assert!(listing.contains("drwxr-xr-x  2 u u  40 src"), "{listing:?}");
    // The next prompt follows the output, as a terminal's does.
    let next = &rows[echo + 3];
    assert_eq!(next.matches("[u@h d]$ ").count(), 1, "{next:?}");
    assert!(!next.contains("ls -la"), "{next:?}");
    assert!(!screen.contains('\x1b'));
    let column = |row: &str, needle: &str| row.find(needle).map(|i| row[..i].chars().count());
    assert_eq!(
        column(total, "total"),
        column(&rows[echo], "[u@h d]"),
        "output starts at the prompt's column"
    );

    let y = u16::try_from(echo + 2).unwrap();
    let (_, dir) = find_cell(&buffer, y, "src").unwrap();
    assert_eq!(dir.fg, Some(theme.colors.success));
    assert!(!dir.add_modifier.contains(Modifier::BOLD));
    let (_, plain) = find_cell(&buffer, y, "drwx").unwrap();
    assert_eq!(plain.fg, Some(theme.colors.foreground));
}

#[test]
fn test_failed_command_shows_exit_code() {
    use crate::events::UiCommand;

    let mut app = app_with_model(None);
    submit_message(&mut app, "$false");
    app.process_command(UiCommand::CommandFinished {
        output: String::new(),
        exit_code: Some(1),
    });

    let rows = render_rows(&mut app, 120);
    let echo = rows.iter().position(|r| r.contains("]$ false")).unwrap();
    assert!(rows[echo + 1].contains("exit 1"), "{:?}", rows[echo + 1]);
}

#[test]
fn test_chat_opens_at_last_message_on_startup() {
    use crate::components::MessageRole;
    use crate::events::{MessageData, UiCommand};

    let history = |tag: &str| {
        (0..40)
            .map(|i| MessageData::new(MessageRole::User, format!("{tag} {i}")))
            .collect()
    };
    let shows = |rows: &[String], text: &str| rows.iter().any(|r| r.contains(&format!("{text} ")));

    let (tx, rx) = tokio::sync::mpsc::channel(200);
    let mut app = crate::App::new().with_command_receiver(rx);
    tx.try_send(UiCommand::LoadConversation(history("first")))
        .unwrap();
    app.tick();
    let rows = render_rows(&mut app, 120);
    assert!(shows(&rows, "first 39"), "{}", rows.join("\n"));
    assert!(!shows(&rows, "first 0"), "{}", rows.join("\n"));

    // Opening another chat after scrolling this one up starts at its end too.
    app.scroll_up(30);
    render_rows(&mut app, 120);
    tx.try_send(UiCommand::LoadConversation(history("second")))
        .unwrap();
    app.tick();
    let rows = render_rows(&mut app, 120);
    assert!(shows(&rows, "second 39"), "{}", rows.join("\n"));
}
