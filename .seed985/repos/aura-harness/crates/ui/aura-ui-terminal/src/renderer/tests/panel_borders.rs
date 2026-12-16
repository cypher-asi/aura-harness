//! With the panels' borders off their lines go blank and nothing else
//! moves: the same cells hold the same text, the panels the same rects,
//! and a long list still shows its scrollbar's thumb.

use super::*;
use crate::components::{Message, MessageRole};

/// What drawing a line can leave in a cell.
const LINES: &str = "│─┌┐└┘├┤┬┴┼╭╮╰╯";

fn screen(app: &mut crate::App, borders: bool, size: (u16, u16)) -> Vec<Vec<String>> {
    // On a held clock: frames compared whole show the same FILES tab
    // wait, however long the machine takes between them.
    app.hold_frame_time();
    let theme = Theme::cyber().with_panel_borders(borders);
    let mut terminal =
        ratatui::Terminal::new(ratatui::backend::TestBackend::new(size.0, size.1)).unwrap();
    terminal
        .draw(|frame| super::super::render(frame, app, &theme))
        .unwrap();
    let buffer = terminal.backend().buffer();
    (0..buffer.area.height)
        .map(|y| {
            (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol().to_string())
                .collect()
        })
        .collect()
}

fn long_chat() -> crate::App {
    let mut app = app_with_model(None);
    for i in 0..40 {
        app.add_message(Message::new(MessageRole::User, &format!("message {i}")));
    }
    app
}

fn joined(rows: &[Vec<String>]) -> String {
    rows.iter()
        .map(|row| row.concat())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Every cell that differs with the borders off held a line and is blank
/// or a plain rule now.
fn only_lines_differ(on: &[Vec<String>], off: &[Vec<String>]) {
    for (y, (on_row, off_row)) in on.iter().zip(off).enumerate() {
        for (x, (was, now)) in on_row.iter().zip(off_row).enumerate() {
            if was != now {
                assert!(
                    LINES.contains(was.as_str()) && [" ", "─", "│"].contains(&now.as_str()),
                    "({x}, {y}): {was:?} became {now:?}\n{}",
                    joined(off)
                );
            }
        }
    }
}

#[test]
fn borders_off_blanks_the_panels_lines_and_moves_nothing() {
    for hosted in [false, true] {
        let mut app = long_chat();
        app.set_host_chrome(hosted);
        let on = screen(&mut app, true, (120, 30));
        let chrome_on = app.pane_chrome().to_vec();
        let off = screen(&mut app, false, (120, 30));

        only_lines_differ(&on, &off);
        assert_eq!(app.pane_chrome(), chrome_on.as_slice(), "hosted {hosted}");
        let text = joined(&off);
        for corner in ['┌', '┐', '└', '┘', '├', '┤'] {
            assert!(!text.contains(corner), "hosted {hosted}: {corner}\n{text}");
        }
        assert!(text.contains("message 39"), "hosted {hosted}\n{text}");
        assert!(
            text.contains('┃'),
            "the thumb stays, hosted {hosted}\n{text}"
        );
    }
}

#[test]
fn borders_on_is_the_look_it_always_had() {
    let mut app = long_chat();
    let drawn = screen(&mut app, true, (120, 30));
    let mut plain = long_chat();
    let rows = render_rows(&mut plain, 120);
    let drawn: Vec<String> = drawn.iter().map(|row| row.concat()).collect();
    assert_eq!(drawn, rows);
}
