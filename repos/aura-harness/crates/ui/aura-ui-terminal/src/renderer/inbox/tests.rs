use std::collections::HashSet;

use crate::app::ThreadView;
use crate::events::{AgentSummary, MailView, UiCommand};
use crate::{App, Theme};
use crate::{PaneTab, RecordsTab};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::{backend::TestBackend, Terminal};

fn render_rows(app: &mut App) -> Vec<String> {
    let mut terminal = Terminal::new(TestBackend::new(300, 40)).unwrap();
    terminal
        .draw(|frame| crate::renderer::render(frame, app, &Theme::cyber()))
        .unwrap();
    let buffer = terminal.backend().buffer();
    (0..buffer.area.height)
        .map(|y| {
            (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol())
                .collect()
        })
        .collect()
}

/// Left-click the first cell of `text` on screen.
fn click(app: &mut App, rows: &[String], text: &str) {
    press(app, rows, text, MouseButton::Left);
}

/// Press `button` on the first cell of `text` on screen.
fn press(app: &mut App, rows: &[String], text: &str, button: MouseButton) {
    let (column, row) = rows
        .iter()
        .enumerate()
        .find_map(|(y, row)| row.find(text).map(|x| (row[..x].chars().count(), y)))
        .unwrap_or_else(|| panic!("{text} not on screen"));
    app.handle_mouse(MouseEvent {
        kind: MouseEventKind::Down(button),
        column: u16::try_from(column).unwrap(),
        row: u16::try_from(row).unwrap(),
        modifiers: KeyModifiers::NONE,
    });
}

fn mail(id: u64, from: &str, to: &str, text: &str) -> MailView {
    MailView {
        id,
        thread_id: "t1".into(),
        subject: "Tokenizer review".into(),
        from_id: from.to_lowercase(),
        from_name: from.into(),
        to_id: to.to_lowercase(),
        to_name: to.into(),
        reply: id > 1,
        text: text.into(),
        sent_ms: 1_700_000_000_000 + id,
    }
}

#[test]
fn the_inbox_bar_counts_unread_threads() {
    let mut app = app_with_two_threads();
    app.select_pane_tab(PaneTab::Records(RecordsTab::Inbox));
    let screen = render_rows(&mut app).join("\n");
    assert!(screen.contains("INBOX"), "{screen}");
    assert!(screen.contains("2 NEW │"), "{screen}");
    assert!(!screen.contains("⏎ open"), "no keys: {screen}");
}

/// Columns before the first cell of `text` in `row`.
fn column_of(row: &str, text: &str) -> usize {
    let at = row
        .find(text)
        .unwrap_or_else(|| panic!("{text} not in {row}"));
    row[..at].chars().count()
}

/// The drawn row that holds `text`.
fn row_with<'a>(rows: &'a [String], text: &str) -> &'a str {
    rows.iter()
        .find(|row| row.contains(text))
        .unwrap_or_else(|| panic!("{text} not on screen:\n{}", rows.join("\n")))
}

/// The three cells of `row` before `subject`, where a thread row draws
/// its unread dot. Other panels share the screen row, so only this
/// stretch says whether the thread row has a chevron.
fn before_subject(row: &str, subject: &str) -> String {
    let column = column_of(row, subject);
    row.chars().skip(column - 3).take(3).collect()
}

#[test]
fn thread_rows_show_their_dot_subject_count_and_participants() {
    let mut app = app_with_two_threads();
    app.select_pane_tab(PaneTab::Records(RecordsTab::Inbox));
    let rows = render_rows(&mut app);
    let thread = row_with(&rows, "Tokenizer review");
    for part in [" ● Tokenizer review (2)", "Lead ↔ Scout"] {
        assert!(thread.contains(part), "{part} in {thread}");
    }
    let other = row_with(&rows, "Benchmark");
    assert!(
        other.contains(" ● Benchmark run (1)") && other.contains("Lead → Bench"),
        "{other}"
    );
}

#[test]
fn thread_rows_line_up_without_a_chevron() {
    let mut app = app_with_two_threads();
    app.select_pane_tab(PaneTab::Records(RecordsTab::Inbox));
    let rows = render_rows(&mut app);
    // Opening it marks it read, so its dot column turns blank while the
    // other thread keeps its dot.
    click(&mut app, &rows, "Tokenizer review");
    let rows = render_rows(&mut app);
    let read = row_with(&rows, "Tokenizer review (2)");
    let unread = row_with(&rows, "Benchmark run (1)");
    assert_eq!(before_subject(read, "Tokenizer review"), "   ", "{read}");
    assert_eq!(before_subject(unread, "Benchmark run"), " ● ", "{unread}");
    assert_eq!(
        column_of(read, "Tokenizer review"),
        column_of(unread, "Benchmark run"),
        "subjects line up:\n{read}\n{unread}"
    );
    let end = |row: &str, participants: &str, ms: u64| {
        let tail = format!("{participants}  {}", super::clock(ms));
        column_of(row, &tail) + tail.chars().count()
    };
    assert_eq!(
        end(read, "Lead ↔ Scout", 1_700_000_000_002),
        end(unread, "Lead → Bench", 1_600_000_000_000),
        "times line up:\n{read}\n{unread}"
    );
}

