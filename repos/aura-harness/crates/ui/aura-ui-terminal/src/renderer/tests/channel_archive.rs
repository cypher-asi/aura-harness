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
    let header = archived - 2;
    assert!(
        rows[header].contains("ARCHIVED"),
        "no header over REN9's day in:\n{}",
        rows.join("\n")
    );
    assert!(at("Coordinator") < header, "below the members");
    assert!(
        rows[header - 1].chars().any(|c| c.is_ascii_alphabetic()),
        "the member above, with no blank row: {}",
        rows[header - 1]
    );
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
        rows[archived].contains("Fix parser"),
        "named by what it did: {}",
        rows[archived]
    );
    assert!(
        !rows[archived].contains("rust-engineer"),
        "{}",
        rows[archived]
    );
    assert!(
        rows[archived + 1].contains("Done"),
        "done, below: {}",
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
        let row = row_of(buffer, "ARCHIVED") + 2;
        let (x, _) = find_cell(buffer, row, "Fix parser").unwrap();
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
        "the member under ACTIVE is not filled with the heading"
    );

    let archived = row_of(&buffer, "ARCHIVED");
    let (mark, _) = find_cell(&buffer, archived, "ARCHIVED").unwrap();
    mouse_at(&mut app, MouseEventKind::Moved, (mark, archived));
    let buffer = render_buffer(&mut app, 140);
    assert_eq!(hover_span(&buffer, archived, hover), Some(member_span));
    assert!(
        hover_span(&buffer, archived - 1, hover).is_none(),
        "the member above ARCHIVED is not filled with the heading"
    );
}

/// What the MEMBERS heading `label` reads, from its label to the panel's
/// right border, its end trimmed.
fn heading_text(rows: &[String], label: &str) -> String {
    let row = rows
        .iter()
        .find(|row| row.contains(&format!("  {label}")))
        .unwrap_or_else(|| panic!("no {label:?} in:\n{}", rows.join("\n")));
    let from = &row[row.find(label).unwrap_or(0)..];
    from.split('│').next().unwrap_or("").trim_end().to_string()
}

#[test]
fn test_active_and_archived_end_in_how_many_members_they_hold() {
    let mut app = archive_app();
    let rows = render_rows(&mut app, 140);
    let active = heading_text(&rows, "ACTIVE");
    assert!(
        active.ends_with(" 2"),
        "the coordinator and the worker: {active:?}"
    );
    let archived = heading_text(&rows, "ARCHIVED");
    assert!(archived.ends_with(" 1"), "REN9, folded: {archived:?}");
}

#[test]
fn members_sections_and_days_are_recorded_as_collapsibles_with_their_state() {
    use crate::{FoldControl, FoldExtent};
    let mut app = archive_app();
    let control = |app: &crate::App, rows: &[String], label: &str| -> FoldControl {
        let y = rows
            .iter()
            .position(|row| row.contains(label))
            .unwrap_or_else(|| panic!("no {label:?} in:\n{}", rows.join("\n")));
        let x = rows[y].find(label).map(|at| rows[y][..at].chars().count());
        let at = ratatui::layout::Position::new(
            u16::try_from(x.unwrap_or(0)).unwrap(),
            u16::try_from(y).unwrap(),
        );
        app.fold_control_at(at)
            .unwrap_or_else(|| panic!("{label} is no collapsible"))
    };
    let rows = render_rows(&mut app, 140);
    let active = control(&app, &rows, "ACTIVE");
    let archived = control(&app, &rows, "ARCHIVED");
    assert_eq!(active.extent, FoldExtent::Open);
    assert_eq!(
        archived.extent,
        FoldExtent::Folded,
        "ARCHIVED starts folded"
    );
    assert_ne!(active.key, archived.key);

    app.toggle_members_section(true);
    let rows = render_rows(&mut app, 140);
    let opened = control(&app, &rows, "ARCHIVED");
    assert_eq!(opened.key, archived.key, "the same collapsible");
    assert_eq!(opened.extent, FoldExtent::Open);
    assert_eq!(
        control(&app, &rows, "EARLIER").extent,
        FoldExtent::Open,
        "its day"
    );
    assert!(
        app.fold_control_at(ratatui::layout::Position::new(0, 0))
            .is_none(),
        "the header row folds nothing"
    );
}
