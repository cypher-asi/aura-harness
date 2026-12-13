//! "Finished to-dos" in the to-do drawer folds shut the way it opens: the
//! drawer's top border slides back down over the one fold motion, the
//! finished rows close out between their neighbours, and the chevron
//! turns back, all on the stage's made-up clock. Closing mirrors opening
//! frame by frame and ends where the drawer was before it opened.

use super::chat_folds::{chevron_before, face, rest, turned};
use super::drawer_push::border;
use super::fold_motion::{fold_at, fold_progress, label_cell, pane_area};
use super::native_edges::{view, with_notes};
use super::support::cell_point;
use super::*;
use aura_ui::design::FOLD;
use aura_ui::events::{TodoProof, TodoState, TodoView};

/// The history row's label.
const HISTORY: &str = "Finished to-dos";

/// How far past the press each frame is drawn: as the click lands, a
/// third and two thirds of `FOLD` on, then once it is over.
fn steps() -> [Duration; 4] {
    [Duration::ZERO, FOLD / 3, FOLD / 3, FOLD]
}

fn todo(content: &str, state: TodoState, assignee: Option<&str>) -> TodoView {
    TodoView {
        id: None,
        content: content.into(),
        state,
        assignee: assignee.map(Into::into),
        task: None,
        blocked_by: None,
        ready: false,
        proof: (state == TodoState::Completed).then(|| TodoProof::Reported {
            pushed: Some(Vec::new()),
        }),
    }
}

/// One item under way and one done: the opened history still fits.
fn short_list() -> Vec<TodoView> {
    vec![
        todo("Write the lexer", TodoState::InProgress, None),
        todo("Read the spec", TodoState::Completed, None),
    ]
}

/// A channel's list: two items given to members, eight finished, so the
/// opened history fills the drawer to its most rows.
fn long_list() -> Vec<TodoView> {
    let mut todos = vec![
        todo(
            "Workflows app polish",
            TodoState::InProgress,
            Some("RUS441"),
        ),
        todo("Queue tab layout", TodoState::Pending, Some("RUS443")),
    ];
    todos.extend((0..8).map(|n| {
        let state = if n % 3 == 2 {
            TodoState::Cancelled
        } else {
            TodoState::Completed
        };
        todo(&format!("Finished chore {n}"), state, Some("RUS443"))
    }));
    todos
}

/// A native chat at its end with `todos` in the drawer under it.
fn stage_with(todos: Vec<TodoView>) -> Stage {
    let mut stage = with_notes(false);
    stage.shell.commands([UiCommand::SetTodos(todos)]);
    stage.draw();
    stage.draw();
    stage
}

/// What one frame showed: the drawer's top border, the history row's
/// chevron and the drawer header's.
type Frame = (i32, String, String);

fn look(stage: &Stage) -> Frame {
    let chevron = |needle| chevron_before(stage, needle).1;
    (border(stage), chevron(HISTORY), chevron("TO-DO"))
}

/// Press the history row where it is now drawn, without a frame.
fn press_history(stage: &mut Stage) {
    let at = label_cell(stage, HISTORY);
    stage.shell.pointer_moved(cell_point(stage, at.x, at.y));
    stage.shell.button(MouseButton::Left, true, stage.now);
    stage.shell.button(MouseButton::Left, false, stage.now);
}

/// Click the history row, reading the frame before and the frames at
/// [`steps`] after it.
fn click_history(stage: &mut Stage) -> Vec<Frame> {
    let at = label_cell(stage, HISTORY);
    stage.shell.pointer_moved(cell_point(stage, at.x, at.y));
    stage.draw();
    let mut seen = vec![look(stage)];
    press_history(stage);
    for step in steps() {
        stage.now += step;
        stage.draw();
        seen.push(look(stage));
    }
    seen
}

