//! QUEUE's agent codes as links: the code at the right end of an entry's
//! first row is the chat's agent link (#175) when the app can open that
//! agent, underlined in the accent under the pointer, and a
//! click opens it; one it can't open stays plain. The branch link is
//! unchanged beside it.

use super::channel_queue::{queue_app_with_events, send_queue, zode_queue, TALL};
use super::*;
use crate::events::{AgentSummary, MergeQueueView, UiCommand, UiEvent};
use crossterm::event::{MouseButton, MouseEventKind};
use ratatui::buffer::Buffer;

/// `#zode`'s queue, the newest entry pushed by `RE36`, a listed agent,
/// the next by `RUS999`, which nobody here has, in a repo on GitHub.
fn queue_with_agents() -> MergeQueueView {
    let mut queue = zode_queue();
    queue.web = Some("https://github.com/o/r".to_string());
    queue.entries[0].agent = Some("RE36".to_string());
    queue.entries[1].agent = Some("RUS999".to_string());
    queue
}

/// QUEUE with that queue, `RE36` a listed rust-engineer, and the events
/// the app sends.
fn app() -> (crate::App, tokio::sync::mpsc::Receiver<UiEvent>) {
    let (mut app, rx) = queue_app_with_events();
    app.process_command(UiCommand::SetAgents(vec![AgentSummary {
        id: "re".to_string(),
        name: "rust-engineer #36".to_string(),
        code: Some("RE36".to_string()),
        definition: Some("rust-engineer".to_string()),
        running: true,
        ..AgentSummary::default()
    }]));
    send_queue(&mut app, queue_with_agents());
    (app, rx)
}

fn draw(app: &mut crate::App) -> Buffer {
    super::channel_queue::queue_buffer(app, &test_theme())
}

/// Where the code `code` starts on the first row of the entry titled
/// `title`.
fn code_cell(buffer: &Buffer, title: &str, code: &str) -> (u16, u16) {
    let y = row_of(buffer, title);
    let (x, _) = find_cell(buffer, y, code).unwrap_or_else(|| panic!("no {code} by {title}"));
    (x, y)
}

#[test]
fn test_an_agent_the_app_can_open_lights_in_the_accent_without_a_label() {
    let (mut app, _rx) = app();
    let theme = test_theme();
    let buffer = draw(&mut app);
    let at = code_cell(&buffer, "lexer", "RE36");
    let rest = &buffer[at];
    assert!(
        !rest.modifier.contains(Modifier::UNDERLINED),
        "plain at rest"
    );
    assert_eq!(rest.fg, theme.colors.muted, "muted at rest");

    mouse_at(&mut app, MouseEventKind::Moved, at);
    assert!(app.hovers_link(), "a hand over the code");
    let lit = draw(&mut app);
    for x in at.0..at.0 + 4 {
        let cell = &lit[(x, at.1)];
        assert!(
            cell.modifier.contains(Modifier::UNDERLINED),
            "underlined at {x}"
        );
        assert_eq!(cell.fg, theme.colors.success, "the accent at {x}");
    }
    let below: String = (0..lit.area.width)
        .map(|x| lit[(x, at.1 + 1)].symbol())
        .collect();
    assert!(!below.contains("rust-engineer"), "no hover label: {below}");

    // The title beside it is no link: the entry lights, the code does not.
    let (title, _) = find_cell(&lit, at.1, "lexer").unwrap();
    mouse_at(&mut app, MouseEventKind::Moved, (title, at.1));
    assert!(!app.hovers_link(), "the title is no link");
    let off = draw(&mut app);
    assert!(!off[at].modifier.contains(Modifier::UNDERLINED));
}

#[test]
fn test_a_click_on_the_agent_opens_it_and_no_browser() {
    let (mut app, mut rx) = app();
    let buffer = draw(&mut app);
    super::channel_queue::sent(&mut rx);
    let at = code_cell(&buffer, "lexer", "RE36");
    mouse_at(&mut app, MouseEventKind::Down(MouseButton::Left), at);
    let events = super::channel_queue::sent(&mut rx);
    assert!(
        events.iter().any(|event| matches!(
            event,
            UiEvent::SelectAgent(id) | UiEvent::FocusAgent(id) if id == "re"
        )),
        "{events:?}"
    );
    assert!(app.opened_links().is_empty(), "never the system's opener");
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, UiEvent::QueueAction { .. })),
        "no queue action"
    );
}

#[test]
fn test_an_agent_the_app_cant_open_stays_plain_and_opens_nothing() {
    let (mut app, mut rx) = app();
    let buffer = draw(&mut app);
    super::channel_queue::sent(&mut rx);
    let at = code_cell(&buffer, "escapes", "RUS999");
    mouse_at(&mut app, MouseEventKind::Moved, at);
    assert!(!app.hovers_link(), "no hand over an agent it can't open");
    let lit = draw(&mut app);
    assert!(!lit[at].modifier.contains(Modifier::UNDERLINED));
    assert_ne!(lit[at].fg, test_theme().colors.success);
    mouse_at(&mut app, MouseEventKind::Down(MouseButton::Left), at);
    let events = super::channel_queue::sent(&mut rx);
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, UiEvent::SelectAgent(_) | UiEvent::FocusAgent(_))),
        "{events:?}"
    );
    assert!(app.opened_links().is_empty());
}

#[test]
fn test_the_branch_link_still_opens_github_beside_an_agent_link() {
    let (mut app, mut rx) = app();
    let rows = render_rows_sized(&mut app, 140, TALL);
    let row = line_with(&rows, "feat/lexer");
    let x = u16::try_from(char_column(&rows[row], "feat/lexer")).unwrap();
    mouse_at(
        &mut app,
        MouseEventKind::Down(MouseButton::Left),
        (x, u16::try_from(row).unwrap()),
    );
    assert_eq!(
        app.opened_links(),
        ["https://github.com/o/r/tree/feat/lexer"]
    );
    let events = super::channel_queue::sent(&mut rx);
    assert!(!events
        .iter()
        .any(|event| matches!(event, UiEvent::SelectAgent(_) | UiEvent::FocusAgent(_))));
}

#[test]
fn test_the_detail_names_the_agent_by_the_same_link() {
    let (mut app, mut rx) = app();
    super::channel_queue::open_entry(&mut app, "lexer");
    let buffer = draw(&mut app);
    let y = (0..buffer.area.height)
        .find(|&y| super::channel_queue::row_text(&buffer, y).contains("Agent"))
        .unwrap();
    let (x, _) = find_cell(&buffer, y, "RE36").unwrap();
    super::channel_queue::sent(&mut rx);
    mouse_at(&mut app, MouseEventKind::Moved, (x, y));
    assert!(app.hovers_link(), "a hand over the detail's agent");
    mouse_at(&mut app, MouseEventKind::Down(MouseButton::Left), (x, y));
    let events = super::channel_queue::sent(&mut rx);
    assert!(
        events.iter().any(|event| matches!(
            event,
            UiEvent::SelectAgent(id) | UiEvent::FocusAgent(id) if id == "re"
        )),
        "{events:?}"
    );
}
