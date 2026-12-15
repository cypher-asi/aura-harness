//! Selecting the left panel's search text with the pointer where the
//! window sets it narrower than its cells: a press goes to the character
//! painted under the pointer, not the grid cell's.

use super::support::click_on;
use super::*;
use crate::scene::{Fill, Quad};

const NONE: ModifiersState = ModifiersState::empty();

/// The search's caret bar painted in the last frame: a solid bar two
/// pixels wide in the foreground colour on the caret's row.
fn caret_bar(stage: &Stage) -> Quad {
    let tui = &stage.shell.tabs.front().tui;
    let at = tui.search_caret_cell().expect("keys go to the search");
    let middle = super::support::cell_point(stage, at.x, at.y);
    let middle = Point::new(middle.x, middle.y);
    let fg = crate::geom::rgba(stage.shell.palette.fg);
    (stage.shell.painter.scene().quads.iter().copied())
        .find(|q| {
            #[allow(clippy::cast_precision_loss)]
            let (top, bottom) = (q.y as f32, q.bottom() as f32);
            q.fill == Fill::Solid
                && q.color == fg
                && q.w == 2
                && top < middle.y
                && middle.y < bottom
        })
        .expect("the caret's bar")
}

/// Where the caret is painted with it before byte `byte` of the query,
/// moved there with the keys: its x and the row's middle.
#[allow(clippy::cast_precision_loss)]
fn painted_caret(stage: &mut Stage, byte: usize) -> Point {
    stage.key(NONE, Press::of(NamedKey::Home));
    for _ in 0..byte {
        stage.key(NONE, Press::of(NamedKey::ArrowRight));
    }
    stage.draw();
    let bar = caret_bar(stage);
    Point::new(bar.x as f32 + 1.0, bar.y as f32 + bar.h as f32 / 2.0)
}

fn searching(query: &str) -> Stage {
    let mut stage = stage();
    stage.seed(false);
    stage.draw();
    click_on(&mut stage, "Search ");
    stage.type_text(query);
    stage.draw();
    stage
}

fn typed(stage: &Stage) -> (String, usize, Option<std::ops::Range<usize>>) {
    stage
        .shell
        .tabs
        .front()
        .tui
        .typed_search()
        .expect("searching")
}

#[test]
fn a_press_goes_to_the_character_painted_under_the_pointer() {
    let mut stage = searching("illustrious");
    let before_s = painted_caret(&mut stage, 5);
    stage.key(NONE, Press::of(NamedKey::End));
    stage.draw();
    stage.shell.pointer_moved(before_s);
    stage.shell.button(MouseButton::Left, true, stage.now);
    stage.shell.button(MouseButton::Left, false, stage.now);
    assert_eq!(typed(&stage).1, 5, "the caret where it is painted");
}

#[test]
fn a_drag_between_painted_characters_selects_exactly_them() {
    let mut stage = searching("hello world");
    let (from, to) = (painted_caret(&mut stage, 6), painted_caret(&mut stage, 11));
    stage.shell.pointer_moved(from);
    stage.shell.button(MouseButton::Left, true, stage.now);
    stage.shell.pointer_moved(to);
    stage.shell.button(MouseButton::Left, false, stage.now);
    assert_eq!(typed(&stage).2, Some(6..11));
    stage.type_text("there");
    assert_eq!(typed(&stage).0, "hello there");
}

#[test]
fn a_double_click_on_the_search_takes_a_word() {
    let mut stage = searching("hello world");
    let inside = painted_caret(&mut stage, 8);
    for _ in 0..2 {
        stage.shell.pointer_moved(inside);
        stage.shell.button(MouseButton::Left, true, stage.now);
        stage.shell.button(MouseButton::Left, false, stage.now);
    }
    assert_eq!(typed(&stage).2, Some(6..11));
}
