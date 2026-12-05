//! The native chat's top and bottom edges, on the real painter: the
//! conversation runs from the line under the chat's bar down to the
//! line on the input or the to-do drawer, stopping on each stroke, and
//! across the blank border rows of a theme without borders. The chat's
//! gap at the top is part of what scrolls: scrolled to the top a gap
//! heads it, and scrolled down the conversation runs right up to the top
//! edge and is cut there. The gap at the bottom is a margin kept blank
//! wherever the chat is scrolled: the end sits on it, and scrolled up
//! the conversation is cut over it.

use super::native_chat::native;
use super::support::{cell_of, cell_point};
use super::*;
use aura_ui::events::{MessageData, MessageRole, TodoState, TodoView};
use aura_ui_terminal::view::chat::HostedChat;
use ratatui::layout::Rect;

/// Within this many pixels counts as on the edge: tops are rounded to
/// whole pixels when painted.
const ON: f32 = 0.5;

pub(super) fn view(stage: &Stage) -> &HostedChat {
    let tui = &stage.shell.tabs.front().tui;
    tui.chat_view().expect("handed over")
}

pub(super) fn body(stage: &Stage) -> Rect {
    view(stage).body
}

/// [`native`]'s chat with 40 notes under it, at its end; with three
/// to-dos in the drawer under the chat when `todos`.
pub(super) fn with_notes(todos: bool) -> Stage {
    let mut stage = native();
    let notes = (0..40).map(|i| {
        UiCommand::ShowMessage(MessageData::new(
            MessageRole::Assistant,
            format!("note {i:02}"),
        ))
    });
    stage.shell.commands(notes);
    if todos {
        let todos = (0..3).map(|i| TodoView {
            content: format!("Item {i} "),
            state: TodoState::Pending,
            assignee: None,
            task: None,
            ready: false,
            proof: None,
        });
        stage.shell.commands([UiCommand::SetTodos(todos.collect())]);
    }
    stage.draw();
    stage.draw();
    stage
}

/// The middle of grid row `row` under the body's second column, in the
/// window.
fn middle(stage: &Stage, row: u16) -> Point {
    cell_point(stage, body(stage).x + 1, row)
}

/// A light stroke's width, the panels' borders'.
fn stroke(stage: &Stage) -> f32 {
    crate::shapes::light_stroke(stage.shell.metrics.cell.width)
}

/// The chat's top and bottom as painted.
fn edges(stage: &Stage) -> (f32, f32) {
    stage.shell.painter.chat().body()
}

/// The symbol of the grid's cell at `(col, row)`.
fn symbol(stage: &Stage, col: u16, row: u16) -> String {
    stage.shell.shown_row(row)[usize::from(col)]
        .symbol()
        .to_string()
}

/// Whether the window's pixel at `at` is drawn on, not the background.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn inked(stage: &mut Stage, at: Point) -> bool {
    let pixels = stage.pixels();
    let scene = stage.shell.frame(stage.now);
    let width = scene.width as usize;
    let background = scene.background;
    let index = (at.y as usize * width + at.x as usize) * 4;
    pixels
        .get(index..index + 3)
        .is_some_and(|pixel| pixel != &background[..3])
}

/// The chat's edges stop on the strokes of the border rows above and
/// below the body: within a stroke under the top line's middle, and
/// within a stroke over the bottom line's middle, with the stroke itself
/// drawn on the pixel past each edge.
fn assert_on_the_lines(stage: &mut Stage) {
    let body = body(stage);
    let (top, bottom) = edges(stage);
    let (above, below) = (middle(stage, body.y - 1), middle(stage, body.bottom()));
    let width = stroke(stage) + ON;
    assert!(
        top > above.y - ON && top < above.y + width,
        "the top at {top}, the line through {}",
        above.y
    );
    assert!(
        bottom < below.y + ON && bottom > below.y - width,
        "the bottom at {bottom}, the line through {}",
        below.y
    );
    assert!(inked(stage, Point::new(above.x, top - 1.0)), "the top line");
    assert!(inked(stage, Point::new(below.x, bottom)), "the bottom line");
}