#[test]
fn unfolding_a_thread_lists_its_messages_under_it() {
    let mut app = app_with_two_threads();
    app.select_pane_tab(PaneTab::Records(RecordsTab::Inbox));
    let rows = render_rows(&mut app);
    // Its row's menu has the one item, which Enter picks.
    press(&mut app, &rows, "Tokenizer review", MouseButton::Right);
    app.handle_key(KeyEvent::from(KeyCode::Enter));
    let rows = render_rows(&mut app);
    let thread = row_with(&rows, "Tokenizer review (2)");
    assert_eq!(
        before_subject(thread, "Tokenizer review"),
        " ● ",
        "{thread}"
    );
    let subject = column_of(thread, "Tokenizer review");
    let first = row_with(&rows, "Lead → Scout   Please check");
    assert_eq!(
        column_of(first, "Lead → Scout"),
        subject + 2,
        "names sit past the reply column:\n{thread}\n{first}"
    );
    let reply = row_with(&rows, "Scout → Lead");
    assert!(
        reply.contains("↩ Scout → Lead   Found two issues:"),
        "{reply}"
    );
    assert_eq!(
        column_of(reply, "↩"),
        subject,
        "the reply marker sits under the subject:\n{thread}\n{reply}"
    );
}

#[test]
fn an_empty_inbox_says_so() {
    let mut app = App::new();
    app.select_pane_tab(PaneTab::Records(RecordsTab::Inbox));
    let screen = render_rows(&mut app).join("\n");
    assert!(
        screen.contains("No messages between agents yet."),
        "{screen}"
    );
    assert!(screen.contains("0 THREADS │"), "{screen}");
}

/// Lead on screen with thread t1 (two messages, the second a reply)
/// and thread t2 (one message to Bench), both unread.
fn app_with_two_threads() -> App {
    let mut app = App::new();
    app.process_command(UiCommand::SetAgents(vec![AgentSummary {
        id: "lead".into(),
        name: "Lead".into(),
        ..AgentSummary::default()
    }]));
    app.process_command(UiCommand::SetActiveAgent("lead".into()));
    for message in [
        mail(1, "Lead", "Scout", "Please check the tokenizer"),
        mail(2, "Scout", "Lead", "Found two issues:\n1. spaces"),
        MailView {
            thread_id: "t2".into(),
            subject: "Benchmark run".into(),
            // Older than t1, so t1 lists first and is highlighted.
            sent_ms: 1_600_000_000_000,
            ..mail(3, "Lead", "Bench", "Run the suite")
        },
    ] {
        app.process_command(UiCommand::AddMail(message));
    }
    app
}

#[test]
fn thread_view_folds_older_messages_and_unfolds_the_newest() {
    let mut app = App::new();
    app.process_command(UiCommand::SetAgents(vec![AgentSummary {
        id: "lead".into(),
        name: "Lead".into(),
        ..AgentSummary::default()
    }]));
    app.process_command(UiCommand::SetActiveAgent("lead".into()));
    app.process_command(UiCommand::AddMail(mail(
        1,
        "Lead",
        "Scout",
        "Please check the tokenizer",
    )));
    app.process_command(UiCommand::AddMail(mail(
        2,
        "Scout",
        "Lead",
        "Found two issues:\n1. spaces",
    )));
    app.select_pane_tab(PaneTab::Records(RecordsTab::Inbox));
    let rows = render_rows(&mut app);
    click(&mut app, &rows, "Tokenizer review");

    let rows = render_rows(&mut app);
    let screen = rows.join("\n");
    assert!(screen.contains("THREAD TOKENIZER REVIEW"), "{screen}");
    assert!(screen.contains("2 MESSAGES"), "{screen}");
    assert!(
        rows.iter()
            .any(|row| row.contains("▸  Lead → Scout · ")
                && row.contains("Please check the tokenizer")),
        "{screen}"
    );
    assert!(screen.contains("▾  Scout → Lead · "), "{screen}");
    assert!(screen.contains(" · reply"), "{screen}");
    assert!(screen.contains("   Found two issues:"), "{screen}");
    assert!(screen.contains("   1. spaces"), "{screen}");
    assert!(!screen.contains("n/p message"), "no keys: {screen}");

    // The drawn headers map clicks: the first header unfolds.
    click(&mut app, &rows, "▸  Lead");
    let screen = render_rows(&mut app).join("\n");
    assert!(screen.contains("▾  Lead → Scout"), "{screen}");
    assert!(screen.contains("   Please check the tokenizer"), "{screen}");
}

#[test]
fn an_unfolded_message_wraps_on_words_and_draws_markdown() {
    let mut app = App::new();
    app.process_command(UiCommand::AddMail(mail(
        1,
        "Lead",
        "Scout",
        "See **where** it lives: `repos/wilder` on GitHub and the toolchain files are still missing from the empty repository",
    )));
    let view = ThreadView {
        thread_id: "t1".into(),
        subject: "Tokenizer review".into(),
        unfolded: HashSet::from([1]),
        selected: Some(1),
    };
    let (lines, _) = super::thread_lines(&app, &view, 40, &Theme::cyber());
    let body: Vec<String> = lines
        .iter()
        .skip(1)
        .map(|line| {
            line.spans
                .iter()
                .map(|span| span.content.as_ref())
                .collect()
        })
        .collect();
    let joined = body.join("\n");
    assert!(!joined.contains("**"), "{joined}");
    assert!(!joined.contains('`'), "{joined}");
    for word in ["where", "repos/wilder", "GitHub", "toolchain", "repository"] {
        assert!(
            body.iter().any(|row| row.contains(word)),
            "{word} was split across rows:\n{joined}"
        );
    }
    assert!(body.len() > 1, "the long line should wrap:\n{joined}");
    for row in &body {
        assert!(
            super::display_width(row) <= 40,
            "row wider than the view: {row:?}"
        );
    }
    let code = lines.iter().skip(1).any(|line| {
        line.spans.iter().any(|span| {
            span.content.contains("repos/wilder")
                && span.style.bg == Some(Theme::cyber().colors.surface)
        })
    });
    assert!(code, "inline code keeps its shaded face:\n{joined}");
}
