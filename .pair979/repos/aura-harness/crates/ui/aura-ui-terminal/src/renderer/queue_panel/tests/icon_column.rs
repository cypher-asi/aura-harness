//! A queued entry's dot sits in the column of the panel's chevron,
//! recorded as a centred icon run to be centred under it where the front end
//! draws the chevron two cells wide.

use super::*;
use crate::Icon;

/// Whether the frame recorded the cell at `x`, `y` as a centred icon.
fn centred(app: &App, (x, y): (u16, u16)) -> bool {
    app.content_runs()
        .iter()
        .any(|run| run.kind == crate::RunKind::CentredIcon && run.contains(x, y))
}

#[test]
fn the_dots_sit_under_the_headers_chevron_marked_where_icons_are_drawn() {
    for hosted in [false, true] {
        let mut app = App::new();
        app.set_host_icons(hosted);
        app.process_command(queue_of(&["first message", "second message"]));
        let backend = ratatui::backend::TestBackend::new(160, 30);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal
            .draw(|frame| super::super::super::render(frame, &mut app, &Theme::cyber()))
            .unwrap();
        let buffer = terminal.backend().buffer();
        let rows = rows(&mut app);
        let column = |row: &str, needle: &str| {
            let at = row.find(needle).expect(needle);
            u16::try_from(row[..at].chars().count()).unwrap()
        };
        let (header, header_row) = row_with(&rows, "QUEUE").expect("header");
        // ` ▾  QUEUE`: the chevron is three columns before the label.
        let chevron = column(header_row, "QUEUE") - 3;
        let header = u16::try_from(header).unwrap();
        let glyph = buffer[(chevron, header)].symbol();
        assert_eq!(glyph, Icon::FoldOpen.glyph(hosted), "{hosted}");
        for text in ["first message", "second message"] {
            let (y, row) = row_with(&rows, text).expect(text);
            assert_eq!(column(row, text) - 3, chevron, "{hosted}: {text}");
            let y = u16::try_from(y).unwrap();
            let cell = &buffer[(chevron, y)];
            assert_eq!(cell.symbol(), "●", "{hosted}: {text}");
            assert_eq!(centred(&app, (chevron, y)), hosted, "{hosted}: {text}");
        }
    }
}