#[test]
fn the_chat_runs_from_the_line_under_its_bar_to_the_line_on_the_input() {
    let mut stage = with_notes(false);
    let body = body(&stage);
    for row in [body.y - 1, body.bottom()] {
        let line = symbol(&stage, body.x, row);
        assert!(["─", "├", "┤"].contains(&line.as_str()), "{line:?}");
    }
    assert_on_the_lines(&mut stage);
}

#[test]
fn the_chat_runs_down_to_the_to_do_drawers_rule() {
    let mut stage = with_notes(true);
    assert!(cell_of(&stage, "Item 0").is_some(), "the drawer shows");
    let drawer = cell_of(&stage, "Item 0").expect("drawer").y;
    assert!(drawer > body(&stage).bottom(), "the drawer under the chat");
    assert_on_the_lines(&mut stage);
}

/// Whether any pixel of the text column on the window's row `y` is drawn
/// on.
#[allow(clippy::cast_precision_loss)]
fn row_inked(stage: &mut Stage, y: f32) -> bool {
    let text = view(stage).text;
    let (left, right) = (
        cell_point(stage, text.x, text.y).x,
        cell_point(stage, text.right() - 1, text.y).x,
    );
    let mut x = left;
    while x <= right {
        if inked(stage, Point::new(x, y)) {
            return true;
        }
        x += 2.0;
    }
    false
}

#[test]
fn a_gap_heads_the_chat_at_its_top_and_ends_it_at_its_end() {
    let mut stage = with_notes(true);
    let gap = stage.shell.metrics.cell.height;
    assert!(view(&stage).following, "at the end");
    assert!(view(&stage).tail.is_empty(), "no working line");
    let (top, bottom) = edges(&stage);
    let last = view(&stage).doc.blocks.last().expect("a block").id;
    let end = stage.shell.painter.chat().bottom_of(last).expect("shown");
    assert!(
        (end + gap - bottom).abs() < ON,
        "the end at {end}, not a gap over {bottom}"
    );
    for y in [end + 2.0, bottom - 2.0] {
        assert!(!row_inked(&mut stage, y), "blank under the end at {y}");
    }

    stage.shell.tabs.front_mut().tui.scroll_up(10_000);
    stage.draw();
    stage.draw();
    let first = view(&stage).doc.blocks[0].id;
    let start = stage.shell.painter.chat().top_of(first).expect("shown");
    assert!(
        (start - top - gap).abs() < ON,
        "the start at {start}, not a gap under {top}"
    );
    for y in [top + 1.0, start - 2.0] {
        assert!(!row_inked(&mut stage, y), "blank over the start at {y}");
    }
    assert_on_the_lines(&mut stage);
}

/// Assert nothing of the chat is painted in the gap over its bottom edge,
/// the margin kept wherever it is scrolled, and that it may paint right
/// over the margin: along the text column's first twenty cells, clear of
/// the `lines below` label at the line's right end.
fn assert_margin(stage: &mut Stage, case: &str) {
    let (_, bottom) = edges(stage);
    let gap = stage.shell.metrics.cell.height;
    let text = view(stage).text;
    for col in (text.x..text.x + 20).step_by(4) {
        let x = cell_point(stage, col, text.y).x;
        let chat = stage.shell.painter.chat();
        let over = Point::new(x, bottom - gap - 2.0);
        assert!(chat.covers(over), "{case}: the chat reaches the margin");
        for y in [bottom - gap + 1.0, bottom - gap / 2.0, bottom - 1.0] {
            let chat = stage.shell.painter.chat();
            assert!(!chat.covers(Point::new(x, y)), "{case}: open at {y}");
            assert!(!inked(stage, Point::new(x, y)), "{case}: inked at {y}");
        }
    }
}

