//! The agents panel's sections: a HOME title over a heading per list,
//! the open one's list under its heading.

use super::*;
use crate::app::{AgentsTab, HoverTarget};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEventKind};

/// The cell of the heading labelled `label`: its chevron's column and
/// its row.
fn heading_cell(buffer: &ratatui::buffer::Buffer, label: &str) -> (u16, u16) {
    let row = row_of(buffer, label);
    let (column, _) = find_cell(buffer, row, label).unwrap();
    (column, row)
}

#[test]
fn the_panel_is_titled_home_over_every_heading_in_order() {
    let mut app = crate::App::new();
    let rows = render_rows_sized(&mut app, 140, 40);
    let panel = agents_panel(&rows);
    assert!(panel.iter().any(|row| row.contains("HOME")), "{panel:#?}");
    let at = |label: &str| {
        panel
            .iter()
            .position(|row| row.contains(&format!("  {label}")))
            .unwrap_or_else(|| panic!("no {label}: {panel:#?}"))
    };
    let order = AgentsTab::SECTIONS.map(|tab| at(tab.label()));
    assert!(order.windows(2).all(|pair| pair[0] < pair[1]), "{order:?}");
    // PROJECTS is open: its chevron points down, the others' right.
    assert!(panel[order[1]].contains('▾') && panel[order[0]].contains('▸'));
    // The headings after the open one sit at the bottom of the panel.
    assert!(order[6] > order[1] + 10, "{order:?}");
}

#[test]
fn clicking_a_heading_opens_its_section() {
    let mut app = crate::App::new();
    for (label, tab, shows) in [
        ("ARCHIVE", AgentsTab::Archive, "No archived agents."),
        ("BENCH", AgentsTab::Bench, "New bench"),
        ("AGENTS", AgentsTab::Roster, "New agent"),
    ] {
        let buffer = render_buffer(&mut app, 140);
        let at = heading_cell(&buffer, label);
        mouse_at(&mut app, MouseEventKind::Down(MouseButton::Left), at);
        mouse_at(&mut app, MouseEventKind::Up(MouseButton::Left), at);
        assert_eq!(app.agents_tab(), tab);
        let rows = render_rows(&mut app, 140);
        assert!(rows.iter().any(|row| row.contains(shows)), "{shows}");
        let open = rows.iter().find(|row| row.contains(label)).unwrap();
        assert!(open.contains('▾'), "{open}");
    }
}

#[test]
fn a_hovered_heading_changes_its_fill_only() {
    let mut app = crate::App::new();
    let buffer = render_buffer(&mut app, 140);
    let (column, row) = heading_cell(&buffer, "WORKFLOWS");
    let colors = test_theme().colors;
    assert_ne!(buffer[(column, row)].bg, colors.surface_hover);
    mouse_at(&mut app, MouseEventKind::Moved, (column, row));
    assert_eq!(
        app.hover(),
        Some(HoverTarget::AgentTab(AgentsTab::Workflows))
    );
    let buffer = render_buffer(&mut app, 140);
    let cell = &buffer[(column, row)];
    assert_eq!(cell.bg, colors.surface_hover);
    // The label keeps the shared heading's gray.
    let gray = crate::components::content_text(&test_theme()).fg;
    assert_eq!(Some(cell.fg), gray);
}

#[test]
fn a_heading_counts_its_list() {
    let mut app = crate::App::new();
    app.process_command(crate::events::UiCommand::SetAgentDefinitions(
        (0..12)
            .map(|n| crate::events::AgentDefinitionSummary {
                name: format!("def{n}"),
                ..Default::default()
            })
            .collect(),
    ));
    let rows = render_rows(&mut app, 140);
    let heading = rows.iter().find(|row| row.contains("AGENTS ")).unwrap();
    assert!(heading.contains("12"), "{heading}");
}

#[test]
fn alt_digits_keep_their_numbers() {
    let mut app = crate::App::new();
    for (digit, tab) in [
        ('5', AgentsTab::Archive),
        ('7', AgentsTab::Workflows),
        ('4', AgentsTab::Bench),
        ('6', AgentsTab::Integrations),
    ] {
        app.handle_key(KeyEvent::new(KeyCode::Char(digit), KeyModifiers::ALT));
        assert_eq!(app.agents_tab(), tab);
    }
}
