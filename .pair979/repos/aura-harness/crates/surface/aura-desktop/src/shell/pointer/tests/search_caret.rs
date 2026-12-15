//! The left panel's search row: while it is typed into, its caret is the
//! window's cursor, painted as the chat input's caret and blinking with
//! it, and the chat input shows none.

use super::support::{cell_point, click_on};
use super::*;
use crate::geom::{Point, Size};
use crate::paint::Cursor;
use crate::scene::{Fill, Quad};
use crate::shell::BLINK;

const NONE: ModifiersState = ModifiersState::empty();

/// Where the chat input painted its caret, if it has one.
fn chat_caret(stage: &Stage) -> Option<(Point, Size)> {
    stage.shell.painter.chat().input().caret_area()
}

/// The cell of the search row's caret, as the terminal UI drew it.
fn caret_cell(stage: &Stage) -> ratatui::layout::Position {
    let tui = &stage.shell.tabs.front().tui;
    tui.search_caret_cell().expect("keys go to the search")
}

/// The caret's bar painted on the search row in the last frame: a solid
/// bar in the foreground color across the middle of the row, at or left
/// of the caret's cell, as the text before it sets narrower than its
/// cells.
fn search_bar(stage: &Stage) -> Option<Quad> {
    let at = caret_cell(stage);
    let middle = cell_point(stage, at.x, at.y);
    let fg = crate::geom::rgba(stage.shell.palette.fg);
    let cell = stage.shell.metrics.cell;
    stage.shell.painter.scene().quads.iter().copied().find(|q| {
        #[allow(clippy::cast_precision_loss)]
        let (x, top, bottom) = (q.x as f32, q.y as f32, q.bottom() as f32);
        q.fill == Fill::Solid
            && q.color == fg
            && q.w == 2
            && top < middle.y
            && middle.y < bottom
            && x <= middle.x
            && x >= middle.x - cell.width * 3.0
    })
}

/// A seeded window with keys going to the left panel's search row.
fn searching() -> Stage {
    let mut stage = stage();
    stage.seed(false);
    stage.draw();
    assert!(chat_caret(&stage).is_some(), "the chat input's caret");
    click_on(&mut stage, "Search ");
    assert!(stage.shell.tabs.front().tui.typing_in_search());
    stage
}

#[test]
fn the_search_caret_is_the_chat_inputs_bar_and_the_only_caret() {
    let stage = searching();
    let at = caret_cell(&stage);
    assert_eq!(stage.shell.grid_cursor(), Some(Cursor::Caret(at)));
    assert_eq!(chat_caret(&stage), None, "the chat input shows none");
    let bar = search_bar(&stage).expect("the caret's bar");
    let cell = stage.shell.metrics.cell;
    assert_eq!(bar.w, 2, "as wide as the chat input's");
    #[allow(clippy::cast_precision_loss)]
    let height = bar.h as f32;
    assert!(
        (height - (cell.height - 4.0)).abs() <= 1.0,
        "as tall as the chat input's: {bar:?}"
    );
}

#[test]
fn the_search_caret_blinks_and_a_key_shows_it_again() {
    let mut stage = searching();
    let on = stage.pixels();
    assert_eq!(stage.shell.deadline(stage.now), stage.now + BLINK);

    stage.pass(BLINK - Duration::from_millis(1));
    assert!(!stage.shell.dirty());
    stage.pass(Duration::from_millis(1));
    assert!(stage.shell.dirty(), "half a blink on, the caret goes");
    let off = stage.pixels();
    assert!(on != off);
    assert_eq!(stage.shell.grid_cursor(), None);
    assert!(search_bar(&stage).is_none(), "{:?}", caret_cell(&stage));

    let before = caret_cell(&stage);
    stage.type_text("z");
    stage.draw();
    let tui = &stage.shell.tabs.front().tui;
    let typed = tui.search_caret_cell().expect("still searching");
    assert_eq!(typed.x, before.x + 1, "after what is typed");
    assert!(stage.shell.cursor_shown, "a key shows it solid");
    let bar = search_bar(&stage).expect("the caret's bar again");
    assert!(chat_caret(&stage).is_none(), "the key went to the search");
    assert!(bar.w == 2);
    // The blink starts over from the key.
    stage.pass(BLINK - Duration::from_millis(1));
    stage.draw();
    assert!(search_bar(&stage).is_some(), "solid for half a blink");
    stage.pass(Duration::from_millis(1));
    stage.draw();
    assert!(search_bar(&stage).is_none(), "then it blinks on");
}

#[test]
fn the_search_caret_stays_solid_without_the_keyboard() {
    let mut stage = searching();
    stage.pass(BLINK);
    stage.draw();
    assert!(search_bar(&stage).is_none(), "off half");
    stage.shell.focused(false, stage.now);
    stage.draw();
    assert!(search_bar(&stage).is_some(), "solid while unfocused");
    stage.pass(BLINK);
    assert!(!stage.shell.dirty(), "no blink to wake for");
}

#[test]
fn leaving_the_search_gives_the_caret_back_to_the_chat_input() {
    let mut stage = searching();
    assert!(search_bar(&stage).is_some());
    stage.key(NONE, Press::of(NamedKey::Escape));
    stage.draw();
    let tui = &stage.shell.tabs.front().tui;
    assert!(!tui.typing_in_search());
    assert_eq!(tui.search_caret_cell(), None);
    assert_eq!(stage.shell.grid_cursor(), None, "no grid cursor beside it");
    assert!(
        chat_caret(&stage).is_some(),
        "the chat input's caret is back"
    );
}
