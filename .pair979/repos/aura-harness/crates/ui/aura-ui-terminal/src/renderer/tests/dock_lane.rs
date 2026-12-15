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
        assert_eq!(cells.len(), ShellApp::COUNT, "{screen}");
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
fn hovering_an_icon_fills_its_square_cell_and_writes_no_name() {
    let hover = test_theme().colors.surface_hover;
    for hosted in [false, true] {
        let mut app = app(hosted);
        render_buffer(&mut app, WIDTH);
        for target in ShellApp::ALL {
            let cell = app.dock_chrome()[target.index()].area;
            assert_eq!((cell.width, cell.height), (2, 1), "{target:?}: {cell:?}");
            // Either column of the cell is over it.
            mouse_at(&mut app, MouseEventKind::Moved, (cell.right() - 1, cell.y));
            let buffer = render_buffer(&mut app, WIDTH);
            let shown = lane(&buffer);
            for column in cell.left()..cell.right() {
                assert_eq!(buffer[(column, cell.y)].bg, hover, "{target:?} {hosted}");
            }
            for column in [cell.left() - 1, cell.right()] {
                assert_ne!(buffer[(column, cell.y)].bg, hover, "{target:?} {hosted}");
            }
            for app in ShellApp::ALL {
                assert!(!shown.contains(app.label()), "{hosted}: {shown:?}");
            }
            assert_eq!(shown, lane(&render_buffer(&mut self::app(hosted), WIDTH)));

            // Off the icon, in the gap after it, the fill goes.
            mouse_at(&mut app, MouseEventKind::Moved, (cell.right(), cell.y));
            let buffer = render_buffer(&mut app, WIDTH);
            assert_ne!(buffer[(cell.x, cell.y)].bg, hover);
        }
    }
}

#[test]
fn a_dock_icon_is_a_square_button_lit_with_the_buttons_hover() {
    let theme = test_theme();
    let lit = crate::design::button_hover(&theme);
    for hosted in [false, true] {
        let mut app = app(hosted);
        render_buffer(&mut app, WIDTH);
        let front = app.shell_app();
        for target in ShellApp::ALL {
            let cell = app.dock_chrome()[target.index()].area;
            let icon = target.icon().expect("every app has an icon");
            // The icon's glyph starts the cell, with no padding before it,
            // and its second column is the blank it is drawn across.
            let buffer = render_buffer(&mut app, WIDTH);
            assert_eq!(symbol(&buffer, cell.x, cell.y), icon.glyph(hosted));
            assert_eq!(symbol(&buffer, cell.x + 1, cell.y), " ");
            assert_eq!(symbol(&buffer, cell.x - 1, cell.y), " ");

            mouse_at(&mut app, MouseEventKind::Moved, (cell.x, cell.y));
            let buffer = render_buffer(&mut app, WIDTH);
            let fg = if target == front {
                theme.colors.success
            } else {
                lit.fg.expect("the hover's text color")
            };
            for column in cell.left()..cell.right() {
                let shown = &buffer[(column, cell.y)];
                assert_eq!(Some(shown.bg), lit.bg, "{target:?} {hosted}");
                assert_eq!(shown.fg, fg, "{target:?} {hosted}");
            }
        }
    }
}

#[test]
fn only_a_front_end_that_draws_icons_keeps_the_icon_button_marks() {
    use crate::components::icon_button_mark;
    let mut terminal = self::app(false);
    let buffer = render_buffer(&mut terminal, WIDTH);
    assert!(
        buffer
            .content
            .iter()
            .all(|cell| icon_button_mark(cell).is_none()),
        "a terminal shows plain cells"
    );
    let mut window = self::app(true);
    let buffer = render_buffer(&mut window, WIDTH);
    for cell in window.dock_chrome() {
        let area = cell.area;
        let mark = icon_button_mark(&buffer[(area.x, area.y)]);
        assert_eq!(mark, Some((area.width, 0)), "{:?}", cell.app);
    }
}
