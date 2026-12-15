//! The first line of every list item in the lists' off-white
//! `list_primary`, its second line muted, selection and hover unchanged.

use super::list_rows::show_app;
use super::*;
use crate::events::{AgentSummary, UiCommand};
use crossterm::event::MouseEventKind;

/// The colors of the cell where `name` is first drawn.
fn cell_of(buffer: &ratatui::buffer::Buffer, name: &str) -> ratatui::buffer::Cell {
    let row = row_of(buffer, name);
    let (x, _) = find_cell(buffer, row, name).unwrap();
    buffer[(x, row)].clone()
}

#[test]
fn a_channels_name_is_off_white_and_keeps_it_under_the_pointer() {
    let mut app = super::channels::channels_app();
    let mut channels = app.channels().to_vec();
    channels.push(crate::events::ChannelSummary {
        id: "c2".to_string(),
        slug: "docs".to_string(),
        ..crate::events::ChannelSummary::default()
    });
    app.process_command(UiCommand::SetChannels(channels));
    let colors = test_theme().colors;
    let buffer = render_buffer(&mut app, 140);
    // `zode` is the highlighted row, `docs` a plain one.
    let selected = cell_of(&buffer, "#  zode");
    assert_eq!(selected.bg, colors.selection);
    let row = row_of(&buffer, "#  zode");
    let (x, _) = find_cell(&buffer, row, "zode").unwrap();
    assert_eq!(
        buffer[(x, row)].fg,
        colors.on_selection,
        "selection unchanged"
    );
    let name = cell_of(&buffer, "docs");
    assert_eq!(name.fg, colors.list_primary);
    assert_ne!(colors.list_primary, colors.foreground, "not pure white");
    let row = row_of(&buffer, "docs");
    let (x, _) = find_cell(&buffer, row, "docs").unwrap();
    mouse_at(&mut app, MouseEventKind::Moved, (x, row));
    let buffer = render_buffer(&mut app, 140);
    let hovered = &buffer[(x, row)];
    assert_eq!(hovered.fg, colors.list_primary, "its color");
    assert_eq!(hovered.bg, colors.surface_hover, "on the hover fill");
}

#[test]
fn a_members_name_is_the_first_tier_and_its_status_the_second() {
    let mut app = super::channels::channels_app();
    app.open_channel_by_id("c1");
    let colors = test_theme().colors;
    let buffer = render_buffer(&mut app, 140);
    let row = (0..buffer.area.height)
        .find(|&y| find_cell(&buffer, y, "Coordinator").is_some_and(|(x, _)| x > 100))
        .expect("the member in the right column");
    let (x, _) = find_cell(&buffer, row, "Coordinator").unwrap();
    let name = &buffer[(x, row)];
    // The coordinator is on screen, so its row is the selected one.
    assert!(
        name.fg == colors.list_primary || name.fg == colors.on_selection,
        "{:?}",
        name.fg
    );
    if name.bg != colors.selection {
        assert_eq!(name.fg, colors.list_primary);
    }
    let (status, _) = find_cell(&buffer, row + 1, "Idle").unwrap();
    let status = &buffer[(status, row + 1)];
    assert!(
        status.fg == colors.list_secondary || status.fg == colors.on_selection,
        "{:?}",
        status.fg
    );
}

#[test]
fn an_archived_agents_name_is_off_white() {
    let mut app = crate::App::new();
    app.process_command(UiCommand::SetArchivedAgents(vec![AgentSummary {
        id: "dd".to_string(),
        name: "Drafter".to_string(),
        last_active_ms: Some(0),
        ..AgentSummary::default()
    }]));
    show_app(&mut app, '5');
    let buffer = render_buffer(&mut app, 200);
    let name = cell_of(&buffer, "Drafter");
    assert!(
        name.fg == test_theme().colors.list_primary || name.bg == test_theme().colors.selection,
        "{:?}",
        name.fg
    );
}

#[test]
fn an_integrations_name_is_off_white() {
    let mut app = super::integrations_panel::integrations_app();
    let buffer = render_buffer(&mut app, 140);
    let name = cell_of(&buffer, "GitHub");
    let colors = test_theme().colors;
    if name.bg == colors.selection {
        assert_eq!(
            name.fg, colors.on_selection,
            "selected rows keep their text"
        );
    } else {
        assert_eq!(name.fg, colors.list_primary);
    }
}

#[test]
fn a_workflows_name_is_off_white() {
    use super::workflows_panel::{views, workflows_app};
    let mut app = workflows_app(views());
    let buffer = render_buffer(&mut app, 200);
    let colors = test_theme().colors;
    // `deploy` is not the selected row.
    let name = cell_of(&buffer, "deploy");
    assert_eq!(name.fg, colors.list_primary);
}
