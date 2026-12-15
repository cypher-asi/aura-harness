//! The terminal UI's Integrations page, through its public API alone: a
//! click on an integration shows its details in the main panel, a value
//! typed there is saved with Save, and the event the session gets holds
//! only what changed.

use aura_ui_terminal::events::{
    IntegrationAction, IntegrationFieldKind, IntegrationFieldView, IntegrationState,
    IntegrationView, UiEvent,
};
use aura_ui_terminal::{render, AgentsTab, App, PaneTab, Theme, UiCommand};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::backend::TestBackend;
use ratatui::Terminal;
use tokio::sync::mpsc;

const WIDTH: u16 = 120;
const HEIGHT: u16 = 36;

fn runpod() -> IntegrationView {
    IntegrationView {
        id: "runpod".to_string(),
        name: "Runpod".to_string(),
        description: "GPU pods for agents".to_string(),
        state: IntegrationState::Connected,
        takes_key: Some("API key".to_string()),
        stored: true,
        config: vec![IntegrationFieldView {
            key: "max_hourly_usd".to_string(),
            label: "Most dollars an hour".to_string(),
            value: Some("2.5".to_string()),
            kind: IntegrationFieldKind::Number {
                min: Some(0.0),
                max: None,
                integer: false,
            },
        }],
        ..IntegrationView::default()
    }
}

/// The screen's text, a line per row.
fn screen(app: &mut App) -> Vec<String> {
    let mut terminal = Terminal::new(TestBackend::new(WIDTH, HEIGHT)).unwrap();
    terminal
        .draw(|frame| render(frame, app, &Theme::default()))
        .unwrap();
    let buffer = terminal.backend().buffer();
    (0..buffer.area.height)
        .map(|y| {
            (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol().to_string())
                .collect()
        })
        .collect()
}

/// The first cell showing `text`, and the screen it was found on.
fn cell_of(app: &mut App, text: &str) -> (u16, u16) {
    let rows = screen(app);
    let (row, line) = rows
        .iter()
        .enumerate()
        .find(|(_, line)| line.contains(text))
        .unwrap_or_else(|| panic!("no {text:?} in\n{}", rows.join("\n")));
    let before = line.find(text).map_or(0, |at| line[..at].chars().count());
    let column = u16::try_from(before).unwrap_or(u16::MAX);
    (column, u16::try_from(row).unwrap_or(u16::MAX))
}

fn press(app: &mut App, kind: MouseEventKind, (column, row): (u16, u16)) {
    app.handle_mouse(MouseEvent {
        kind,
        column,
        row,
        modifiers: KeyModifiers::NONE,
    });
}

fn click(app: &mut App, at: (u16, u16)) {
    press(app, MouseEventKind::Down(MouseButton::Left), at);
    press(app, MouseEventKind::Up(MouseButton::Left), at);
}

#[test]
fn a_clicked_integration_is_edited_in_the_main_panel_and_saved() {
    let (tx, mut rx) = mpsc::channel(16);
    let mut app = App::new().with_event_sender(tx);
    app.select_pane_tab(PaneTab::Agents(AgentsTab::Integrations));
    app.process_command(UiCommand::SetIntegrations(vec![runpod()]));
    screen(&mut app);

    let row = cell_of(&mut app, "Runpod");
    click(&mut app, row);
    assert_eq!(app.integration_page_id(), Some("runpod"));
    let shown = screen(&mut app).join("\n");
    for text in [
        "RUNPOD",
        "GPU pods for agents",
        "Most dollars an hour",
        "Save",
    ] {
        assert!(shown.contains(text), "{text:?} in\n{shown}");
    }

    let value = cell_of(&mut app, "2.5");
    click(&mut app, value);
    app.handle_key(KeyEvent::new(KeyCode::End, KeyModifiers::NONE));
    for _ in 0..3 {
        app.handle_key(KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE));
    }
    app.handle_key(KeyEvent::new(KeyCode::Char('4'), KeyModifiers::NONE));
    let save = cell_of(&mut app, "Save");
    while rx.try_recv().is_ok() {}
    click(&mut app, save);

    let event = rx.try_recv().expect("Save sends an event");
    let UiEvent::Integration { id, action } = event else {
        panic!("not an integration's event: {event:?}");
    };
    let IntegrationAction::Save { changes } = action else {
        panic!("not a Save: {action:?}");
    };
    assert_eq!(id, "runpod");
    let config: Vec<(&str, &str)> = changes
        .config
        .iter()
        .map(|field| (field.key.as_str(), field.value.as_str()))
        .collect();
    assert_eq!(config, [("max_hourly_usd", "4")]);
    assert!(changes.credentials.is_none(), "no key typed");
    assert!(screen(&mut app).join("\n").contains("Saving…"));
}
