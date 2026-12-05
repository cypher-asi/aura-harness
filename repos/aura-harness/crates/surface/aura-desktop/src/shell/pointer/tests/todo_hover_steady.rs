//! A hovered row of the drawers under the chat takes the hover fill and
//! nothing else: its text is painted where it was before the pointer
//! came, to the pixel.

use super::support::{cell_of, cell_point};
use super::todo_rows_open_agent::channel_with_todos;
use super::*;
use std::collections::{BTreeMap, HashMap};

/// A half-open span of pixels.
type Span = (usize, usize);

/// The pixels of the window's rows `ys` across `xs` that are inked: far
/// off the most common colour of their pixel row, the row's ground.
fn ink(pixels: &[u8], width: usize, (xs, ys): (Span, Span)) -> Vec<(usize, usize)> {
    let at = |x: usize, y: usize| {
        let i = (y * width + x) * 4;
        [pixels[i], pixels[i + 1], pixels[i + 2]]
    };
    let mut inked = Vec::new();
    for y in ys.0..ys.1 {
        let mut counts: HashMap<[u8; 3], usize> = HashMap::new();
        for x in xs.0..xs.1 {
            *counts.entry(at(x, y)).or_default() += 1;
        }
        let ground = counts
            .into_iter()
            .max_by_key(|(_, n)| *n)
            .map(|(colour, _)| colour)
            .unwrap_or_default();
        for x in xs.0..xs.1 {
            let off: u32 = at(x, y)
                .iter()
                .zip(ground)
                .map(|(a, b)| u32::from(a.abs_diff(b)))
                .sum();
            if off > 150 {
                inked.push((x, y));
            }
        }
    }
    inked
}

/// Where the ink of each pixel row is: its leftmost and rightmost
/// inked pixel, by row.
fn profile(ink: &[(usize, usize)]) -> BTreeMap<usize, Span> {
    let mut rows: BTreeMap<usize, Span> = BTreeMap::new();
    for &(x, y) in ink {
        let row = rows.entry(y).or_insert((x, x));
        row.0 = row.0.min(x);
        row.1 = row.1.max(x);
    }
    rows
}

/// The pixels the `rows` grid rows from where `needle` starts are
/// painted in: from its icon column to a column past the `len` after it, from
/// halfway to the row above to halfway to the row under the last.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn text_span(stage: &Stage, needle: &str, (rows, len): (u16, u16)) -> (Span, Span) {
    let text = cell_of(stage, needle).expect("the text is drawn");
    let left = cell_point(stage, text.x - 3, text.y).x as usize;
    let right = cell_point(stage, text.x + len + 1, text.y).x as usize;
    let centre = |row: u16| cell_point(stage, text.x, row).y;
    let top = (centre(text.y - 1) + centre(text.y)) / 2.0;
    let last = text.y + rows - 1;
    let bottom = (centre(last) + centre(last + 1)) / 2.0;
    ((left, right), (top as usize, bottom as usize))
}

/// A pixel row whose ink moved: where it was, and where it is now.
type Moved = (usize, Span, Option<Span>);

/// Paint `needle`'s `rows` with the pointer at `off`, then at `on`
/// (in cells from where `needle` starts), and assert its text is
/// painted in the same place both times: each pixel row's ink starts
/// and ends where it did. The fill may change the ink's contrast, so a
/// faint end may lose a pixel.
fn assert_steady(stage: &mut Stage, needle: &str, rows: u16, (off, on): ((i32, i32), (i32, i32))) {
    let len = u16::try_from(needle.chars().count()).expect("short");
    assert_steady_in(stage, needle, (rows, len), (off, on));
}

