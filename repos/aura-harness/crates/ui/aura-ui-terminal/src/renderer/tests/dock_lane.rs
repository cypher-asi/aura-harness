//! The dock in the footer lane: the left panel runs down level with the
//! middle panel, and the dock's icons, with no labels or frame, sit on
//! the footer row with the model selector.

use super::*;
use crate::ShellApp;
use crossterm::event::MouseEventKind;
use ratatui::buffer::Buffer;

const WIDTH: u16 = 150;

/// The footer row, the screen's last ([`render_buffer`] draws 30 rows).
const FOOTER_ROW: u16 = 29;

/// The row the panels' bottom borders are on.
const BORDER_ROW: u16 = FOOTER_ROW - 1;

/// An app with a model, drawn by a front end that hosts its chrome and
/// icons or by a terminal.
fn app(hosted: bool) -> crate::App {
    let mut app = app_with_model(None);
    app.set_host_chrome(hosted);
    app.set_host_icons(hosted);
    app
}

fn symbol(buffer: &Buffer, x: u16, y: u16) -> &str {
    buffer[(x, y)].symbol()
}

/// The left panel's columns, from its bottom-left corner to its
/// bottom-right one on the border row.
fn left_columns(buffer: &Buffer) -> std::ops::Range<u16> {
    let width = buffer.area.width;
    let start = (0..width).find(|&x| symbol(buffer, x, BORDER_ROW) == "└");
    let start = start.expect("the left panel's corner");
    let end = (start..width).find(|&x| symbol(buffer, x, BORDER_ROW) == "┘");
    start..end.expect("the left panel's other corner") + 1
}

/// The footer row's text under the left panel.
fn lane(buffer: &Buffer) -> String {
    left_columns(buffer)
        .map(|x| symbol(buffer, x, FOOTER_ROW))
        .collect()
}

fn shown(buffer: &Buffer) -> String {
    (0..buffer.area.height)
        .map(|y| {
            (0..buffer.area.width)
                .map(|x| symbol(buffer, x, y))
                .collect()
        })
        .collect::<Vec<String>>()
        .join("\n")
}

#[test]
fn the_left_panel_ends_level_with_the_middle_panel() {
    for hosted in [false, true] {
        for shell in ShellApp::ALL {
            let mut app = app(hosted);
            app.switch_shell_app(shell);
            let buffer = render_buffer(&mut app, WIDTH);
            let screen = shown(&buffer);
            let left = left_columns(&buffer);
            // The left panel's side border runs down to its corner, and
            // nothing of it is under that.
            assert_eq!(symbol(&buffer, left.start, BORDER_ROW - 1), "│", "{screen}");
            assert_ne!(symbol(&buffer, left.start, FOOTER_ROW), "│", "{screen}");
            // The middle panel's bottom border, the input box's under
            // Home and the main panel's under Profile and Settings, is
            // on the same row, right of it.
            let middle = (left.end..WIDTH).find(|&x| symbol(&buffer, x, BORDER_ROW) == "└");
            assert!(middle.is_some(), "{shell:?} {hosted}:\n{screen}");
            if hosted {
                let agents = app
                    .pane_chrome()
                    .iter()
                    .find(|pane| pane.pane == crate::app::Pane::Agents)
                    .map(|pane| pane.area)
                    .expect("the agents panel");
                assert_eq!(agents.bottom(), FOOTER_ROW, "{screen}");
            }
        }
    }
}

#[test]
fn the_dock_sits_on_the_model_selectors_row_under_the_left_panel() {
    for hosted in [false, true] {
        let mut app = app(hosted);
        let buffer = render_buffer(&mut app, WIDTH);
        let screen = shown(&buffer);
        let footer: String = (0..WIDTH).map(|x| symbol(&buffer, x, FOOTER_ROW)).collect();
        assert!(footer.contains("qwen3:4b"), "the model's row:\n{screen}");
        let left = left_columns(&buffer);
        let cells = app.dock_chrome();
        assert_eq!(cells.len(), 3, "{screen}");
        for cell in cells {
            assert_eq!(cell.area.y, FOOTER_ROW, "{cell:?}");
            assert!(cell.area.x > left.start, "{cell:?} in {left:?}");
            assert!(cell.area.right() < left.end, "{cell:?} in {left:?}");
        }
    }
}

#[test]
fn the_dock_shows_its_icons_with_no_labels_or_frame() {
    for hosted in [false, true] {
        let mut app = app(hosted);
        let lane = lane(&render_buffer(&mut app, WIDTH));
        for app in ShellApp::ALL {
            assert!(!lane.contains(app.label()), "{lane:?}");
        }
        assert!(!lane.contains(['┌', '└', '│', '─', '┐', '┘']), "{lane:?}");
        let icons = [
            aura_ui::icon::Icon::Home,
            aura_ui::icon::Icon::User,
            aura_ui::icon::Icon::Settings,
        ];
        for icon in icons {
            assert!(lane.contains(icon.glyph(hosted)), "{icon:?}: {lane:?}");
        }
    }
}

#[test]
fn hovering_an_icon_names_its_app_and_fills_its_cell() {
    let mut app = app(false);
    render_buffer(&mut app, WIDTH);
    let cell = app.dock_chrome()[ShellApp::Settings.index()].area;
    mouse_at(&mut app, MouseEventKind::Moved, (cell.x + 1, cell.y));
    let buffer = render_buffer(&mut app, WIDTH);
    let hover = test_theme().colors.surface_hover;
    assert_eq!(buffer[(cell.x, cell.y)].bg, hover);
    let shown = lane(&buffer);
    let name = shown.find("SETTINGS").expect("the name under the pointer");

    // Off the icons, on the name itself, the fill and the name go.
    let left = left_columns(&buffer).start;
    let name = left + u16::try_from(shown[..name].chars().count()).unwrap();
    mouse_at(&mut app, MouseEventKind::Moved, (name, cell.y));
    let buffer = render_buffer(&mut app, WIDTH);
    assert_ne!(buffer[(cell.x, cell.y)].bg, hover);
    assert!(!lane(&buffer).contains("SETTINGS"));
}
