//! The model's name in the status line under the input is a text button:
//! it lights under the pointer and a click opens the model picker, in
//! the channel's chat and in a member's chat alike. The rest of the line
//! (the thinking level, the slug and the stats) stays text.

use super::channel_member_chat::{channels_app_with_events, worker_chat_app};
use super::*;
use crate::app::{Dialog, HoverTarget};
use crate::components::text_button_mark;
use crate::events::{CallStats, ModelOptionView, UiCommand, UiEvent};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEventKind};
use tokio::sync::mpsc::Receiver;

const WIDTH: u16 = 140;

/// A model of the Claude plan, `id` labelled `label`.
fn claude(id: &str, label: &str) -> ModelOptionView {
    ModelOptionView {
        id: id.to_string(),
        label: label.to_string(),
        local: false,
        installed: true,
        group: "Claude plan".to_string(),
        provider: Some("claude".to_string()),
        available: true,
        context_window: None,
    }
}

/// Put the chat on `current` of Claude Sonnet 4.6 and Claude Opus 4.6,
/// served by a Claude Max plan and thinking `high`, at YOLO, with one
/// call made.
fn on_models(app: &mut crate::App, current: &str) {
    app.process_command(UiCommand::SetModels {
        options: vec![
            claude("claude/claude-sonnet-4-6", "Claude Sonnet 4.6"),
            claude("claude/claude-opus-4-6", "Claude Opus 4.6"),
        ],
        current: current.to_string(),
        route: None,
        user: None,
        account: None,
        linked: Vec::new(),
        plans: vec!["Claude Max 20x".to_string()],
        thinking: Some("high".to_string()),
    });
    app.process_command(UiCommand::SetApproval(crate::ApprovalLevel::Yolo));
    app.process_command(UiCommand::CallStats(CallStats {
        model: current.to_string(),
        input_tokens: 1_000,
        ..CallStats::default()
    }));
}

/// The footer's row and the first column of `needle` on it.
fn footer_cell(buffer: &ratatui::buffer::Buffer, needle: &str) -> (u16, u16) {
    let footer = buffer.area.height - 1;
    let (column, _) = find_cell(buffer, footer, needle).unwrap_or_else(|| {
        let row: String = (0..buffer.area.width)
            .map(|x| buffer[(x, footer)].symbol())
            .collect();
        panic!("{needle:?} not in the footer {row:?}")
    });
    (column, footer)
}

fn key(app: &mut crate::App, code: KeyCode) {
    app.handle_key(KeyEvent::new(code, KeyModifiers::NONE));
}

