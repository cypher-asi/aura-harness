//! QUEUE's agent names as links: the agent that pushed an entry is the
//! chat's agent link (#175) when the app can open it, underlined in the
//! accent with its tip under the pointer, and a click opens it; one it
//! can't open stays plain. The branch link and the actions are unchanged.

use super::channel_queue::{queue_app, zode_queue, TALL};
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
    let mut app = queue_app();
    let (tx, rx) = tokio::sync::mpsc::channel(16);
    app.link.event_tx = Some(tx);
    app.process_command(UiCommand::SetAgents(vec![AgentSummary {
        id: "re".to_string(),
        name: "rust-engineer #36".to_string(),
        code: Some("RE36".to_string()),
        definition: Some("rust-engineer".to_string()),
        running: true,
        ..AgentSummary::default()
    }]));
    app.process_command(UiCommand::SetMergeQueue {
        channel_id: "c1".to_string(),
        queue: queue_with_agents(),
    });
    (app, rx)
}

fn draw(app: &mut crate::App) -> Buffer {
    let mut terminal =
        ratatui::Terminal::new(ratatui::backend::TestBackend::new(140, TALL)).unwrap();
    terminal
        .draw(|frame| super::super::render(frame, app, &test_theme()))
        .unwrap();
    terminal.backend().buffer().clone()
}

/// Where `name` starts on its `Agent` row.
fn agent_cell(buffer: &Buffer, name: &str) -> (u16, u16) {
    let y = (0..buffer.area.height)
        .find(|&y| {
            let row: String = (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol())
                .collect();
            row.contains("Agent") && row.contains(name)
        })
        .unwrap_or_else(|| panic!("no Agent row naming {name}"));
    let (x, _) = find_cell(buffer, y, name).unwrap();
    (x, y)
}

fn sent(rx: &mut tokio::sync::mpsc::Receiver<UiEvent>) -> Vec<UiEvent> {
    std::iter::from_fn(|| rx.try_recv().ok()).collect()
}

#[test]
fn an_agent_the_app_can_open_lights_in_the_accent_with_its_tip() {
    let (mut app, _rx) = app();
    let theme = test_theme();
    let buffer = draw(&mut app);
    let at = agent_cell(&buffer, "RE36");
    let rest = &buffer[at];
    assert!(
        !rest.modifier.contains(Modifier::UNDERLINED),
        "plain at rest"
    );
    assert_ne!(rest.fg, theme.colors.success, "no color at rest");

    mouse_at(&mut app, MouseEventKind::Moved, at);
    let lit = draw(&mut app);
    for x in at.0..at.0 + 4 {
        let cell = &lit[(x, at.1)];
        assert!(
            cell.modifier.contains(Modifier::UNDERLINED),
            "underlined at {x}"
        );
        assert_eq!(cell.fg, theme.colors.success, "the accent at {x}");
    }
    let tip: String = (0..lit.area.width)
        .map(|x| lit[(x, at.1 + 1)].symbol())
        .collect();
    // The side panel is narrow: the tip is cut to it, as the chat cuts it.
    assert!(tip.contains("RE36 · rust-engineer · wor"), "{tip}");

    // The label beside it is no link.
    let (label, _) = find_cell(&lit, at.1, "Agent").unwrap();
    mouse_at(&mut app, MouseEventKind::Moved, (label, at.1));
    let off = draw(&mut app);
    assert!(!off[at].modifier.contains(Modifier::UNDERLINED));
}

#[test]
fn a_click_on_the_agent_opens_it_and_no_browser() {
    let (mut app, mut rx) = app();
    let buffer = draw(&mut app);
    sent(&mut rx);
    let at = agent_cell(&buffer, "RE36");
    mouse_at(&mut app, MouseEventKind::Down(MouseButton::Left), at);
    let events = sent(&mut rx);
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
fn an_agent_the_app_cant_open_stays_plain_and_opens_nothing() {
    let (mut app, mut rx) = app();
    let buffer = draw(&mut app);
    sent(&mut rx);
    let at = agent_cell(&buffer, "RUS999");
    mouse_at(&mut app, MouseEventKind::Moved, at);
    let lit = draw(&mut app);
    assert!(!lit[at].modifier.contains(Modifier::UNDERLINED));
    assert_ne!(lit[at].fg, test_theme().colors.success);
    mouse_at(&mut app, MouseEventKind::Down(MouseButton::Left), at);
    let events = sent(&mut rx);
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, UiEvent::SelectAgent(_) | UiEvent::FocusAgent(_))),
        "{events:?}"
    );
    assert!(app.opened_links().is_empty());
}

#[test]
fn the_branch_link_still_opens_github_beside_an_agent_link() {
    let (mut app, mut rx) = app();
    let rows = render_rows_sized(&mut app, 140, TALL);
    let row = line_with(&rows, "fix/escapes");
    let x = u16::try_from(char_column(&rows[row], "fix/escapes")).unwrap();
    mouse_at(
        &mut app,
        MouseEventKind::Down(MouseButton::Left),
        (x, u16::try_from(row).unwrap()),
    );
    assert_eq!(
        app.opened_links(),
        ["https://github.com/o/r/tree/fix/escapes"]
    );
    let events = sent(&mut rx);
    assert!(!events
        .iter()
        .any(|event| matches!(event, UiEvent::SelectAgent(_) | UiEvent::FocusAgent(_))));
}
