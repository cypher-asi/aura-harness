//! Profile and Settings list their areas and draw their pages on the
//! shared list rows CHANNELS uses: the same item lines from the body's
//! top row, page headings and labels at the names' column, a whole row
//! taking a click, and the list pitch's taller rows at a front end that
//! sets one.

use super::*;
use crate::app::ListPitch;
use crate::components::{CellState, StatusIcon};
use crate::design::NAME_COLUMN;
use crate::view::ListItem;
use crate::ShellApp;
use crossterm::event::{MouseButton, MouseEventKind};
use ratatui::buffer::Buffer;

const WIDTH: u16 = 150;

/// The desktop's pitch at its 14 pt font: 18 px cells, a gap of 9.
const DESKTOP: ListPitch = ListPitch { cell: 18, gap: 9 };

fn settings_app() -> crate::App {
    let mut app = app_with_model(None);
    app.switch_shell_app(ShellApp::Settings);
    app
}

/// The inside of the panel whose row `y` shows `text` at column `x`:
/// from the column after the border left of it to its right border.
fn inner_columns(buffer: &Buffer, (x, y): (u16, u16)) -> std::ops::Range<u16> {
    let border = |c: u16| buffer[(c, y)].symbol() == "│";
    let left = (0..x).rev().find(|&c| border(c)).expect("a left border");
    let right = (x..buffer.area.width)
        .find(|&c| border(c))
        .expect("a right border");
    left + 1..right
}

/// Where `text` is first drawn.
fn place(buffer: &Buffer, text: &str) -> (u16, u16) {
    let y = row_of(buffer, text);
    let (x, _) = find_cell(buffer, y, text).expect("on its row");
    (x, y)
}

#[test]
fn each_area_row_is_the_shared_list_item_from_the_bodys_top_row() {
    let mut app = settings_app();
    let buffer = render_buffer(&mut app, WIDTH);
    let (x, y) = place(&buffer, "Keyboard");
    mouse_at(&mut app, MouseEventKind::Moved, (x, y));
    let buffer = render_buffer(&mut app, WIDTH);
    let theme = test_theme();
    let names = crate::SettingsArea::NAMES;
    let (x, top) = place(&buffer, names[0]);
    let columns = inner_columns(&buffer, (x, top));
    let start = columns.start;
    assert!(
        buffer[(start, top - 1)].symbol() == "─",
        "the first area sits right under the body's top border"
    );
    for (offset, name) in (0u16..).zip(names) {
        let state = match offset {
            0 => CellState::Selected,
            5 => CellState::Hovered,
            _ => CellState::Normal,
        };
        let item = ListItem::new(state, StatusIcon::new("", theme.colors.muted), *name);
        let width = usize::from(columns.end - start);
        let mut expected = Buffer::empty(ratatui::layout::Rect::new(0, 0, columns.end, 1));
        expected.set_line(start, 0, &item.line(width, &theme), columns.end - start);
        for column in columns.clone() {
            let (got, want) = (&buffer[(column, top + offset)], &expected[(column, 0)]);
            assert_eq!(
                (got.symbol(), got.fg, got.bg),
                (want.symbol(), want.fg, want.bg),
                "{name} at column {column}"
            );
        }
    }
}

#[test]
fn page_headings_and_labels_line_up_and_a_whole_control_row_takes_the_click() {
    let mut app = settings_app();
    app.pick_shell_area(3);
    let buffer = render_buffer(&mut app, WIDTH);
    let (heading_x, heading_y) = place(&buffer, "WHEN A LONG TURN ENDS");
    let (label_x, label_y) = place(&buffer, "Terminal bell");
    assert_eq!(heading_x, label_x, "headings and labels share a column");
    let columns = inner_columns(&buffer, (label_x, label_y));
    assert_eq!(usize::from(label_x - columns.start), NAME_COLUMN);

    // A heading takes no click; a control's row does, at its far end.
    let before = *app.alert_settings();
    mouse_at(
        &mut app,
        MouseEventKind::Down(MouseButton::Left),
        (columns.end - 1, heading_y),
    );
    assert_eq!(*app.alert_settings(), before);
    mouse_at(
        &mut app,
        MouseEventKind::Down(MouseButton::Left),
        (columns.end - 1, label_y),
    );
    assert_eq!(app.alert_settings().bell, !before.bell);
}

#[test]
fn profile_and_settings_rows_are_taller_at_a_front_ends_pitch() {
    for (shell, area_name, page_text) in [
        (ShellApp::Settings, "Appearance", "PANEL BORDERS"),
        (ShellApp::Profile, "Overview", "Account details"),
    ] {
        let mut app = app_with_model(None);
        app.switch_shell_app(shell);
        app.set_list_pitch(DESKTOP);
        let buffer = render_buffer(&mut app, WIDTH);
        for text in [area_name, page_text] {
            let (x, y) = place(&buffer, text);
            let band = app
                .list_bands()
                .iter()
                .find(|band| band.rows.contains(&y) && band.columns.contains(&x));
            assert!(
                band.is_some_and(|band| band.tall > DESKTOP.cell),
                "{shell:?}: no taller band over {text:?}"
            );
        }
    }
}