/// The chevron a fold `opens` shows at each frame of [`click_history`].
fn chevrons(first: &str, opens: bool) -> Vec<String> {
    let f = face(first);
    let degrees = |since: Duration| {
        let p = fold_progress(since);
        if opens {
            90.0 * p
        } else {
            90.0 * (1.0 - p)
        }
    };
    vec![
        rest(f, !opens),
        turned(f, degrees(Duration::ZERO)),
        turned(f, degrees(FOLD / 3)),
        turned(f, degrees(FOLD * 2 / 3)),
        rest(f, opens),
    ]
}

/// Fails unless the border moved smoothly: still as the click landed,
/// strictly part way at a third and two thirds, somewhere new after.
fn assert_moves(borders: &[i32], label: &str) {
    let [before, landed, third, two_thirds, after] = borders[..] else {
        panic!("{label}: five frames");
    };
    assert!(before.abs_diff(landed) <= 1, "{label}: jumped {borders:?}");
    assert_ne!(before, after, "{label}: the drawer did not move");
    for middle in [third, two_thirds] {
        let between = before.min(after) < middle && middle < before.max(after);
        assert!(between, "{label}: not part way {borders:?}");
    }
}

/// Open, then close, the history of `todos`: each moves smoothly, the
/// chevron turns both ways, closing mirrors opening and ends where the
/// drawer was before it opened.
fn opens_and_closes_alike(todos: Vec<TodoView>, label: &str) {
    let mut stage = stage_with(todos);
    let opening = click_history(&mut stage);
    assert!(
        stage.shell.pointer.turning.motion().is_none(),
        "{label}: opened"
    );
    let closing = click_history(&mut stage);
    assert!(
        stage.shell.pointer.turning.motion().is_none(),
        "{label}: closed"
    );

    let borders = |frames: &[Frame]| frames.iter().map(|(b, ..)| *b).collect::<Vec<_>>();
    let (open, close) = (borders(&opening), borders(&closing));
    assert_moves(&open, &format!("{label} opening"));
    assert_moves(&close, &format!("{label} closing"));
    assert_eq!(close[4], open[0], "{label}: closed where it was before");
    assert_eq!(close[0], open[4], "{label}: closing starts where it opened");
    let ends = open[0] + open[4];
    for k in 1..4 {
        let sum = open[k] + close[k];
        assert!(
            sum.abs_diff(ends) <= 2,
            "{label}: frame {k} closing does not mirror opening\n{open:?}\n{close:?}"
        );
    }

    let chevron = |frames: &[Frame]| frames.iter().map(|(_, c, _)| c.clone()).collect::<Vec<_>>();
    let first = &opening[0].1;
    assert_eq!(chevron(&opening), chevrons(first, true), "{label}: opens");
    assert_eq!(chevron(&closing), chevrons(first, false), "{label}: shuts");
    let header = &opening[0].2;
    for (_, _, seen) in opening.iter().chain(&closing) {
        assert_eq!(seen, header, "{label}: the drawer's own chevron stays");
    }
}

#[test]
fn a_short_lists_finished_to_dos_close_the_way_they_open() {
    opens_and_closes_alike(short_list(), "short");
}

#[test]
fn a_channels_long_finished_to_dos_close_the_way_they_open() {
    opens_and_closes_alike(long_list(), "long");
}

#[test]
fn the_drawers_rows_move_smoothly_both_ways() {
    for (todos, label) in [(short_list(), "short"), (long_list(), "long")] {
        let mut stage = stage_with(todos);
        for round in ["open", "close"] {
            let area = pane_area(&stage, Pane::Chat);
            let at = label_cell(&stage, HISTORY);
            let seen = fold_at(&mut stage, at, area);
            seen.assert_smooth(&format!("{label} {round}"));
            assert_eq!(seen.moving, [true, false], "{label} {round}: one motion");
        }
    }
}

