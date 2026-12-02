//! The ARCHIVE section at the bottom of MEMBERS: the members archived
//! once their task was done, under a header below the others and the
//! heading of the day each was archived on, each on two rows, lit while
//! its chat is on screen.

use super::channels::channels_app;
use super::*;
use crate::events::{AgentSummary, UiCommand};

/// [`channels_app`] with `REN9`, an instance of `rust-engineer` that fixed
/// the parser's escapes, archived.
fn archive_app() -> crate::App {
    let mut app = channels_app();
    let mut channels = app.channels().to_vec();
    channels[0].archived_members = vec![AgentSummary {
        id: "r9".to_string(),
        name: "REN9: Fix parser escapes".to_string(),
        definition: Some("rust-engineer".to_string()),
        code: Some("REN9".to_string()),
        title: Some("Fix parser escapes".to_string()),
        cloud_machine: true,
        ..AgentSummary::default()
    }];
    app.process_command(UiCommand::SetChannels(channels));
    app
}

#[test]
fn test_archived_members_show_under_their_header_below_the_members() {
    let mut app = archive_app();
    app.toggle_members_section(true);
    let rows = render_rows(&mut app, 140);
    let at = |needle: &str| {
        rows.iter()
            .position(|row| row.contains(needle))
            .unwrap_or_else(|| panic!("no {needle:?} in:\n{}", rows.join("\n")))
    };
    let archived = at("REN9");
    assert!(
        rows[archived - 1].contains("▾  EARLIER"),
        "its day, archived at no known time: {}",
        rows[archived - 1]
    );
    let header = archived - 3;
    let column = rows[header].find("ARCHIVED").map_or_else(
        || panic!("no header over REN9 in:\n{}", rows.join("\n")),
        |at| rows[header][..at].chars().count(),
    );
    assert!(at("Coordinator") < header, "below the members");
    let above: String = rows[header - 1].chars().skip(column).take(7).collect();
    assert_eq!(above.trim(), "", "a blank row over the header");
    assert!(rows[header].contains('▸') || rows[header].contains('▾'));
    assert!(
        rows[archived].contains('●'),
        "the dot of an agent row: {}",
        rows[archived]
    );
    assert!(
        rows[archived].contains('☁'),
        "a cloud machine keeps its cloud: {}",
        rows[archived]
    );
    assert!(
        rows[archived].contains("rust-engineer"),
        "{}",
        rows[archived]
    );
    assert!(
        rows[archived + 1].contains("Fix parser escapes"),
        "what it did, below: {}",
        rows[archived + 1]
    );
}

#[test]
fn test_an_archived_members_row_is_lit_while_its_chat_is_on_screen() {
    let mut app = archive_app();
    let colors = test_theme().colors;
    // Under the header and its day's: the chat's bar names REN9 too once
    // it is shown.
    let name_bg = |buffer: &ratatui::buffer::Buffer| {
        let row = row_of(buffer, "ARCHIVED") + 3;
        let (x, _) = find_cell(buffer, row, "rust-engineer").unwrap();
        buffer[(x, row)].bg
    };
    app.toggle_members_section(true);
    app.process_command(UiCommand::SetActiveAgent("co".to_string()));
    assert_ne!(name_bg(&render_buffer(&mut app, 140)), colors.selection);

    app.process_command(UiCommand::SetActiveAgent("r9".to_string()));
    assert!(app.channel_open(), "its chat keeps the channel open");
    assert_eq!(name_bg(&render_buffer(&mut app, 140)), colors.selection);
}

/// Columns of `y` whose background is `hover`, first and last.
fn hover_span(
    buffer: &ratatui::buffer::Buffer,
    y: u16,
    hover: ratatui::style::Color,
) -> Option<(u16, u16)> {
    let cols: Vec<u16> = (0..buffer.area.width)
        .filter(|&x| buffer[(x, y)].bg == hover)
        .collect();
    Some((*cols.first()?, *cols.last()?))
}

#[test]
fn test_a_hovered_section_header_fills_the_row_like_a_member() {
    use crossterm::event::MouseEventKind;

    let mut app = archive_app();
    let hover = test_theme().colors.surface_hover;
    let buffer = render_buffer(&mut app, 140);
    let member = row_of(&buffer, "Coordinator");
    let (name, _) = find_cell(&buffer, member, "Coordinator").unwrap();
    mouse_at(&mut app, MouseEventKind::Moved, (name, member));
    let buffer = render_buffer(&mut app, 140);
    let member_span = hover_span(&buffer, member, hover).expect("a member row fills");

    let active = row_of(&buffer, "ACTIVE");
    let (mark, _) = find_cell(&buffer, active, "ACTIVE").unwrap();
    mouse_at(&mut app, MouseEventKind::Moved, (mark, active));
    let buffer = render_buffer(&mut app, 140);
    assert_eq!(
        hover_span(&buffer, active, hover),
        Some(member_span),
        "ACTIVE fills the same columns as a member"
    );
    assert!(
        hover_span(&buffer, active + 1, hover).is_none(),
        "the blank row under ACTIVE stays blank"
    );

    let archived = row_of(&buffer, "ARCHIVED");
    let (mark, _) = find_cell(&buffer, archived, "ARCHIVED").unwrap();
    mouse_at(&mut app, MouseEventKind::Moved, (mark, archived));
    let buffer = render_buffer(&mut app, 140);
    assert_eq!(hover_span(&buffer, archived, hover), Some(member_span));
    assert!(
        hover_span(&buffer, archived - 1, hover).is_none(),
        "the blank row over ARCHIVED stays blank"
    );
}
