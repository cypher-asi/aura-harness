//! The text-select cursor, the I-beam: over the chat's text, the input's
//! and a panel's, for the whole of a drag that selects, whatever it
//! crosses, and back to what is under the pointer once let go. A link
//! inside text keeps the hand.

use super::native_chat::{native, spot};
use super::support::cell_point;
use super::*;
use crate::chat::hits::ChatHit;

/// The reply's link, and a point on the words round it in its block.
fn link_and_its_text(stage: &Stage) -> (Point, Point) {
    let link = spot(stage, |hit| matches!(hit, ChatHit::Link { .. }));
    let Some(ChatHit::Link { block, .. }) = stage.shell.painter.chat().hit(link) else {
        panic!("a link under {link:?}");
    };
    let text = spot(
        stage,
        |hit| matches!(*hit, ChatHit::Text { block: b, .. } if b == block),
    );
    (link, text)
}

/// A point on a panel's text the terminal UI selects, off the chat the
/// window draws, where the pointer shows it: searched from the right.
fn panel_text(stage: &mut Stage) -> Point {
    let bar = tab_bar::height(&stage.shell.metrics);
    let cells: Vec<_> = (0..stage.shell.rows)
        .flat_map(|row| (0..stage.shell.cols).rev().map(move |col| (col, row)))
        .collect();
    for (col, row) in cells {
        let at = cell_point(stage, col, row);
        let in_grid = Point::new(at.x, at.y - bar);
        let cell = stage.shell.cell_at(in_grid);
        let tui = &stage.shell.tabs.front().tui;
        if stage.shell.over_chat(in_grid) || !tui.over_selectable_text(cell.x, cell.y) {
            continue;
        }
        stage.shell.pointer_moved(at);
        if stage.shell.cursor_icon() == CursorIcon::Text {
            return at;
        }
    }
    panic!("no panel text");
}

/// A point in the grid where, with no button down, the pointer is the
/// arrow.
fn plain(stage: &mut Stage) -> Point {
    let bar = tab_bar::height(&stage.shell.metrics);
    let cells: Vec<_> = (0..stage.shell.rows)
        .flat_map(|row| (0..stage.shell.cols).map(move |col| (col, row)))
        .collect();
    for (col, row) in cells {
        let at = cell_point(stage, col, row);
        stage.shell.pointer_moved(at);
        if at.y > bar && stage.shell.cursor_icon() == CursorIcon::Default {
            return at;
        }
    }
    panic!("the arrow nowhere");
}

fn press(stage: &mut Stage, pressed: bool) {
    stage.shell.button(MouseButton::Left, pressed, stage.now);
}

#[test]
fn text_is_an_i_beam_and_a_link_inside_it_a_hand() {
    let mut stage = native();
    let (link, text) = link_and_its_text(&stage);
    stage.shell.pointer_moved(text);
    assert_eq!(
        stage.shell.cursor_icon(),
        CursorIcon::Text,
        "the reply's words"
    );
    stage.shell.pointer_moved(link);
    assert_eq!(stage.shell.cursor_icon(), CursorIcon::Pointer, "its link");
    let panel = panel_text(&mut stage);
    stage.shell.pointer_moved(panel);
    assert_eq!(
        stage.shell.cursor_icon(),
        CursorIcon::Text,
        "a panel's text"
    );
}

#[test]
fn a_drag_from_text_stays_an_i_beam_wherever_it_goes() {
    let mut stage = native();
    let (link, text) = link_and_its_text(&stage);
    let panel = panel_text(&mut stage);
    stage.shell.pointer_moved(text);
    press(&mut stage, true);
    let bar = Point::new(text.x, 2.0);
    for (at, over) in [(link, "the link"), (bar, "the tab bar"), (panel, "a panel")] {
        stage.shell.pointer_moved(at);
        assert_eq!(stage.shell.cursor_icon(), CursorIcon::Text, "over {over}");
    }
    stage.shell.pointer_moved(link);
    press(&mut stage, false);
    assert_eq!(
        stage.shell.cursor_icon(),
        CursorIcon::Pointer,
        "let go on the link: a hand, with no move"
    );
}

#[test]
fn a_drag_let_go_off_text_is_the_arrow() {
    let mut stage = native();
    let (_, text) = link_and_its_text(&stage);
    let off = plain(&mut stage);
    stage.shell.pointer_moved(text);
    press(&mut stage, true);
    stage.shell.pointer_moved(off);
    assert_eq!(
        stage.shell.cursor_icon(),
        CursorIcon::Text,
        "still selecting"
    );
    press(&mut stage, false);
    assert_eq!(stage.shell.cursor_icon(), CursorIcon::Default);
}

#[test]
fn a_drag_in_a_panel_stays_an_i_beam_off_it() {
    let mut stage = native();
    let (link, _) = link_and_its_text(&stage);
    let panel = panel_text(&mut stage);
    stage.shell.pointer_moved(panel);
    press(&mut stage, true);
    let bar = Point::new(panel.x, 2.0);
    for (at, over) in [(link, "the chat's link"), (bar, "the tab bar")] {
        stage.shell.pointer_moved(at);
        assert_eq!(stage.shell.cursor_icon(), CursorIcon::Text, "over {over}");
    }
    stage.shell.pointer_moved(link);
    press(&mut stage, false);
    assert_eq!(
        stage.shell.cursor_icon(),
        CursorIcon::Pointer,
        "let go on the link"
    );
}

#[test]
fn the_input_text_is_an_i_beam_while_pressed_and_dragged_off_it() {
    let mut stage = native();
    stage.type_text("hello there");
    stage.draw();
    let (link, _) = link_and_its_text(&stage);
    let input = stage.shell.painter.chat().input();
    let [x0, y0, x1, y1] = input.row(0).expect("a row painted");
    let typed = Point::new(x0 + (x1 - x0) / 8.0, (y0 + y1) / 2.0);
    assert!(input.char_at(typed).is_some(), "on the typed text");
    stage.shell.pointer_moved(typed);
    assert_eq!(stage.shell.cursor_icon(), CursorIcon::Text);
    press(&mut stage, true);
    stage.shell.pointer_moved(link);
    assert_eq!(
        stage.shell.cursor_icon(),
        CursorIcon::Text,
        "dragged off it"
    );
    press(&mut stage, false);
    assert_eq!(
        stage.shell.cursor_icon(),
        CursorIcon::Pointer,
        "let go on the link"
    );
}