/// Click the model's name, pick Opus in the picker and check the pick is
/// asked for and shown once the kernel records it.
fn pick_opus_from_the_status_line(app: &mut crate::App, rx: &mut Receiver<UiEvent>, view: &str) {
    on_models(app, "claude/claude-sonnet-4-6");
    let buffer = render_buffer(app, WIDTH);
    let at = footer_cell(&buffer, "Sonnet 4.6");
    while rx.try_recv().is_ok() {}

    mouse_at(app, MouseEventKind::Down(MouseButton::Left), at);
    mouse_at(app, MouseEventKind::Up(MouseButton::Left), at);
    assert_eq!(app.dialog(), Some(Dialog::ModelSelector), "{view}");
    for c in "opus".chars() {
        key(app, KeyCode::Char(c));
    }
    key(app, KeyCode::Enter);
    assert_eq!(app.dialog(), None, "{view}: the pick closes the picker");
    let mut asked = Vec::new();
    while let Ok(event) = rx.try_recv() {
        asked.push(format!("{event:?}"));
    }
    assert!(
        asked
            .iter()
            .any(|event| event == r#"SelectModel("claude/claude-opus-4-6")"#),
        "{view}: {asked:?}"
    );

    on_models(app, "claude/claude-opus-4-6");
    let rows = render_rows(app, WIDTH);
    let footer = rows.last().expect("a status line");
    assert!(
        footer.contains("Opus 4.6 · high · CM"),
        "{view}: {footer:?}"
    );
}

#[test]
fn test_clicking_the_model_in_the_channel_chat_opens_the_picker() {
    let (mut app, mut rx) = channels_app_with_events();
    assert!(app.channel_open());
    pick_opus_from_the_status_line(&mut app, &mut rx, "the channel's chat");
}

#[test]
fn test_clicking_the_model_in_a_member_chat_opens_the_picker() {
    let (mut app, mut rx) = worker_chat_app();
    pick_opus_from_the_status_line(&mut app, &mut rx, "WK7's chat");
    assert_eq!(app.active_agent_id(), "wk", "the member's chat stays");
}

#[test]
fn test_the_model_lights_with_the_button_hover_a_column_either_side() {
    let (mut app, _rx) = channels_app_with_events();
    on_models(&mut app, "claude/claude-sonnet-4-6");
    app.set_host_icons(true);
    let buffer = render_buffer(&mut app, WIDTH);
    let (start, footer) = footer_cell(&buffer, "Sonnet 4.6");
    let button = app.areas.model_button.expect("the model button");
    assert_eq!((button.x, button.y, button.width), (start - 1, footer, 12));
    let marks: Vec<Option<(u16, u16)>> = (button.x..button.right())
        .map(|x| text_button_mark(&buffer[(x, footer)]))
        .collect();
    assert_eq!(marks, vec![Some((12, 1)); 12], "one text button");
    let hover = crate::design::button_hover(&test_theme());
    assert_ne!(buffer[(start, footer)].style().bg, hover.bg, "dark at rest");

    mouse_at(&mut app, MouseEventKind::Moved, (start + 3, footer));
    assert_eq!(app.hover(), Some(HoverTarget::ModelButton));
    assert!(app.hovers_model_button());
    let buffer = render_buffer(&mut app, WIDTH);
    let lit: Vec<bool> = (button.x - 1..=button.right())
        .map(|x| buffer[(x, footer)].style().bg == hover.bg)
        .collect();
    let mut want = vec![true; 12];
    want.insert(0, false);
    want.push(false);
    assert_eq!(lit, want, "the padded name only");
    assert_eq!(buffer[(start, footer)].style().fg, hover.fg);

    mouse_at(
        &mut app,
        MouseEventKind::Moved,
        (button.right() + 4, footer),
    );
    assert!(!app.hovers_model_button());
    let buffer = render_buffer(&mut app, WIDTH);
    assert_ne!(buffer[(start, footer)].style().bg, hover.bg);
}

#[test]
fn test_the_rest_of_the_status_line_is_inert() {
    let (mut app, _rx) = channels_app_with_events();
    on_models(&mut app, "claude/claude-sonnet-4-6");
    let buffer = render_buffer(&mut app, WIDTH);
    let hover = test_theme().colors.surface_hover;
    for part in ["high", "CM", "cached"] {
        let (column, footer) = footer_cell(&buffer, part);
        // Its middle, past the model button's padding column.
        let at = (column + 1, footer);
        mouse_at(&mut app, MouseEventKind::Moved, at);
        assert_eq!(app.hover(), None, "{part}");
        let lit = render_buffer(&mut app, WIDTH);
        assert_ne!(lit[at].style().bg, Some(hover), "{part}");
        mouse_at(&mut app, MouseEventKind::Down(MouseButton::Left), at);
        mouse_at(&mut app, MouseEventKind::Up(MouseButton::Left), at);
        assert_eq!(app.dialog(), None, "{part} opens nothing");
        let rows = render_rows(&mut app, WIDTH);
        let screen = rows.join("\n");
        assert!(
            !screen.contains("current"),
            "{part} opens no menu:\n{screen}"
        );
    }

    // YOLO stays its own button and opens the approval levels.
    let buffer = render_buffer(&mut app, WIDTH);
    let at = footer_cell(&buffer, "YOLO");
    mouse_at(&mut app, MouseEventKind::Down(MouseButton::Left), at);
    mouse_at(&mut app, MouseEventKind::Up(MouseButton::Left), at);
    assert_eq!(app.dialog(), None, "not the model picker");
    let rows = render_rows(&mut app, WIDTH);
    assert!(
        rows.iter().any(|row| row.contains("YOLO  current")),
        "{}",
        rows.join("\n")
    );
}
