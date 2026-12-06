//! The plan bar lines up with the to-do drawer under it: its dot in the
//! column of the drawer's dots and chevrons, marked to be centred there
//! where the front end draws icons, its title and its `plan · …` row in
//! the columns of an item's text and detail, its count where the drawer
//! header's buttons end. Under the pointer both its rows fill from one
//! border to the other; at a front end's taller pitch it is a band of
//! the drawer's lines from border to border, so the front end runs that
//! fill on to the lines.

use super::*;
use crate::app::ListPitch;
use crate::design::ROW_INSET;
use crate::Icon;

/// Whether the frame recorded the cell at `x`, `y` as a centred icon.
fn centred(app: &App, (x, y): (u16, u16)) -> bool {
    app.content_runs()
        .iter()
        .any(|run| run.kind == crate::RunKind::CentredIcon && run.contains(x, y))
}

/// The desktop's pitch at its 14 pt font: 18 px cells, a gap of 9.
const DESKTOP: ListPitch = ListPitch { cell: 18, gap: 9 };

/// Screen widths the bar and the drawer are checked at.
const WIDTHS: [u16; 4] = [90, 120, 160, 220];

/// A plan being built, with one to-do under way, one waiting and one
/// done, on a fixed clock with no loading waits running.
fn planned(hosted: bool) -> App {
    let mut app = App::new();
    app.pin_clock(1_750_000_000);
    app.hold_loading_waits();
    app.set_host_icons(hosted);
    app.process_command(UiCommand::SetTodos(vec![
        todo("Read the parser", TodoState::Completed),
        todo("Write the lexer", TodoState::InProgress),
        todo("Run the tests", TodoState::Pending),
    ]));
    app.process_command(plan(Some("Building")));
    app
}

fn drawn(app: &mut App, width: u16) -> Buffer {
    let backend = ratatui::backend::TestBackend::new(width, 40);
    let mut terminal = ratatui::Terminal::new(backend).unwrap();
    terminal
        .draw(|frame| super::super::super::render(frame, app, &Theme::cyber()))
        .unwrap();
    terminal.backend().buffer().clone()
}

/// The last row of `buffer` holding `needle`, and the column where
/// `needle` starts on it.
fn find(buffer: &Buffer, needle: &str) -> (u16, u16) {
    (0..buffer.area.height)
        .rev()
        .find_map(|y| {
            let cells: Vec<&str> = (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol())
                .collect();
            let at = cells.concat().find(needle)?;
            let mut width = 0;
            let x = cells.iter().position(|cell| {
                width += cell.len();
                width > at
            })?;
            Some((y, u16::try_from(x).ok()?))
        })
        .unwrap_or_else(|| panic!("no {needle:?}"))
}

/// The columns of the side borders on either side of `(x, y)`.
fn borders(buffer: &Buffer, (y, x): (u16, u16)) -> (u16, u16) {
    let is_line = |col: &u16| buffer[(*col, y)].symbol() == "│";
    let left = (0..x).rev().find(is_line).expect("a left border");
    let right = (x..buffer.area.width)
        .find(is_line)
        .expect("a right border");
    (left, right)
}

#[test]
fn the_plans_dot_sits_in_the_drawers_icon_column_at_every_width() {
    for (width, hosted) in WIDTHS.into_iter().flat_map(|w| [(w, false), (w, true)]) {
        let mut app = planned(hosted);
        let buffer = drawn(&mut app, width);
        let case = format!("{width} wide, icons {hosted}");
        let (plan, title) = find(&buffer, "Fix the footer links");
        let column = title - 3;
        let dot = &buffer[(column, plan)];
        assert_eq!(dot.symbol(), "●", "{case}: the plan's dot");
        assert_eq!(
            centred(&app, (column, plan)),
            hosted,
            "{case}: the plan's dot is centred as the drawer's are"
        );
        let (_, label) = find(&buffer, "TO-DO");
        assert_eq!(label - 3, column, "{case}: the header's chevron");
        for (text, glyph) in [("Write the lexer", "◐"), ("Run the tests", "●")] {
            let (y, x) = find(&buffer, text);
            assert_eq!(x, title, "{case}: {text} starts under the title");
            let cell = &buffer[(column, y)];
            assert_eq!(cell.symbol(), glyph, "{case}: {text}'s dot");
            assert_eq!(centred(&app, (column, y)), hosted, "{case}");
        }
    }
}

