//! The alerts the header's dot and database line used to carry now show
//! in the status line under the input: `API offline` once the API server
//! has reported that it is down, and the database's offline line.

use super::sign_ins::app_on_a_claude_plan;
use super::*;
use crate::events::UiCommand;

/// Wide enough for the slug, both alerts and the status at the right.
const WIDTH: u16 = 220;

/// The status line, the screen's last row, and its buffer.
fn footer(app: &mut crate::App) -> (String, ratatui::buffer::Buffer) {
    let buffer = render_buffer(app, WIDTH);
    let y = buffer.area.height - 1;
    let row = (0..buffer.area.width)
        .map(|x| buffer[(x, y)].symbol().to_string())
        .collect::<String>();
    (row.trim_end().to_string(), buffer)
}

/// The foreground of `needle`'s first cell on the status line.
fn color_of(buffer: &ratatui::buffer::Buffer, needle: &str) -> Option<ratatui::style::Color> {
    let y = buffer.area.height - 1;
    find_cell(buffer, y, needle).and_then(|(_, style)| style.fg)
}

#[test]
fn test_api_offline_shows_after_the_slug_only_once_the_api_reports_it_down() {
    let colors = test_theme().colors;
    let mut app = app_on_a_claude_plan();
    let (shown, _) = footer(&mut app);
    assert!(!shown.contains("API offline"), "active: {shown:?}");

    app.process_command(UiCommand::SetApiStatus {
        url: None,
        active: false,
    });
    let (shown, buffer) = footer(&mut app);
    assert!(
        shown.contains("Sonnet 4.6 · high · CM · API offline"),
        "{shown:?}"
    );
    assert_eq!(color_of(&buffer, "API offline"), Some(colors.error));

    app.process_command(UiCommand::SetApiStatus {
        url: Some("http://127.0.0.1:8080".to_string()),
        active: true,
    });
    let (shown, _) = footer(&mut app);
    assert!(!shown.contains("API offline"), "back up: {shown:?}");
}

#[test]
fn test_no_api_alert_before_the_api_has_reported() {
    use crate::events::ModelOptionView;
    let mut app = crate::App::new();
    app.process_command(UiCommand::SetModels {
        options: vec![ModelOptionView {
            id: "local/qwen3:4b".to_string(),
            label: "qwen3:4b".to_string(),
            local: true,
            installed: true,
            group: "Local (no login)".to_string(),
            provider: None,
            available: true,
            context_window: None,
        }],
        current: "local/qwen3:4b".to_string(),
        route: None,
        user: None,
        account: None,
        linked: Vec::new(),
        plans: Vec::new(),
        thinking: None,
    });
    assert!(!app.api_active() && !app.api_down());
    let (shown, _) = footer(&mut app);
    assert!(shown.contains("qwen3:4b · auto · LO"), "{shown:?}");
    assert!(!shown.contains("API offline"), "{shown:?}");
}

#[test]
fn test_database_offline_shows_after_the_slug_in_warning_and_leaves_when_cleared() {
    let colors = test_theme().colors;
    let mut app = app_on_a_claude_plan();
    let line = "Database offline, 3 changes waiting to sync";
    app.process_command(UiCommand::SetDbSync(Some(line.to_string())));
    let (shown, buffer) = footer(&mut app);
    assert!(shown.contains(&format!("· CM · {line}")), "{shown:?}");
    assert_eq!(color_of(&buffer, "Database"), Some(colors.warning));
    let rows = render_rows(&mut app, WIDTH);
    assert!(!rows[0].contains("Database"), "not in the header: {rows:?}");

    app.process_command(UiCommand::SetDbSync(None));
    let (shown, _) = footer(&mut app);
    assert!(!shown.contains("Database"), "{shown:?}");
}
