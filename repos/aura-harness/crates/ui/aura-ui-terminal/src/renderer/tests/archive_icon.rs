//! ARCHIVE's box, the first of the agents bar's icon tabs, before
//! INTEGRATIONS' plug and BENCH's wrench.

use super::*;
use crate::app::{AgentsTab, HoverTarget};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEventKind};

fn box_cell(buffer: &ratatui::buffer::Buffer) -> (u16, u16) {
    let row = row_of(buffer, "📦");
    let (column, _) = find_cell(buffer, row, "📦").unwrap();
    (column, row)
}

#[test]
fn the_box_is_the_first_icon_after_the_labels() {
    let mut app = crate::App::new();
    for width in [120, 160, 240] {
        let rows = render_rows(&mut app, width);
        let bar = rows.iter().find(|row| row.contains("🔧")).unwrap();
        let labels_end = bar.find("WFL").or_else(|| bar.find("WORKFLOWS")).unwrap();
        let archive = bar.find("📦").expect("the box is drawn");
        let plug = bar.find("🔌").unwrap();
        let wrench = bar.find("🔧").unwrap();
        assert!(
            labels_end < archive && archive < plug && plug < wrench,
            "{bar}"
        );
        assert_eq!(
            bar[archive + "📦".len()..plug].trim(),
            "│",
            "neighbours: {bar}"
        );
        assert!(!bar.contains("ARCHIVE") && !bar.contains("ARC "), "{bar}");
    }
}

#[test]
fn clicking_the_box_opens_archive_and_keeps_it_lit() {
    let mut app = crate::App::new();
    let buffer = render_buffer(&mut app, 140);
    let at = box_cell(&buffer);
    assert_ne!(app.agents_tab(), AgentsTab::Archive);
    mouse_at(&mut app, MouseEventKind::Down(MouseButton::Left), at);
    mouse_at(&mut app, MouseEventKind::Up(MouseButton::Left), at);
    assert_eq!(app.agents_tab(), AgentsTab::Archive);
    app.settle_tab_swipes();
    assert!(render_rows(&mut app, 140)
        .iter()
        .any(|row| row.contains("No archived agents.")));
    for _ in 0..2 {
        let buffer = render_buffer(&mut app, 140);
        let (column, row) = box_cell(&buffer);
        let lit = buffer[(column, row)].style();
        let colors = test_theme().colors;
        assert!(!lit.add_modifier.contains(Modifier::BOLD), "{lit:?}");
        assert_eq!(lit.fg, Some(colors.text));
        let edge = (0..column)
            .rev()
            .find(|&x| buffer[(x, row)].symbol() == "│")
            .expect("the tab edge");
        assert_eq!(buffer[(edge, row)].fg, colors.success);
    }
}

#[test]
fn the_box_is_not_named_while_the_pointer_is_over_it() {
    let mut app = crate::App::new();
    let buffer = render_buffer(&mut app, 140);
    let (column, row) = box_cell(&buffer);
    assert!(find_cell(&buffer, row + 2, "Archive").is_none());
    mouse_at(&mut app, MouseEventKind::Moved, (column, row));
    assert_eq!(app.hover(), Some(HoverTarget::AgentTab(AgentsTab::Archive)));
    let buffer = render_buffer(&mut app, 140);
    assert!(
        find_cell(&buffer, row + 2, "Archive").is_none(),
        "no hover label"
    );
}

#[test]
fn alt_five_still_opens_archive_and_alt_seven_workflows() {
    let mut app = crate::App::new();
    app.handle_key(KeyEvent::new(KeyCode::Char('5'), KeyModifiers::ALT));
    assert_eq!(app.agents_tab(), AgentsTab::Archive);
    app.handle_key(KeyEvent::new(KeyCode::Char('7'), KeyModifiers::ALT));
    assert_eq!(app.agents_tab(), AgentsTab::Workflows);
    app.handle_key(KeyEvent::new(KeyCode::Char('4'), KeyModifiers::ALT));
    assert_eq!(app.agents_tab(), AgentsTab::Bench);
}
