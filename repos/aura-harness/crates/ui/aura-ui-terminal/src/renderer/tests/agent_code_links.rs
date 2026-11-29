//! Agent codes in the chat as links: drawn in the accent color, underlined
//! with a tooltip under the pointer, and opening their agent's chat.

use super::*;
use crate::components::{Message, MessageRole};
use crate::events::{AgentSummary, UiCommand, UiEvent};
use crossterm::event::{MouseButton, MouseEventKind};

const WIDTH: u16 = 200;

fn agent(id: &str, code: &str, definition: &str) -> AgentSummary {
    AgentSummary {
        id: id.to_string(),
        name: format!("{definition} #1"),
        code: Some(code.to_string()),
        definition: Some(definition.to_string()),
        running: true,
        ..AgentSummary::default()
    }
}

/// A chat whose reply names RUS207, a listed agent, and others.
fn chat(reply: &str) -> crate::App {
    let mut app = crate::App::new();
    app.process_command(UiCommand::SetAgents(vec![
        agent("aa01", "COO2", "coordinator"),
        agent("bb02", "RUS207", "rust-engineer"),
    ]));
    app.add_message(Message::new(MessageRole::Assistant, reply));
    app
}

/// Where `needle` is drawn on the reply's row, found after `lead`: the
/// panels left of the chat may show the same code.
fn cell_after(buffer: &ratatui::buffer::Buffer, lead: &str, needle: &str) -> (u16, u16) {
    let row = row_of(buffer, lead);
    let (start, _) = find_cell(buffer, row, lead).unwrap();
    let text: String = (start..buffer.area.width)
        .map(|x| buffer[(x, row)].symbol().to_string())
        .collect();
    let offset = text
        .find(needle)
        .unwrap_or_else(|| panic!("{needle} after {lead}: {text}"));
    let column = start + u16::try_from(text[..offset].chars().count()).unwrap();
    (column, row)
}

#[test]
fn a_known_code_is_drawn_in_the_accent_and_unknown_ones_stay_plain() {
    let mut app = chat("Ask RUS207 about it, not ABC12, and `RUS207` stays code.");
    let buffer = render_buffer(&mut app, WIDTH);
    let theme = test_theme();
    let (x, y) = cell_after(&buffer, "Ask ", "RUS207");
    assert_eq!(buffer[(x, y)].fg, theme.colors.success);
    let (x, y) = cell_after(&buffer, "Ask ", "ABC12");
    assert_ne!(buffer[(x, y)].fg, theme.colors.success);
    let (x, y) = cell_after(&buffer, "and ", "RUS207");
    assert_ne!(buffer[(x, y)].fg, theme.colors.success, "inline code");
    assert_eq!(buffer[(x, y)].bg, theme.colors.surface, "still code");
}

#[test]
fn a_code_in_a_code_block_stays_plain() {
    let mut app = chat("Run this:\n\n```\nnotify RUS207\n```");
    let buffer = render_buffer(&mut app, WIDTH);
    let (x, y) = cell_after(&buffer, "notify ", "RUS207");
    assert_ne!(buffer[(x, y)].fg, test_theme().colors.success);
}

#[test]
fn hovering_a_code_underlines_it_and_says_what_the_agent_is_doing() {
    let mut app = chat("Ask RUS207 about it.");
    let buffer = render_buffer(&mut app, WIDTH);
    let (x, y) = cell_after(&buffer, "Ask ", "RUS207");
    assert!(!buffer[(x, y)].modifier.contains(Modifier::UNDERLINED));
    mouse_at(&mut app, MouseEventKind::Moved, (x + 1, y));
    assert!(app.hovers_link());
    let buffer = render_buffer(&mut app, WIDTH);
    for column in x..x + 6 {
        assert!(buffer[(column, y)].modifier.contains(Modifier::UNDERLINED));
    }
    let tip: String = (0..buffer.area.width)
        .map(|column| buffer[(column, y + 1)].symbol().to_string())
        .collect();
    assert!(tip.contains("RUS207 · rust-engineer · working"), "{tip}");
}

#[test]
fn clicking_a_code_opens_its_agent_and_no_browser() {
    let mut app = chat("Ask RUS207 about it.");
    let (tx, mut rx) = tokio::sync::mpsc::channel(8);
    app.link.event_tx = Some(tx);
    let buffer = render_buffer(&mut app, WIDTH);
    let at = cell_after(&buffer, "Ask ", "RUS207");
    mouse_at(&mut app, MouseEventKind::Down(MouseButton::Left), at);
    mouse_at(&mut app, MouseEventKind::Up(MouseButton::Left), at);
    let sent: Vec<UiEvent> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
    assert!(
        sent.iter().any(|event| matches!(
            event,
            UiEvent::SelectAgent(id) | UiEvent::FocusAgent(id) if id == "bb02"
        )),
        "{sent:?}"
    );
    assert!(app.opened_links().is_empty(), "never the system's opener");
}

#[test]
fn a_code_turns_into_a_link_once_its_agent_is_known() {
    let mut app = crate::App::new();
    app.add_message(Message::new(MessageRole::Assistant, "Ask FEN6 about it."));
    let buffer = render_buffer(&mut app, WIDTH);
    let (x, y) = cell_after(&buffer, "Ask ", "FEN6");
    assert_ne!(
        buffer[(x, y)].fg,
        test_theme().colors.success,
        "unknown yet"
    );
    app.process_command(UiCommand::SetAgents(vec![agent(
        "cc03",
        "FEN6",
        "frontend-engineer",
    )]));
    let buffer = render_buffer(&mut app, WIDTH);
    let (x, y) = cell_after(&buffer, "Ask ", "FEN6");
    assert_eq!(buffer[(x, y)].fg, test_theme().colors.success, "a link now");
}

#[test]
fn a_users_message_and_an_at_mention_link_too() {
    let mut app = chat("ok");
    app.add_message(Message::new(MessageRole::User, "please ping @RUS207 now"));
    let buffer = render_buffer(&mut app, WIDTH);
    let (x, y) = cell_after(&buffer, "ping ", "@RUS207");
    assert_eq!(buffer[(x, y)].fg, test_theme().colors.success);
    assert_eq!(buffer[(x + 1, y)].fg, test_theme().colors.success);
}
