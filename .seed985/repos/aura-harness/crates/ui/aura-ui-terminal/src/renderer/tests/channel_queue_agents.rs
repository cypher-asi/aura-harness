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

    // The title beside it is the merge card's link: the code is back at
    // rest.
    let (title, _) = find_cell(&lit, at.1, "lexer").unwrap();
    mouse_at(&mut app, MouseEventKind::Moved, (title, at.1));
    assert!(
        app.hovered_merge_card().is_some(),
        "the title shows the card"
    );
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
    mouse_at(&mut app, MouseEventKind::Up(MouseButton::Left), at);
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
    mouse_at(&mut app, MouseEventKind::Up(MouseButton::Left), at);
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
fn test_the_branch_beside_an_agent_link_opens_the_details_not_the_agent() {
    let (mut app, mut rx) = app();
    let rows = render_rows_sized(&mut app, 140, TALL);
    let row = line_with(&rows, "feat/lexer");
    let x = u16::try_from(char_column(&rows[row], "feat/lexer")).unwrap();
    mouse_at(
        &mut app,
        MouseEventKind::Down(MouseButton::Left),
        (x, u16::try_from(row).unwrap()),
    );
    mouse_at(
        &mut app,
        MouseEventKind::Up(MouseButton::Left),
        (x, u16::try_from(row).unwrap()),
    );
    assert_eq!(app.entry_modal_id(), Some("q3"));
    assert!(app.opened_links().is_empty());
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
    mouse_at(&mut app, MouseEventKind::Up(MouseButton::Left), (x, y));
    let events = super::channel_queue::sent(&mut rx);
    assert!(
        events.iter().any(|event| matches!(
            event,
            UiEvent::SelectAgent(id) | UiEvent::FocusAgent(id) if id == "re"
        )),
        "{events:?}"
    );
}

/// [`app`] with the newest entry pushed by `RE36`'s name, as the hub
/// labels a local agent's merges.
fn app_by_name() -> (crate::App, tokio::sync::mpsc::Receiver<UiEvent>) {
    let (mut app, rx) = app();
    let mut queue = queue_with_agents();
    queue.entries[0].agent = Some("rust-engineer #36".to_string());
    send_queue(&mut app, queue);
    (app, rx)
}

/// Whether `events` open agent `re`.
fn opens_re(events: &[UiEvent]) -> bool {
    events.iter().any(
        |event| matches!(event, UiEvent::SelectAgent(id) | UiEvent::FocusAgent(id) if id == "re"),
    )
}

#[test]
fn test_an_agent_named_by_its_name_shows_its_code_at_the_right_inset() {
    let (mut app, _rx) = app_by_name();
    let buffer = draw(&mut app);
    let y = row_of(&buffer, "lexer");
    let row = super::channel_queue::row_text(&buffer, y);
    assert!(!row.contains("rust-engineer"), "no name: {row}");
    let (x, _) = code_cell(&buffer, "lexer", "RE36");
    assert_eq!(buffer[(x + 4, y)].symbol(), " ", "the row's inset: {row}");
    assert_eq!(buffer[(x + 5, y)].symbol(), "│", "then the border: {row}");

    super::channel_queue::open_entry(&mut app, "lexer");
    let detail = draw(&mut app);
    let fact = (0..detail.area.height)
        .map(|y| super::channel_queue::row_text(&detail, y))
        .find(|text| text.contains("Agent"))
        .unwrap_or_default();
    assert!(fact.contains("RE36"), "{fact}");
    assert!(!fact.contains("rust-engineer"), "{fact}");
}

#[test]
fn test_the_code_of_a_named_agent_lights_and_opens_it() {
    let (mut app, mut rx) = app_by_name();
    let buffer = draw(&mut app);
    let at = code_cell(&buffer, "lexer", "RE36");
    mouse_at(&mut app, MouseEventKind::Moved, at);
    assert!(app.hovers_link(), "a hand over the code");
    let lit = draw(&mut app);
    assert!(lit[at].modifier.contains(Modifier::UNDERLINED));
    assert_eq!(lit[at].fg, test_theme().colors.success, "the accent");
    super::channel_queue::sent(&mut rx);
    mouse_at(&mut app, MouseEventKind::Down(MouseButton::Left), at);
    mouse_at(&mut app, MouseEventKind::Up(MouseButton::Left), at);
    let events = super::channel_queue::sent(&mut rx);
    assert!(opens_re(&events), "{events:?}");
    assert!(app.opened_links().is_empty(), "never the system's opener");
}

#[test]
fn test_open_agent_in_the_entry_menu_opens_it() {
    let (mut app, mut rx) = app_by_name();
    let buffer = draw(&mut app);
    let (x, y) = code_cell(&buffer, "lexer", "RE36");
    let title = find_cell(&buffer, y, "lexer").map_or(0, |(x, _)| x);
    mouse_at(
        &mut app,
        MouseEventKind::Down(MouseButton::Right),
        (title, y + 2),
    );
    let labels: Vec<&str> = app.context_menu().map_or_else(Vec::new, |menu| {
        let items = menu.items.iter();
        items.map(|&item| app.menu_label(menu, item)).collect()
    });
    assert_eq!(labels, ["Open agent"], "a running merge has no actions");
    let menu = draw(&mut app);
    let item = (0..menu.area.height)
        .find_map(|y| find_cell(&menu, y, "Open agent").map(|(x, _)| (x, y)))
        .expect("the menu is drawn");
    super::channel_queue::sent(&mut rx);
    mouse_at(&mut app, MouseEventKind::Down(MouseButton::Left), item);
    mouse_at(&mut app, MouseEventKind::Up(MouseButton::Left), item);
    let events = super::channel_queue::sent(&mut rx);
    assert!(opens_re(&events), "{events:?}");
    assert!(x > title, "the code is right of the title");
}