#[test]
fn the_bottom_margin_stays_blank_at_the_end_partway_and_at_the_top() {
    let mut stage = with_notes(true);
    assert!(view(&stage).following, "at the end");
    assert_margin(&mut stage, "at the end");
    stage.shell.tabs.front_mut().tui.scroll_up(12);
    stage.draw();
    stage.draw();
    assert!(!view(&stage).following, "scrolled partway");
    assert_margin(&mut stage, "partway");
    stage.shell.tabs.front_mut().tui.scroll_up(10_000);
    stage.draw();
    stage.draw();
    assert_margin(&mut stage, "at the top");
    assert_on_the_lines(&mut stage);
}

#[test]
fn scrolled_partway_the_chat_runs_up_to_the_header_and_down_to_its_margin() {
    let mut stage = with_notes(true);
    // A reply far taller than the chat, its code drawn on a fill.
    let code: Vec<String> = (0..120).map(|i| format!("line {i:03}")).collect();
    let text = format!("```\n{}\n```", code.join("\n"));
    let reply = MessageData::new(MessageRole::Assistant, text);
    stage.shell.commands([UiCommand::ShowMessage(reply)]);
    stage.draw();
    stage.shell.tabs.front_mut().tui.scroll_up(40);
    stage.draw();
    stage.draw();
    assert!(!view(&stage).following, "scrolled partway");
    let (top, bottom) = edges(&stage);
    let last = view(&stage).doc.blocks.last().expect("the reply").id;
    let chat = stage.shell.painter.chat();
    let (from, to) = (chat.top_of(last), chat.bottom_of(last));
    assert!(from.is_some_and(|y| y < top), "over the top: {from:?}");
    assert!(to.is_some_and(|y| y > bottom), "under the bottom: {to:?}");
    // Drawn right up to the top edge, the gap scrolled away past it, and
    // down to the margin over the bottom, the fill cut there.
    assert!(row_inked(&mut stage, top + 1.0), "drawn under the header");
    let gap = stage.shell.metrics.cell.height;
    assert!(
        row_inked(&mut stage, bottom - gap - 1.0),
        "down to the margin"
    );
    assert_margin(&mut stage, "code");
    assert_on_the_lines(&mut stage);
}

#[test]
fn scrolled_up_the_chat_keeps_off_the_bottom_line_and_its_label() {
    let mut stage = with_notes(false);
    stage.shell.tabs.front_mut().tui.scroll_up(12);
    stage.draw();
    stage.draw();
    let body = body(&stage);
    let label = cell_of(&stage, "lines below").expect("the label shows");
    assert_eq!(label.y, body.bottom(), "on the bottom line");
    let cell = stage.shell.metrics.cell.height;
    // A pixel under the body's last cell, above the stroke.
    let under = middle(&stage, body.bottom()).y - cell / 2.0 + 1.0;
    let chat = stage.shell.painter.chat();
    let ruled = Point::new(middle(&stage, body.bottom()).x, under);
    assert!(!chat.covers(ruled), "the margin over the rule's row");
    let on_label = Point::new(cell_point(&stage, label.x, label.y).x, under);
    assert!(!chat.covers(on_label), "the label stays clear");
}

#[test]
fn without_borders_the_chat_takes_the_blank_border_rows() {
    let mut stage = with_notes(false);
    stage.shell.tabs.front_mut().tui.set_panel_borders(false);
    stage.shell.follow_appearance();
    stage.draw();
    stage.draw();
    let body = body(&stage);
    for row in [body.y - 1, body.bottom()] {
        assert_eq!(symbol(&stage, body.x, row).trim(), "", "row {row} blank");
    }
    let half = stage.shell.metrics.cell.height / 2.0;
    let (top, bottom) = edges(&stage);
    let above = middle(&stage, body.y - 1).y - half;
    let below = middle(&stage, body.bottom()).y + half;
    assert!((top - above).abs() < ON, "the top at {top}, not {above}");
    assert!(
        (bottom - below).abs() < ON,
        "the bottom at {bottom}, not {below}"
    );
}
