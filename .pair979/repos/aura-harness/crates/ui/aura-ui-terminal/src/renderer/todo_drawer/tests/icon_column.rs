//! A to-do's dot sits in the column of the drawer's chevrons, the
//! header's and "Finished to-dos"'s. Where the front end draws icons, a
//! chevron spans two cells, so the dot is recorded as a centred icon run to be
//! centred across them as well; a terminal draws both one column wide
//! and leaves the dot unmarked.

use super::*;
use crate::Icon;
use ratatui::buffer::Buffer;

/// Whether the frame recorded the cell at `x`, `y` as a centred icon.
fn centred(app: &App, (x, y): (u16, u16)) -> bool {
    app.content_runs()
        .iter()
        .any(|run| run.kind == crate::RunKind::CentredIcon && run.contains(x, y))
}

/// `app` drawn on a 160 by 30 screen.
fn drawn(app: &mut App) -> Buffer {
    let backend = ratatui::backend::TestBackend::new(160, 30);
    let mut terminal = ratatui::Terminal::new(backend).unwrap();
    terminal
        .draw(|frame| super::super::super::render(frame, app, &Theme::cyber()))
        .unwrap();
    terminal.backend().buffer().clone()
}

/// The row of `buffer` holding `needle`, the last one, and the column
/// where `needle` starts on it.
fn find(buffer: &Buffer, needle: &str) -> (u16, u16) {
    (0..buffer.area.height)
        .rev()
        .find_map(|y| {
            let cells: Vec<&str> = (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol())
                .collect();
            let text = cells.concat();
            let at = text.find(needle)?;
            let mut width = 0;
            let x = cells.iter().position(|cell| {
                width += cell.len();
                width > at
            })?;
            Some((y, u16::try_from(x).ok()?))
        })
        .unwrap_or_else(|| panic!("no {needle:?}"))
}

#[test]
fn the_dots_sit_in_the_chevrons_column_marked_where_icons_are_drawn() {
    for hosted in [false, true] {
        let mut app = App::new();
        app.set_host_icons(hosted);
        app.process_command(three_todos());
        let buffer = drawn(&mut app);
        // ` ▾  TO-DO`: the chevron is three columns before the label.
        let (header, label) = find(&buffer, "TO-DO");
        let column = label - 3;
        let chevron = &buffer[(column, header)];
        assert_eq!(chevron.symbol(), Icon::FoldOpen.glyph(hosted), "{hosted}");
        let (history, words) = find(&buffer, "Finished to-dos");
        assert_eq!(words - 3, column, "{hosted}: the history's chevron");
        let folded = &buffer[(column, history)];
        assert_eq!(folded.symbol(), Icon::FoldClosed.glyph(hosted));
        for (text, dot) in [("Write the lexer", "◐"), ("Run the tests", "●")] {
            let (y, x) = find(&buffer, text);
            assert_eq!(x - 3, column, "{hosted}: {text}'s text column");
            let cell = &buffer[(column, y)];
            assert_eq!(cell.symbol(), dot, "{hosted}: {text}");
            assert_eq!(
                centred(&app, (column, y)),
                hosted,
                "{hosted}: {text}'s dot centred only where icons are drawn"
            );
        }
    }
}