/// Click the history row, then click it again a third of `FOLD` on,
/// while it still moves. The frames read: before the first click, a
/// third of the way, as the second click lands, a third of `FOLD` after
/// it, and once `FOLD` more is over, each with where the chat over the
/// drawer is painted.
fn click_back_part_way(stage: &mut Stage) -> Vec<(Frame, Chat)> {
    let at = label_cell(stage, HISTORY);
    stage.shell.pointer_moved(cell_point(stage, at.x, at.y));
    stage.draw();
    let mut seen = vec![(look(stage), chat(stage))];
    press_history(stage);
    stage.draw();
    stage.now += FOLD / 3;
    stage.draw();
    seen.push((look(stage), chat(stage)));
    // Where the grid has the row now, as a click mid-fold finds it.
    press_history(stage);
    for step in [Duration::ZERO, FOLD / 3, FOLD] {
        stage.now += step;
        stage.draw();
        seen.push((look(stage), chat(stage)));
    }
    seen
}

/// The chat's bottom edge and the bottom of its newest block, as painted.
type Chat = (f32, Option<f32>);

fn chat(stage: &Stage) -> Chat {
    let painted = stage.shell.painter.chat();
    let newest = view(stage).doc.blocks.last().expect("a block").id;
    (painted.body().1, painted.bottom_of(newest))
}

/// Fails unless the chat rode on the drawer through `seen`: its edge on
/// the border, and its newest block where it was as the click landed.
#[allow(clippy::cast_precision_loss)]
fn assert_chat_rides(seen: &[(Frame, Chat)], label: &str) {
    for (k, ((border, ..), (bottom, _))) in seen.iter().enumerate() {
        let off = bottom - *border as f32;
        assert!(
            off.abs() <= 1.0,
            "{label} frame {k}: the chat ends {off} px off the border"
        );
    }
    let ends: Vec<Option<f32>> = seen.iter().map(|(_, (_, end))| *end).collect();
    let (third, landed) = (ends[1].expect("shown"), ends[2].expect("shown"));
    assert!(
        (third - landed).abs() <= 1.0,
        "{label}: the chat jumped as the click landed {ends:?}"
    );
}

/// Turn the history of `todos` back part way, opening it first when
/// `opened`, so the click turns a closing back: the rows and the chevron
/// go back from where they got to, never jumping, and rest where they
/// started.
fn turns_back_where_it_is(todos: Vec<TodoView>, opened: bool, label: &str) {
    let mut stage = stage_with(todos);
    if opened {
        click_history(&mut stage);
    }
    let seen = click_back_part_way(&mut stage);
    assert_chat_rides(&seen, label);
    let seen: Vec<Frame> = seen.into_iter().map(|(frame, _)| frame).collect();
    let [before, third, landed, back, over] = &seen[..] else {
        panic!("{label}: five frames");
    };
    let borders: Vec<i32> = seen.iter().map(|(b, ..)| *b).collect();
    assert_ne!(third.0, before.0, "{label}: on its way {borders:?}");
    assert!(
        landed.0.abs_diff(third.0) <= 1,
        "{label}: jumped as it was turned back {borders:?}"
    );
    assert_eq!(
        landed.1, third.1,
        "{label}: the chevron turns back from where it is"
    );
    let between = before.0.min(landed.0) < back.0 && back.0 < before.0.max(landed.0);
    assert!(between, "{label}: not part way back {borders:?}");
    assert_ne!(back.1, landed.1, "{label}: the chevron turns back");
    assert_eq!(over.0, before.0, "{label}: back where it started");
    assert_eq!(over.1, before.1, "{label}: the chevron rests as it did");
    assert!(
        stage.shell.pointer.turning.motion().is_none(),
        "{label}: over within FOLD"
    );
    for (_, _, header) in &seen {
        assert_eq!(header, &before.2, "{label}: the drawer's own chevron stays");
    }
}

#[test]
fn opening_finished_to_dos_turned_back_part_way_closes_from_where_it_is() {
    turns_back_where_it_is(short_list(), false, "short opening");
    turns_back_where_it_is(long_list(), false, "long opening");
}

#[test]
fn closing_finished_to_dos_turned_back_part_way_opens_from_where_it_is() {
    turns_back_where_it_is(short_list(), true, "short closing");
    turns_back_where_it_is(long_list(), true, "long closing");
}
