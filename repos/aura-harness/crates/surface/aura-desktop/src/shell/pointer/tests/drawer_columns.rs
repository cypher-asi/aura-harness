//! The drawers under the chat, painted: each item's status dot is
//! centred where the fold chevrons are (the header's and "Finished
//! to-dos"'s), open or maximized, in the to-do drawer and in the queue
//! panel; and a hovered item's fill runs from one border line to the
//! other, with no strip of the background left beside either.

use super::fold_motion::header_button;
use super::support::{cell_of, cell_point, click_at};
use super::todo_rows_open_agent::channel_with_todos;
use super::*;
use aura_ui::events::{QueuedItemView, TodoProof, TodoState, TodoView};
use aura_ui_terminal::Icon;
use ratatui::layout::Position;

/// Pixels the centres may differ by: an icon and a glyph land on whole
/// pixels each.
const SLACK: f32 = 1.0;

/// The window's pixels as painted, a row `width` pixels long, and the
/// screen's background.
pub(super) struct Shot {
    pixels: Vec<u8>,
    width: usize,
    pub(super) background: [u8; 4],
}

impl Shot {
    pub(super) fn of(stage: &mut Stage) -> Self {
        let pixels = stage.pixels();
        let scene = stage.shell.frame(stage.now);
        Self {
            pixels,
            width: scene.width as usize,
            background: scene.background,
        }
    }

    /// The colour of the window's pixel `(x, y)`.
    pub(super) fn at(&self, x: usize, y: usize) -> [u8; 3] {
        let index = (y * self.width + x) * 4;
        let mut pixel = [0; 3];
        pixel.copy_from_slice(&self.pixels[index..index + 3]);
        pixel
    }

    /// Whether `(x, y)` is drawn well off the background.
    fn inked(&self, x: usize, y: usize) -> bool {
        let pixel = self.at(x, y);
        let off: u32 = pixel
            .iter()
            .zip(&self.background)
            .map(|(a, b)| u32::from(a.abs_diff(*b)))
            .sum();
        off > 120
    }
}

/// The middle of what grid row `row` inks across its two-cell icon
/// column starting at `column`, in window pixels: within a few pixels of
/// the row's painted middle, where a chevron's and a dot's strokes are.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss
)]
pub(super) fn icon_centre(stage: &Stage, shot: &Shot, (column, row): (u16, u16)) -> f32 {
    let cell = stage.shell.metrics.cell.width;
    let middle = cell_point(stage, column, row);
    let left = (middle.x - cell / 2.0).round() as usize;
    let right = (middle.x + 1.5 * cell).round() as usize;
    let top = (middle.y - 5.0) as usize;
    let xs: Vec<usize> = (top..top + 11)
        .flat_map(|y| (left..right).filter(move |&x| shot.inked(x, y)))
        .collect();
    let (Some(&first), Some(&last)) = (xs.iter().min(), xs.iter().max()) else {
        panic!("row {row} inks nothing in its icon column");
    };
    (first + last + 1) as f32 / 2.0
}

/// The column of the icon column on the row where `label` starts: three
/// before its text, ` ◐  text`.
pub(super) fn icon_cell(stage: &Stage, label: &str) -> Position {
    let at = cell_of(stage, label).unwrap_or_else(|| panic!("{label} is drawn"));
    Position::new(at.x - 3, at.y)
}

/// Every row's icon centre agrees with the first's, the chevron's.
fn assert_one_column(stage: &mut Stage, labels: &[&str], what: &str) {
    let shot = Shot::of(stage);
    let cells: Vec<Position> = labels.iter().map(|label| icon_cell(stage, label)).collect();
    let chevron = icon_centre(stage, &shot, (cells[0].x, cells[0].y));
    for (label, cell) in labels.iter().zip(&cells).skip(1) {
        assert_eq!(cell.x, cells[0].x, "{what}: {label}'s icon cell");
        let centre = icon_centre(stage, &shot, (cell.x, cell.y));
        assert!(
            (centre - chevron).abs() <= SLACK,
            "{what}: {label}'s dot at {centre}, the chevron at {chevron}"
        );
    }
}

