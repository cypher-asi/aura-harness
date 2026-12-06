//! The drawer at a front end's taller list pitch: one band of list rows,
//! its header and "Finished to-dos" single-line headings, its items'
//! lines at the two-line pitch, and nothing recorded in a terminal. Its
//! header and history rows fill under the pointer as every hovered
//! heading does.

use super::*;
use crate::app::ListPitch;
use ratatui::buffer::Buffer;

/// The desktop's pitch at its 14 pt font: 18 px cells, a gap of 9.
const DESKTOP: ListPitch = ListPitch { cell: 18, gap: 9 };

/// `app` drawn on a 160 by 30 screen.
fn drawn(app: &mut App) -> Buffer {
    let backend = ratatui::backend::TestBackend::new(160, 30);
    let mut terminal = ratatui::Terminal::new(backend).unwrap();
    terminal
        .draw(|frame| super::super::super::render(frame, app, &Theme::cyber()))
        .unwrap();
    terminal.backend().buffer().clone()
}

fn texts(buffer: &Buffer) -> Vec<String> {
    (0..buffer.area.height)
        .map(|y| {
            (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol())
                .collect()
        })
        .collect()
}

/// The row `needle` is on and the drawer's first and last inner columns
/// there, inside its side borders.
fn inner_row(rows: &[String], needle: &str) -> (u16, u16, u16) {
    let (y, row) = row_with(rows, needle).unwrap_or_else(|| panic!("no {needle:?}"));
    let cells: Vec<char> = row.chars().collect();
    let at = row[..row.find(needle).unwrap()].chars().count();
    let left = cells[..at].iter().rposition(|&c| c == '│').unwrap();
    let right = at + cells[at..].iter().position(|&c| c == '│').unwrap();
    let column = |x: usize| u16::try_from(x).unwrap();
    (column(y), column(left + 1), column(right - 1))
}

fn move_to(app: &mut App, (column, row): (u16, u16)) {
    app.handle_mouse(MouseEvent {
        kind: MouseEventKind::Moved,
        column,
        row,
        modifiers: KeyModifiers::empty(),
    });
}

/// Whether the row's first and last inner cells take the hover fill.
fn filled(buffer: &Buffer, (y, left, right): (u16, u16, u16)) -> bool {
    let hover = Theme::cyber().colors.surface_hover;
    buffer[(left, y)].bg == hover && buffer[(right, y)].bg == hover
}

#[test]
fn at_the_desktop_pitch_the_drawer_is_a_band_of_list_rows() {
    let mut app = App::new();
    app.process_command(three_todos());
    app.set_list_pitch(DESKTOP);
    let buffer = drawn(&mut app);
    let rows = texts(&buffer);
    let (header, x, _) = inner_row(&rows, "TO-DO");
    let (history, _, _) = inner_row(&rows, "Finished to-dos");
    let band = app
        .list_bands()
        .iter()
        .find(|band| band.rows.start == header && band.columns.contains(&x))
        .unwrap_or_else(|| panic!("no band at the header:\n{}", rows.join("\n")));
    assert_eq!((band.tall, band.single, band.lead), (23, 27, Some(27)));
    assert_eq!(band.heads, [0, history - header], "the header and history");
    // The header, two items of two lines, the blank row and the history.
    assert_eq!(band.shown, 7);
    // Its rows end on the drawer's bottom border, the lines spread over
    // the rows the drawer took for them.
    let border = &rows[usize::from(band.rows.end)];
    assert!(border.contains('├') || border.contains('└'), "{border:?}");
    assert_eq!(band.rows.len(), 9, "1.5 rows for the header, 1.25 a line");
}

#[test]
fn at_the_desktop_pitch_the_drawers_rows_still_take_their_clicks() {
    let mut app = App::new();
    app.process_command(three_todos());
    app.set_list_pitch(DESKTOP);
    let rows = texts(&drawn(&mut app));
    click_on(&mut app, &rows, "Finished to-dos");
    assert!(app.todo_history_open());
    let rows = texts(&drawn(&mut app));
    click_on(&mut app, &rows, "TO-DO");
    assert!(app.todo_drawer_folded());

    let rows = texts(&drawn(&mut app));
    let (header, x, _) = inner_row(&rows, "TO-DO");
    let band = app
        .list_bands()
        .iter()
        .find(|band| band.rows.start == header && band.columns.contains(&x))
        .expect("the folded drawer's band");
    assert_eq!((band.shown, band.heads.as_slice()), (1, [0].as_slice()));
    // Right under the chat, folded to its header, it clears both lines
    // around it, so the header sits midway between them.
    assert_eq!(band.rows.len(), 1);
    assert!(band.clears_top && band.clears_foot, "{band:?}");
}

#[test]
fn at_the_desktop_pitch_the_open_drawer_clears_only_the_chats_line() {
    let mut app = App::new();
    app.process_command(three_todos());
    app.set_list_pitch(DESKTOP);
    let rows = texts(&drawn(&mut app));
    let (header, x, _) = inner_row(&rows, "TO-DO");
    let band = app
        .list_bands()
        .iter()
        .find(|band| band.rows.start == header && band.columns.contains(&x))
        .expect("the open drawer's band");
    assert!(band.clears_top && !band.clears_foot, "{band:?}");
}

#[test]
fn a_terminal_records_no_band_for_the_drawer() {
    let mut app = App::new();
    app.process_command(three_todos());
    let rows = texts(&drawn(&mut app));
    let (header, x, _) = inner_row(&rows, "TO-DO");
    let (history, _, _) = inner_row(&rows, "Finished to-dos");
    assert!(app
        .list_bands()
        .iter()
        .all(|band| !(band.rows.contains(&header) && band.columns.contains(&x))));
    // The header, two items of two rows, the blank row and the history.
    assert_eq!(history - header, 6, "{}", rows.join("\n"));
}

#[test]
fn the_header_and_history_rows_fill_under_the_pointer() {
    let mut app = App::new();
    app.process_command(three_todos());
    let buffer = drawn(&mut app);
    let rows = texts(&buffer);
    let header = inner_row(&rows, "TO-DO");
    let history = inner_row(&rows, "Finished to-dos");
    assert!(!filled(&buffer, header) && !filled(&buffer, history));

    // Anywhere on the header's row, its buttons too.
    move_to(&mut app, (header.2, header.0));
    let buffer = drawn(&mut app);
    assert!(app.todo_header_hovered());
    assert!(filled(&buffer, header), "the header fills");
    assert!(!filled(&buffer, history));

    move_to(&mut app, (history.1 + 4, history.0));
    let buffer = drawn(&mut app);
    assert!(filled(&buffer, history), "Finished to-dos fills");
    assert!(!filled(&buffer, header), "the header no longer does");
    let blank = (history.0 - 1, history.1, history.2);
    assert!(!filled(&buffer, blank), "the blank row above it stays");

    move_to(&mut app, (history.1 + 4, 0));
    let buffer = drawn(&mut app);
    assert!(!filled(&buffer, header) && !filled(&buffer, history));
}
