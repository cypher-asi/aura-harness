//! The day theme reaches every cell: a screen drawn in it holds none of
//! the night palette's colors, so nothing was left on a fixed color.

use super::*;
use crate::components::{Message, MessageRole};
use crate::events::{AgentSummary, UiCommand};
use crate::themes::{BLACK, CYAN, DIM_GRAY, GRAY, LIGHT_GRAY, PURPLE, RED, WHITE};

/// The night palette's colors that the day palette doesn't share.
fn night_only() -> Vec<Color> {
    let cyber = Theme::cyber().colors;
    vec![
        CYAN,
        PURPLE,
        RED,
        WHITE,
        BLACK,
        LIGHT_GRAY,
        GRAY,
        DIM_GRAY,
        cyber.surface,
        cyber.surface_hover,
        cyber.selection,
        cyber.list_primary,
    ]
}

fn busy_app() -> crate::App {
    let mut app = app_with_model(None);
    app.process_command(UiCommand::SetAgents(vec![AgentSummary {
        id: "aa".to_string(),
        name: "Builder".to_string(),
        zns_id: "0://terminal/aa".to_string(),
        running: true,
        is_active: true,
        ..AgentSummary::default()
    }]));
    app.process_command(UiCommand::SetActiveAgent("aa".to_string()));
    app.add_message(Message::new(MessageRole::User, "write it"));
    app.add_message(Message::new(
        MessageRole::Assistant,
        "Here:\n\n```rust\n// adds one\nfn add(x: u32) -> u32 { let s = \"a\"; x + 1 }\n```\n",
    ));
    app
}

#[test]
fn a_day_screen_uses_no_night_colors() {
    let theme = Theme::day();
    let banned = night_only();
    for hosted in [false, true] {
        let mut app = busy_app();
        app.set_host_chrome(hosted);
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(120, 30)).unwrap();
        terminal
            .draw(|frame| super::super::render(frame, &mut app, &theme))
            .unwrap();
        let buffer = terminal.backend().buffer();
        let has = |color: Color| buffer.content.iter().any(|cell| cell.fg == color);
        assert!(
            has(theme.colors.syntax_keyword),
            "hosted {hosted}: code drawn"
        );
        assert!(
            has(theme.colors.success),
            "hosted {hosted}: the accent drawn"
        );
        for (i, cell) in buffer.content.iter().enumerate() {
            for color in [cell.fg, cell.bg] {
                assert!(
                    !banned.contains(&color),
                    "hosted {hosted}: cell {i} {:?} in {color:?}",
                    cell.symbol()
                );
            }
        }
    }
}
