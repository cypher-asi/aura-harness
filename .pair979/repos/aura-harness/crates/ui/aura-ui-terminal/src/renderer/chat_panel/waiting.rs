//! The chat body while its chat waits for its history, or has none.
//!
//! ```text
//!  ⠹ Loading…                                   (150 ms – 1 s, muted)
//!  ⠹ Reconnecting to cloud machine… · 12s       (from 1 s)
//!  No messages yet. Type below to start.        (loaded, empty, muted)
//! ```
//!
//! What each says is the app's (`app::chat_waiting`); this only draws it,
//! on the body's first row, with the shared spinner.

use super::live_tail::format_elapsed;
use crate::app::ChatWaiting;
use crate::{App, Theme};
use ratatui::{
    layout::Rect,
    style::Style,
    text::{Line, Span},
    Frame,
};

/// The line the chat body shows for `wait`.
pub(super) fn waiting_line(app: &App, wait: &ChatWaiting, theme: &Theme) -> Line<'static> {
    let muted = Style::default().fg(theme.colors.muted);
    let spinner = Span::styled(format!("{} ", app.spinner_char()), muted);
    match wait {
        ChatWaiting::Brief => Line::from(vec![spinner, Span::styled(crate::app::LOADING, muted)]),
        ChatWaiting::Long { stage, elapsed } => Line::from(vec![
            spinner,
            Span::styled(stage.clone(), Style::default().fg(theme.colors.text)),
            Span::styled(format!(" · {}", format_elapsed(*elapsed)), muted),
        ]),
        ChatWaiting::Empty(note) => Line::from(Span::styled(*note, muted)),
    }
}

/// Draw what the chat body says instead of a conversation on the first
/// row of `area`: its wait for its history, else that it is empty (on the
/// terminal tab when `terminal`). Returns whether it drew anything.
pub(super) fn render_waiting_line(
    frame: &mut Frame,
    app: &App,
    area: Rect,
    terminal: bool,
    theme: &Theme,
) -> bool {
    let wait = app
        .chat_wait()
        .or_else(|| app.chat_empty_note(terminal).map(ChatWaiting::Empty));
    let Some(wait) = wait else {
        return false;
    };
    if area.height == 0 {
        return false;
    }
    let row = Rect { height: 1, ..area };
    let line = waiting_line(app, &wait, theme);
    aura_ui_widgets::zui_look::cell_lines::paragraph(frame.buffer_mut(), row, line, (0, false));
    true
}
