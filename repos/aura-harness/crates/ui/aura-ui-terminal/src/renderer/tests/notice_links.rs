//! Web addresses in the harness's own chat lines are links: a notice, a
//! warning, an error, and a longer system message such as `/login`'s
//! sign-in notice, whose long URL shows as its short text, opens whole
//! and is copied whole.

use super::*;
use crate::components::{Message, MessageRole};
use crate::events::UiCommand;
use crossterm::event::{MouseButton, MouseEventKind};
use ratatui::buffer::Buffer;

/// The sign-in URL `/login` shows, its query percent-encoded.
const LOGIN_URL: &str = "https://claude.ai/oauth/authorize?code=true&client_id=9d1c250a-e61b-44d9-88ed-5944d1962f5e&response_type=code&redirect_uri=https%3A%2F%2Fconsole.anthropic.com%2Foauth%2Fcode%2Fcallback&scope=org%3Acreate_api_key+user%3Aprofile+user%3Ainference&code_challenge=Xk3q-9bZ_yVt0sPq1mN2oR4uW6eA8cD0fG2hJ4kL6mN&code_challenge_method=S256&state=f0e1d2c3b4a5968778695a4b3c2d1e0f";

/// A screen whose chat is narrower than the sign-in URL.
const SCREEN: u16 = 160;

fn click(app: &mut crate::App, at: (u16, u16)) {
    mouse_at(app, MouseEventKind::Down(MouseButton::Left), at);
    mouse_at(app, MouseEventKind::Up(MouseButton::Left), at);
}

fn right_click(app: &mut crate::App, at: (u16, u16)) {
    mouse_at(app, MouseEventKind::Down(MouseButton::Right), at);
    mouse_at(app, MouseEventKind::Up(MouseButton::Right), at);
}

/// The sign-in notice `/login` shows when it opened the browser.
fn login_app() -> crate::App {
    let mut app = crate::App::new();
    let text = format!(
        "Sign-in: Opened in your browser to sign in to Claude:\n{LOGIN_URL}\nWaiting for the browser to finish (on another machine? use /login claude paste)."
    );
    app.add_message(Message::new(MessageRole::System, &text));
    app
}

/// What the sign-in URL shows: its host and path, cut short.
const SHORT: &str = "claude.ai/oauth/authorize";

/// The row and first column of the sign-in URL's short text.
fn short_link(buffer: &Buffer) -> (u16, u16) {
    let row = row_of(buffer, SHORT);
    let (x, _) = find_cell(buffer, row, SHORT).unwrap();
    (row, x)
}

fn underlined(buffer: &Buffer, (y, x): (u16, u16)) -> bool {
    let width = u16::try_from(SHORT.chars().count()).unwrap();
    (x..x + width).all(|x| buffer[(x, y)].modifier.contains(Modifier::UNDERLINED))
}

#[test]
fn a_url_in_a_warning_or_an_error_is_a_link() {
    for command in [
        UiCommand::ShowWarning("rate limited, see https://example.com/limits.".to_string()),
        UiCommand::ShowError("failed: details at https://example.com/limits".to_string()),
    ] {
        let mut app = crate::App::new();
        app.process_command(command);
        let buffer = render_buffer(&mut app, 160);
        let row = row_of(&buffer, "example.com/limits");
        let (column, style) = find_cell(&buffer, row, "https://example.com").unwrap();
        assert_eq!(style.fg, Some(test_theme().colors.muted), "gray as a link");
        assert!(
            !style.add_modifier.contains(Modifier::UNDERLINED),
            "not at rest"
        );
        mouse_at(&mut app, MouseEventKind::Moved, (column + 3, row));
        assert!(app.hovers_link());
        click(&mut app, (column + 3, row));
        assert_eq!(
            app.opened_links(),
            ["https://example.com/limits"],
            "the full stop left out"
        );
    }
}

#[test]
fn an_errors_text_stays_red_around_its_gray_link() {
    let mut app = crate::App::new();
    app.process_command(UiCommand::ShowError(
        "failed: see https://example.com/x".to_string(),
    ));
    let buffer = render_buffer(&mut app, 160);
    let row = row_of(&buffer, "example.com/x");
    let (_, words) = find_cell(&buffer, row, "failed").unwrap();
    let (_, link) = find_cell(&buffer, row, "https://").unwrap();
    assert_eq!(
        words.fg,
        Some(crate::renderer::failure_color(&test_theme()))
    );
    assert_eq!(link.fg, Some(test_theme().colors.muted));
}

