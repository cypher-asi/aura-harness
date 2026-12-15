//! Send Now's words read as the row's headline does: the list's first
//! tier (`list_primary`) in the content face, on a selected row
//! `on_selection`. Its icon keeps the button's own look and mark, so the
//! button still lights and takes the click as one.

use super::super::actions::{send_now, SEND_LABEL};
use super::*;
use crate::components::text_button_mark;
use crate::{CellRun, RunKind};
use ratatui::buffer::Buffer;
use ratatui::style::Color;

/// `app` drawn on a 160 by 30 screen.
fn drawn(app: &mut App) -> Buffer {
    let backend = ratatui::backend::TestBackend::new(160, 30);
    let mut terminal = ratatui::Terminal::new(backend).unwrap();
    terminal
        .draw(|frame| super::super::super::render(frame, app, &Theme::cyber()))
        .unwrap();
    terminal.backend().buffer().clone()
}

/// Where `Send Now`'s first letter is on row `y` of `buffer`.
fn label_at(buffer: &Buffer, y: u16) -> u16 {
    let row: String = (0..buffer.area.width)
        .map(|x| buffer[(x, y)].symbol())
        .collect();
    let at = row.find(SEND_LABEL).expect("Send Now drawn");
    u16::try_from(row[..at].chars().count()).unwrap()
}

/// The foreground of every cell of `Send Now` on row `y`, and of its
/// icon: the first cell of the button's icon column, before the gap.
fn colors(buffer: &Buffer, y: u16) -> (Vec<Color>, Color) {
    let x = label_at(buffer, y);
    let words = (x..x + 8).map(|x| buffer[(x, y)].fg).collect();
    (words, buffer[(x - 3, y)].fg)
}

/// A queue of one message, drawn once so its row is known.
fn one_message() -> App {
    let mut app = App::new();
    app.process_command(queue_of(&["message"]));
    let _ = drawn(&mut app);
    app
}

#[test]
fn send_nows_words_are_the_lists_primary_text_and_its_icon_the_buttons() {
    let theme = Theme::cyber();
    let primary = theme.colors.list_primary;
    let mut app = one_message();
    let entry = app.queue_areas().rows[0].row;
    // The pointer on the row's text first, then on Send Now itself.
    press(&mut app, MouseEventKind::Moved, (entry.x + 2, entry.y));
    for lit in [false, true] {
        if lit {
            let send = app.queue_areas().rows[0].send_now.expect("shown");
            press(&mut app, MouseEventKind::Moved, (send.x + 1, send.y));
        }
        let buffer = drawn(&mut app);
        let (words, icon) = colors(&buffer, entry.y);
        assert!(
            words.iter().all(|&fg| fg == primary),
            "lit {lit}: {words:?}"
        );
        let button = send_now().with_hover(lit).style(&theme);
        assert_eq!(Some(icon), button.fg, "lit {lit}: the icon is the button's");
    }
}

#[test]
fn send_nows_words_are_a_content_run_beside_the_buttons_marked_icon() {
    let mut app = App::new();
    app.set_host_icons(true);
    app.process_command(queue_of(&["message"]));
    let _ = drawn(&mut app);
    let entry = app.queue_areas().rows[0].row;
    press(&mut app, MouseEventKind::Moved, (entry.x + 2, entry.y));
    let buffer = drawn(&mut app);
    let x = label_at(&buffer, entry.y);
    let run = CellRun {
        y: entry.y,
        x,
        width: 8,
        kind: RunKind::Content,
    };
    assert!(
        app.content_runs().contains(&run),
        "{:?}",
        app.content_runs()
    );
    let mark = text_button_mark(&buffer[(x - 3, entry.y)]);
    assert!(mark.is_some(), "the icon keeps the button's mark");
    assert_eq!(text_button_mark(&buffer[(x, entry.y)]), None);
}

#[test]
fn on_the_selected_row_send_nows_words_are_on_selection() {
    let theme = Theme::cyber();
    let mut app = one_message();
    app.handle_key(KeyEvent::new(KeyCode::Up, KeyModifiers::SHIFT));
    let buffer = drawn(&mut app);
    let y = app.queue_areas().rows[0].row.y;
    let (words, _) = colors(&buffer, y);
    let selected = theme.colors.on_selection;
    assert!(words.iter().all(|&fg| fg == selected), "{words:?}");
}
