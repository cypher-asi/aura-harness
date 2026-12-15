//! The panel at a front end's taller list pitch: one band of list rows,
//! its header and `Show less` single-line headings, each entry's two
//! lines at the two-line pitch, in the footprint its rows take on the
//! grid, and nothing recorded in a terminal. Its header and `Show less`
//! fill under the pointer as every hovered heading does.

use super::{press, queue_of, rows_in};
use crate::app::ListPitch;
use crate::{App, Theme};
use crossterm::event::{MouseButton, MouseEventKind};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

/// The desktop's pitch at its 14 pt font: 18 px cells, a gap of 9.
const DESKTOP: ListPitch = ListPitch { cell: 18, gap: 9 };
const TALL: u16 = 50;

/// An app with `count` queued entries, drawn at `pitch`.
fn queued(count: usize, pitch: ListPitch) -> App {
    let texts: Vec<String> = (1..=count).map(|i| format!("m{i}")).collect();
    let texts: Vec<&str> = texts.iter().map(String::as_str).collect();
    let mut app = App::new();
    app.process_command(queue_of(&texts));
    app.set_list_pitch(pitch);
    let _ = rows_in(&mut app, TALL);
    app
}

/// `app` drawn on a 160 by [`TALL`] screen.
fn drawn(app: &mut App) -> Buffer {
    let backend = ratatui::backend::TestBackend::new(160, TALL);
    let mut terminal = ratatui::Terminal::new(backend).unwrap();
    terminal
        .draw(|frame| super::super::super::render(frame, app, &Theme::cyber()))
        .unwrap();
    terminal.backend().buffer().clone()
}

fn header(app: &App) -> Rect {
    app.queue_areas().header.expect("the header")
}

/// The band whose first row is `row`'s.
fn band_at(app: &App, row: Rect) -> Option<&crate::ListBand> {
    app.list_bands()
        .iter()
        .find(|band| band.rows.start == row.y && band.columns.contains(&row.x))
}

/// Whether `row`'s first and last cells take the hover fill.
fn filled(buffer: &Buffer, row: Rect) -> bool {
    let hover = Theme::cyber().colors.surface_hover;
    buffer[(row.x, row.y)].bg == hover && buffer[(row.right() - 1, row.y)].bg == hover
}

fn click(app: &mut App, area: Option<Rect>) {
    let area = area.expect("the part is drawn");
    for kind in [
        MouseEventKind::Down(MouseButton::Left),
        MouseEventKind::Up(MouseButton::Left),
    ] {
        press(app, kind, (area.x, area.y));
    }
    let _ = rows_in(app, TALL);
}

#[test]
fn at_the_desktop_pitch_the_panel_is_a_band_of_list_rows() {
    let mut app = queued(3, DESKTOP);
    let buffer = drawn(&mut app);
    let header = header(&app);
    let band = band_at(&app, header).expect("a band at the header");
    assert_eq!((band.tall, band.single, band.lead), (23, 27, Some(27)));
    assert_eq!(band.heads, [0]);
    assert_eq!(band.shown, 7, "the header and three entries of two lines");
    assert_eq!(band.rows.len(), 9, "1.5 rows for the header, 1.25 a line");
    let border = buffer[(band.columns.start, band.rows.end)].symbol();
    assert!(border == "├" || border == "└", "{border:?}");
}

#[test]
fn at_the_desktop_pitch_the_panel_keeps_its_footprint_and_shows_fewer() {
    let mut app = queued(12, DESKTOP);
    assert_eq!(
        app.queue_areas().rows.len(),
        4,
        "five entries' rows hold four"
    );
    let more = app.queue_areas().more;
    click(&mut app, more);
    let areas = app.queue_areas();
    assert_eq!(areas.rows.len(), 7, "twenty rows hold seven and Show less");
    let less = areas.less.expect("Show less");
    let header = header(&app);
    let band = band_at(&app, header).expect("a band at the header");
    assert_eq!(
        band.heads,
        [0, less.y - header.y],
        "the header and Show less"
    );
    assert_eq!(band.shown, 1 + 14 + 1);
    click(&mut app, Some(less));
    assert_eq!(app.queue_areas().rows.len(), 4, "back to the first view");
}

#[test]
fn a_terminal_records_no_band_for_the_panel() {
    let app = queued(12, ListPitch::default());
    let header = header(&app);
    assert!(band_at(&app, header).is_none());
    assert_eq!(app.queue_areas().rows.len(), 5);
}

#[test]
fn the_header_and_show_less_fill_under_the_pointer() {
    let mut app = queued(12, ListPitch::default());
    let header = header(&app);
    let more = app.queue_areas().more.expect("+N more");
    assert!(!filled(&drawn(&mut app), header));
    for at in [(header.x + 1, header.y), (more.x, more.y)] {
        press(&mut app, MouseEventKind::Moved, at);
        assert!(
            filled(&drawn(&mut app), header),
            "the header fills at {at:?}"
        );
    }

    click(&mut app, Some(more));
    let less = app.queue_areas().less.expect("Show less");
    press(&mut app, MouseEventKind::Moved, (less.x + 4, less.y));
    let buffer = drawn(&mut app);
    assert!(filled(&buffer, less), "Show less fills");
    assert!(!filled(&buffer, header), "the header no longer does");

    press(&mut app, MouseEventKind::Moved, (less.x + 4, 0));
    let buffer = drawn(&mut app);
    assert!(!filled(&buffer, less) && !filled(&buffer, header));
}

#[test]
fn at_the_desktop_pitch_a_collapsed_panel_under_the_chat_clears_both_lines() {
    let mut app = queued(3, DESKTOP);
    let open = band_at(&app, header(&app)).expect("the open panel's band");
    assert!(open.clears_top && !open.clears_foot, "{open:?}");

    app.toggle_queue_collapsed();
    let _ = rows_in(&mut app, TALL);
    let folded = band_at(&app, header(&app)).expect("the collapsed panel's band");
    assert_eq!(
        (folded.shown, folded.rows.len()),
        (1, 1),
        "its header alone"
    );
    assert!(folded.clears_top && folded.clears_foot, "{folded:?}");
}
