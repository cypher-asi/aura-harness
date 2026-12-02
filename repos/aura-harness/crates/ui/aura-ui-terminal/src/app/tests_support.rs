//! Helpers the shell's and the settings' tests share.

use super::App;
use crate::events::{UiCommand, UiEvent};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use tokio::sync::mpsc;

/// An app with two agents, `aa` on screen, and the receiver of its
/// events.
pub(super) fn app_with_agents() -> (App, mpsc::Receiver<UiEvent>) {
    let (tx, rx) = mpsc::channel(8);
    let mut app = App::new().with_event_sender(tx);
    let agent = |id: &str| crate::events::AgentSummary {
        id: id.to_string(),
        name: id.to_uppercase(),
        ..Default::default()
    };
    app.process_command(UiCommand::SetAgents(vec![agent("aa"), agent("bb")]));
    app.process_command(UiCommand::SetActiveAgent("aa".to_string()));
    (app, rx)
}

/// Alt+Shift+`letter` as the desktop reports it.
pub(super) fn alt_shift(letter: char) -> KeyEvent {
    KeyEvent::new(
        KeyCode::Char(letter),
        KeyModifiers::ALT | KeyModifiers::SHIFT,
    )
}

/// Type `text` and press Enter.
pub(super) fn submit(app: &mut App, text: &str) {
    for c in text.chars() {
        app.handle_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::empty()));
    }
    app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::empty()));
}

/// A left click at a screen cell.
pub(super) fn click(app: &mut App, column: u16, row: u16) {
    for kind in [
        MouseEventKind::Down(MouseButton::Left),
        MouseEventKind::Up(MouseButton::Left),
    ] {
        app.handle_mouse(MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::empty(),
        });
    }
}

/// Draw `app` on a 100 × 30 screen; its text, a line per row.
pub(super) fn screen(app: &mut App) -> String {
    let backend = ratatui::backend::TestBackend::new(100, 30);
    let mut terminal = ratatui::Terminal::new(backend).expect("backend");
    terminal
        .draw(|frame| crate::render(frame, app, &crate::Theme::default()))
        .expect("draw");
    let buffer = terminal.backend().buffer();
    (0..buffer.area.height)
        .map(|y| {
            (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol().to_string())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The cell where `needle` starts in `screen`'s text, if it is there.
pub(super) fn text_of(screen: &str, needle: &str) -> Option<(u16, u16)> {
    screen.lines().enumerate().find_map(|(y, line)| {
        let at = line.find(needle)?;
        let x = u16::try_from(line[..at].chars().count()).ok()?;
        Some((x, u16::try_from(y).ok()?))
    })
}