/// [`assert_steady`] over `len` columns from where `needle` starts.
fn assert_steady_in(
    stage: &mut Stage,
    needle: &str,
    (rows, len): (u16, u16),
    (off, on): ((i32, i32), (i32, i32)),
) {
    let span = text_span(stage, needle, (rows, len));
    let width = stage.shell.frame(stage.now).width as usize;
    let text = cell_of(stage, needle).expect("drawn");
    let point = |stage: &Stage, (dx, dy): (i32, i32)| {
        let col = u16::try_from(i32::from(text.x) + dx).expect("on screen");
        let row = u16::try_from(i32::from(text.y) + dy).expect("on screen");
        cell_point(stage, col, row)
    };
    stage.shell.pointer_moved(point(stage, off));
    stage.draw();
    let before = stage.pixels();
    let still = profile(&ink(&before, width, span));
    stage.shell.pointer_moved(point(stage, on));
    stage.draw();
    let after = stage.pixels();
    let lit = profile(&ink(&after, width, span));
    assert!(!still.is_empty(), "{needle}: its text is inked");
    assert_ne!(before, after, "{needle}: the pointer lights it");
    let shifted: Vec<Moved> = still
        .iter()
        .filter_map(|(&y, &was)| {
            let now = lit.get(&y).copied();
            let moved =
                now.is_none_or(|now| now.0.abs_diff(was.0) > 1 || now.1.abs_diff(was.1) > 2);
            moved.then_some((y, was, now))
        })
        .collect();
    let new: Vec<&usize> = lit.keys().filter(|y| !still.contains_key(y)).collect();
    assert!(
        shifted.len() <= 1 && new.len() <= 1,
        "{needle}: hovering moved its text: {shifted:?}, new rows {new:?}\nbefore {still:?}\nafter  {lit:?}"
    );
}

#[test]
fn hovering_a_todo_item_moves_none_of_its_text() {
    let mut stage = channel_with_todos();
    // From the item under it, which lights nothing, onto each of its rows.
    let below = (0, 2);
    assert_steady(&mut stage, "Chore 0 ", 2, (below, (2, 0)));
    assert_steady(&mut stage, "Chore 0 ", 2, (below, (1, 1)));
}

/// A chat with a to-do under way, one waiting and one done, so
/// "Finished to-dos" shows under them, and two queued messages.
fn drawers() -> Stage {
    use aura_ui::events::{QueuedItemView, TodoProof, TodoState, TodoView};
    let todo = |content: &str, state: TodoState| TodoView {
        content: content.into(),
        state,
        assignee: None,
        task: None,
        ready: false,
        proof: (state == TodoState::Completed).then(|| TodoProof::Reported {
            pushed: Some(Vec::new()),
        }),
    };
    let queued = |id: u64, text: &str| QueuedItemView {
        id,
        text: text.into(),
        editable: true,
        urgent: false,
    };
    let mut stage = stage();
    stage.seed(false);
    stage.shell.commands([
        UiCommand::SetTodos(vec![
            todo("Write the lexer", TodoState::InProgress),
            todo("Run the tests", TodoState::Pending),
            todo("Read the spec", TodoState::Completed),
        ]),
        UiCommand::SetQueue(vec![
            queued(1, "first message"),
            queued(2, "second message"),
        ]),
    ]);
    stage.draw();
    stage
}

#[test]
fn hovering_a_drawers_heading_or_fold_row_moves_none_of_its_text() {
    let mut stage = drawers();
    // From an item that lights nothing onto the heading's row.
    assert_steady(&mut stage, "TO-DO", 1, ((0, 1), (1, 0)));
    assert_steady(&mut stage, "Finished to-dos", 1, ((0, -2), (2, 0)));
    assert_steady(&mut stage, "QUEUE", 1, ((0, -2), (1, 0)));
}

#[test]
fn hovering_a_queued_message_moves_none_of_its_text() {
    let mut stage = drawers();
    assert_steady(&mut stage, "first message", 2, ((0, -1), (2, 0)));
    assert_steady(&mut stage, "second message", 2, ((0, -2), (1, 1)));
}

#[test]
fn hovering_a_wrapped_todo_item_moves_none_of_its_text() {
    use aura_ui::events::{TodoState, TodoView};
    let mut stage = channel_with_todos();
    let long = "Chore 0 wraps onto a second row because its words run on well past \
                the width the drawer gives a line of text, then on again a bit";
    let todos = (0..3)
        .map(|i| TodoView {
            content: if i == 0 {
                long.into()
            } else {
                format!("Chore {i} ")
            },
            state: if i == 0 {
                TodoState::InProgress
            } else {
                TodoState::Pending
            },
            assignee: (i == 0).then(|| "RE37".to_string()),
            task: None,
            ready: false,
            proof: None,
        })
        .collect();
    stage.shell.commands([UiCommand::SetTodos(todos)]);
    stage.draw();
    let first = cell_of(&stage, "Chore 0 wraps").expect("drawn");
    let next = cell_of(&stage, "Chore 1 ").expect("drawn");
    let rows = next.y - first.y;
    assert!(rows >= 3, "it wraps: {rows} rows");
    let below = (0, i32::from(rows));
    for row in 0..i32::from(rows) {
        assert_steady_in(&mut stage, "Chore 0 wraps", (rows, 60), (below, (4, row)));
    }
}