#[test]
fn the_plans_rows_share_the_drawers_text_and_right_columns() {
    for width in WIDTHS {
        let mut app = planned(false);
        let buffer = drawn(&mut app, width);
        let (plan, title) = find(&buffer, "Fix the footer links");
        let (stage, detail) = find(&buffer, "plan · building");
        assert_eq!(stage, plan + 1, "{width}: the stage under the title");
        assert_eq!(detail, title, "{width}: the stage under the title");
        let (_, item) = find(&buffer, "In progress");
        assert_eq!(detail, item, "{width}: an item's detail column");

        let (_, right) = borders(&buffer, (plan, title));
        let (count_row, count) = find(&buffer, "1/3");
        assert_eq!(count_row, plan, "{width}: the count on the title row");
        let count_end = count + 3;
        assert_eq!(count_end, right - u16::try_from(ROW_INSET).unwrap());
        // The header's last button, the fold toggle, ends there too.
        let (header, _) = find(&buffer, "TO-DO");
        let toggle = Icon::Subtract.glyph(false);
        let fold = (0..buffer.area.width)
            .rev()
            .find(|&x| buffer[(x, header)].symbol() == toggle)
            .expect("the header's fold toggle");
        assert_eq!(borders(&buffer, (header, fold)).1, right, "{width}");
        assert_eq!(fold + 2, count_end, "{width}: the toggle's cell ends");
    }
}

#[test]
fn the_hovered_plan_fills_both_rows_from_border_to_border() {
    let hover = Theme::cyber().colors.surface_hover;
    for width in WIDTHS {
        let mut app = planned(true);
        let buffer = drawn(&mut app, width);
        let (plan, title) = find(&buffer, "Fix the footer links");
        let (left, right) = borders(&buffer, (plan, title));
        for y in [plan, plan + 1] {
            assert_ne!(buffer[(left + 1, y)].bg, hover, "{width}: unlit");
        }
        mouse(&mut app, MouseEventKind::Moved, (title, plan));
        let buffer = drawn(&mut app, width);
        for y in [plan, plan + 1] {
            for x in left + 1..right {
                assert_eq!(buffer[(x, y)].bg, hover, "{width}: ({x}, {y}) lit");
            }
        }
    }
}

#[test]
fn at_the_desktop_pitch_the_plan_is_a_band_from_border_to_border() {
    for width in WIDTHS {
        let mut app = planned(true);
        app.set_list_pitch(DESKTOP);
        let buffer = drawn(&mut app, width);
        let (plan, title) = find(&buffer, "Fix the footer links");
        let (left, right) = borders(&buffer, (plan, title));
        let band = app
            .list_bands()
            .iter()
            .find(|band| band.rows.contains(&plan) && band.columns.contains(&title))
            .unwrap_or_else(|| panic!("{width}: no band over the plan"));
        assert_eq!(band.columns, left..right + 1, "{width}: border to border");
        assert_eq!(band.rows.start, plan, "{width}: from under the chat");
        let border = buffer[(left, band.rows.end)].symbol();
        assert!(["├", "└"].contains(&border), "{width}: ends on {border:?}");
        assert_eq!((band.shown, band.tall), (2, 23), "{width}: two lines");
        assert!(band.heads.is_empty(), "{width}: no heading");
        // The drawer's header sits on the plan's own bottom border.
        let (header, _) = find(&buffer, "TO-DO");
        assert_eq!(header, band.rows.end + 1, "{width}");
    }
}

#[test]
fn a_long_plan_name_takes_the_rows_its_lines_reach() {
    let mut app = planned(true);
    app.set_list_pitch(DESKTOP);
    app.process_command(UiCommand::SetPlan(Some(PlanView {
        name: "Fix the footer links ".repeat(12),
        ..plan_view(Some("Building"))
    })));
    let buffer = drawn(&mut app, 120);
    let (plan, title) = find(&buffer, "Fix the footer links");
    let band = app
        .list_bands()
        .iter()
        .find(|band| band.rows.contains(&plan) && band.columns.contains(&title))
        .expect("a band over the plan");
    let lines = usize::from(band.shown);
    assert!(lines > 2, "the name wraps: {lines} lines");
    let pitch = crate::renderer::list_drawer::DockPitch::of(DESKTOP);
    assert_eq!(band.rows.len(), usize::from(pitch.rows_for_lines(lines)));
}

#[test]
fn a_terminal_records_no_band_for_the_plan() {
    let mut app = planned(false);
    let buffer = drawn(&mut app, 160);
    let (plan, title) = find(&buffer, "Fix the footer links");
    assert!(app
        .list_bands()
        .iter()
        .all(|band| !(band.rows.contains(&plan) && band.columns.contains(&title))));
    let (stage, _) = find(&buffer, "plan · building");
    assert_eq!(stage, plan + 1, "every line a row");
}
