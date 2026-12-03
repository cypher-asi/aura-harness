//! BENCH's wrench at the right end of the agents panel's header bar.

use super::*;
use crate::app::{AgentsTab, HoverTarget};
use crossterm::event::{MouseButton, MouseEventKind};

/// The cell the wrench is drawn in on the bar's labels row: its column
/// and row.
fn wrench_cell(buffer: &ratatui::buffer::Buffer) -> (u16, u16) {
    let row = row_of(buffer, "🔧");
    let (column, _) = find_cell(buffer, row, "🔧").unwrap();
    (column, row)
}

#[test]
fn the_agents_bar_ends_in_benchs_wrench_instead_of_its_label() {
    let mut app = crate::App::new();
    for width in [120, 160] {
        let rows = render_rows(&mut app, width);
        let tabs = rows
            .iter()
            .position(|row| row.contains("🔧"))
            .unwrap_or_else(|| panic!("no wrench in:\n{}", rows.join("\n")));
        let bar = &rows[tabs];
        assert!(!bar.contains("BENCH") && !bar.contains("BEN "), "{bar}");
        let labels_end = bar.find("WFL").or_else(|| bar.find("WORKFLOWS")).unwrap();
        let wrench = bar.find("🔧").unwrap();
        assert!(
            labels_end < wrench,
            "the wrench comes after WORKFLOWS: {bar}"
        );
        // Nothing but its second column, its cell's padding and the frame
        // between the wrench and the panel's right border.
        // The cells are padded at roomier widths and tight at others.
        let after: String = bar[wrench + "🔧".len()..].chars().take(3).collect();
        assert!(after == "  │" || after.starts_with(" │"), "{bar}");
        // BENCH's name shows only as its section's heading, under the bar.
        let heading = rows.iter().position(|row| row.contains("BENCH"));
        assert!(heading.is_some_and(|row| row > tabs), "{rows:#?}");
    }
}

#[test]
fn clicking_the_wrench_opens_bench_and_lights_it() {
    let mut app = crate::App::new();
    let buffer = render_buffer(&mut app, 120);
    let (column, row) = wrench_cell(&buffer);
    assert_ne!(app.agents_tab(), AgentsTab::Bench);
    mouse_at(
        &mut app,
        MouseEventKind::Down(MouseButton::Left),
        (column, row),
    );
    mouse_at(
        &mut app,
        MouseEventKind::Up(MouseButton::Left),
        (column, row),
    );
    assert_eq!(app.agents_tab(), AgentsTab::Bench);

    app.settle_tab_swipes();
    let buffer = render_buffer(&mut app, 120);
    let (column, row) = wrench_cell(&buffer);
    let lit = buffer[(column, row)].style();
    let colors = test_theme().colors;
    assert!(!lit.add_modifier.contains(Modifier::BOLD), "{lit:?}");
    assert_eq!(lit.fg, Some(colors.text));
    assert_eq!(lit.bg, Some(Color::Reset));
    let edge = (0..column)
        .rev()
        .find(|&x| buffer[(x, row)].symbol() == "│")
        .expect("the tab edge");
    assert_eq!(buffer[(edge, row)].fg, colors.success);
}

#[test]
fn the_wrench_is_not_named_while_the_pointer_is_over_it() {
    let mut app = crate::App::new();
    let buffer = render_buffer(&mut app, 120);
    assert!(
        (0..buffer.area.height).all(|y| find_cell(&buffer, y, "Bench").is_none()),
        "no name until hovered"
    );
    let (column, row) = wrench_cell(&buffer);
    mouse_at(&mut app, MouseEventKind::Moved, (column, row));
    assert_eq!(app.hover(), Some(HoverTarget::AgentTab(AgentsTab::Bench)));

    let buffer = render_buffer(&mut app, 120);
    let (column, row) = wrench_cell(&buffer);
    let colors = test_theme().colors;
    assert_eq!(buffer[(column, row)].style().bg, Some(colors.surface_hover));
    assert!(
        (0..buffer.area.height).all(|y| find_cell(&buffer, y, "Bench").is_none()),
        "no hover label"
    );
}