#[test]
fn the_login_url_is_one_short_link_that_opens_whole() {
    let mut app = login_app();
    let buffer = render_buffer(&mut app, SCREEN);
    let rows = render_rows(&mut app, SCREEN);
    let screen = rows.join("\n");
    assert!(
        !screen.contains("client_id"),
        "the raw URL is not drawn:\n{screen}"
    );
    assert!(
        screen.contains("claude.ai/oauth/authorize\u{2026}"),
        "{screen}"
    );
    let at = short_link(&buffer);
    assert!(!underlined(&buffer, at), "plain at rest");

    // The pointer on it underlines it, and only it.
    mouse_at(&mut app, MouseEventKind::Moved, (at.1 + 3, at.0));
    let lit = render_buffer(&mut app, SCREEN);
    assert!(underlined(&lit, at));
    let words = row_of(&lit, "Waiting for the browser");
    let (x, _) = find_cell(&lit, words, "Waiting").unwrap();
    assert!(
        !lit[(x, words)].modifier.contains(Modifier::UNDERLINED),
        "only the URL"
    );

    // A click opens it whole, its escapes as they are.
    click(&mut app, (at.1 + 3, at.0));
    assert_eq!(app.opened_links(), [LOGIN_URL]);
    assert!(
        app.opened_links()[0].contains("https%3A%2F%2Fconsole"),
        "%-escapes kept"
    );
}

#[test]
fn the_sign_in_notice_leads_with_its_label_and_hangs_its_lines() {
    let mut app = login_app();
    let buffer = render_buffer(&mut app, SCREEN);
    let first = row_of(&buffer, "Opened in your browser");
    let (label, _) = find_cell(&buffer, first, "Sign-in").unwrap();
    let (words, _) = find_cell(&buffer, first, "Opened").unwrap();
    assert_eq!(words, label + 9, "two blanks after the label");
    let (link_row, link_x) = short_link(&buffer);
    assert_eq!(
        (link_row, link_x),
        (first + 1, words),
        "hangs under the words"
    );
    let waiting = row_of(&buffer, "Waiting for the browser");
    let (x, _) = find_cell(&buffer, waiting, "Waiting").unwrap();
    assert_eq!((waiting, x), (first + 2, words));
    let rows = render_rows(&mut app, SCREEN);
    assert!(
        rows.iter().all(|row| !row.contains("* ")),
        "no `* ` lead:\n{}",
        rows.join("\n")
    );
}

#[test]
fn a_right_click_on_the_url_copies_it_whole() {
    let mut app = login_app();
    let buffer = render_buffer(&mut app, SCREEN);
    let (row, x) = short_link(&buffer);
    right_click(&mut app, (x + 2, row));
    let copied = app.take_copy_text(&buffer).expect("the link to copy");
    assert_eq!(copied, LOGIN_URL, "the whole address, not its short text");
    assert!(app.opened_links().is_empty(), "copied, not opened");

    // On the words around it a right click copies nothing.
    let words = row_of(&buffer, "Waiting for the browser");
    let (x, _) = find_cell(&buffer, words, "Waiting").unwrap();
    right_click(&mut app, (x + 1, words));
    assert_eq!(app.take_copy_text(&buffer), None);
}

#[test]
fn notice_lines_keep_their_breaks_and_number_each_url() {
    let theme = test_theme();
    let (lines, links) = crate::renderer::segments::linked_prefixed_lines(
        ("✗ ", theme.colors.muted),
        "see https://a.dev and https://b.dev/x\nthen https://a.dev",
        theme.colors.foreground,
        80,
        &theme,
    );
    let text: Vec<String> = lines.iter().map(ToString::to_string).collect();
    assert_eq!(
        text,
        [
            "✗ see https://a.dev and https://b.dev/x",
            "  then https://a.dev"
        ]
    );
    let found: Vec<(usize, u16, usize, &str)> = links
        .iter()
        .map(|hit| (hit.line, hit.x, hit.link, &*hit.url))
        .collect();
    assert_eq!(
        found,
        [
            (0, 6, 0, "https://a.dev"),
            (0, 24, 1, "https://b.dev/x"),
            (1, 7, 2, "https://a.dev"),
        ]
    );
}