/// A chat with a to-do under way, two waiting and one done, so
/// "Finished to-dos" shows under them.
fn todos() -> Stage {
    let todo = |content: &str, state: TodoState| TodoView {
        id: None,
        content: content.into(),
        state,
        assignee: None,
        task: None,
        blocked_by: None,
        ready: false,
        proof: (state == TodoState::Completed).then(|| TodoProof::Reported {
            pushed: Some(Vec::new()),
        }),
    };
    let mut stage = stage();
    stage.seed(false);
    stage.shell.commands([UiCommand::SetTodos(vec![
        todo("Write the lexer", TodoState::InProgress),
        todo("Run the tests", TodoState::Pending),
        todo("Ship the parser", TodoState::Pending),
        todo("Read the spec", TodoState::Completed),
    ])]);
    stage.draw();
    stage
}

const TODO_ROWS: [&str; 5] = [
    "TO-DO",
    "Write the lexer",
    "Run the tests",
    "Ship the parser",
    "Finished to-dos",
];

#[test]
fn the_todo_dots_are_centred_under_the_chevrons_open_and_maximized() {
    let mut stage = todos();
    let header = icon_cell(&stage, "TO-DO");
    let chevron = &stage.shell.shown_row(header.y)[usize::from(header.x)];
    assert_eq!(chevron.symbol(), Icon::FoldOpen.hosted(), "a drawn icon");
    assert_one_column(&mut stage, &TODO_ROWS, "open");

    let maximize = header_button(&stage, "TO-DO", 1);
    click_at(&mut stage, maximize);
    stage.pass(Duration::from_secs(2));
    stage.draw();
    assert_one_column(&mut stage, &TODO_ROWS, "maximized");
}

#[test]
fn the_queue_panels_dots_are_centred_under_its_chevron() {
    let queue = ["first message", "second message"]
        .iter()
        .zip(1..)
        .map(|(text, id)| QueuedItemView {
            id,
            text: (*text).to_string(),
            editable: true,
            urgent: false,
        })
        .collect();
    let mut stage = stage();
    stage.seed(false);
    stage.shell.commands([UiCommand::SetQueue(queue)]);
    stage.draw();
    assert_one_column(
        &mut stage,
        &["QUEUE", "first message", "second message"],
        "queue",
    );
}

/// The columns of the borders on either side of `cell`'s row.
pub(super) fn borders_beside(stage: &Stage, cell: Position) -> (u16, u16) {
    let row = stage.shell.shown_row(cell.y);
    let is_line = |x: &usize| row[*x].symbol() == "│";
    let left = (0..usize::from(cell.x)).rev().find(is_line).expect("left");
    let right = (usize::from(cell.x)..row.len())
        .find(is_line)
        .expect("right");
    (u16::try_from(left).unwrap(), u16::try_from(right).unwrap())
}

#[test]
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn a_hovered_todos_fill_reaches_both_border_lines() {
    // Only an item whose member can be opened lights under the pointer.
    let mut stage = channel_with_todos();
    let text = cell_of(&stage, "Chore 0 ").expect("drawn");
    stage
        .shell
        .pointer_moved(cell_point(&stage, text.x, text.y));
    stage.draw();
    let shot = Shot::of(&mut stage);
    let (left, right) = borders_beside(&stage, text);
    let y = cell_point(&stage, text.x, text.y).y as usize;
    let x_of = |col: u16| cell_point(&stage, col, text.y).x as usize;
    // The blank inset cell just inside each border shows the hover fill.
    let hover = shot.at(x_of(left + 1), y);
    assert_ne!(hover, shot.background[..3], "the item is lit");
    assert_eq!(shot.at(x_of(right - 1), y), hover, "lit to the right");
    // From each border's line to that cell, nothing but the line and
    // the fill: no strip of the background.
    for (from, to, side) in [
        (x_of(left), x_of(left + 1), "left"),
        (x_of(right - 1), x_of(right), "right"),
    ] {
        let gap: Vec<usize> = (from..=to)
            .filter(|&x| shot.at(x, y) == shot.background[..3])
            .collect();
        assert!(gap.is_empty(), "the {side} edge leaves {gap:?} unlit");
    }
}
