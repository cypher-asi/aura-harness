//! A hovered row of the to-do drawer takes the hover fill and nothing
//! else: not one glyph of it moves, at any display scale
//! ([`super::hover_glyphs`]). Every kind of row: an item whose member
//! opens, a wrapped one, a merge under test and one waiting, the header
//! at rest and during a turn, "Finished to-dos" folded and open with what
//! it holds, and the drawer maximized and scrolled.

use super::fold_motion::header_button;
use super::hover_glyphs::{assert_steady, at_scale, painted, pixels_of, Off, Row, SCALES};
use super::support::{cell_of, cell_point, click_at};
use super::todo_rows_open_agent::channel_with_todos;
use super::*;
use aura_ui::events::{
    ChannelCommand, MergeEntryView, MergeQueueView, MergeStateView, TodoProof, TodoState, TodoView,
};

/// A time a minute ago, as the queue writes it.
fn just_now() -> String {
    (chrono::Utc::now() - chrono::Duration::minutes(1))
        .format("%Y-%m-%dT%H:%M:%SZ")
        .to_string()
}

/// `#zode`'s merge `id` of `branch`, pushed from the channel.
fn merge(id: &str, branch: &str, state: MergeStateView) -> MergeEntryView {
    let ended = matches!(state, MergeStateView::Merged);
    MergeEntryView {
        id: id.into(),
        branch: branch.into(),
        head: format!("{id}abc1"),
        agent: Some("RE37".into()),
        channel: Some("c1".into()),
        state,
        queued_at: "2026-12-05T01:00:00Z".into(),
        finished_at: ended.then(just_now),
        merged: ended.then(|| "9f8e7d6".into()),
        ..MergeEntryView::default()
    }
}

/// An item given to `RE37`, whose row lights, in `state`.
fn item(content: &str, state: TodoState) -> TodoView {
    TodoView {
        id: None,
        content: content.into(),
        state,
        assignee: Some("RE37".into()),
        task: None,
        blocked_by: None,
        ready: false,
        proof: (state == TodoState::Completed).then(|| TodoProof::Reported {
            pushed: Some(Vec::new()),
        }),
    }
}

/// The long item, which wraps onto three rows.
const LONG: &str = "Chore L wraps onto a second row because its words run on well past \
                    the width the drawer gives a line of text, then on again a bit";

/// `#zode` with an item under way, a long one waiting, one done, a merge
/// under test, one waiting and one landed.
fn busy() -> Stage {
    let mut stage = channel_with_todos();
    stage.shell.commands([
        UiCommand::SetTodos(vec![
            item("Chore 0 ", TodoState::InProgress),
            item(LONG, TodoState::Pending),
            item("Chore 2 ", TodoState::Pending),
            item("Chore 3 ", TodoState::Completed),
        ]),
        UiCommand::Channel(ChannelCommand::SetMergeQueue {
            channel_id: "c1".into(),
            queue: MergeQueueView {
                target: "main".into(),
                entries: vec![
                    merge("q9", "feat/tokens", MergeStateView::Queued),
                    merge("q3", "feat/lexer", MergeStateView::Running),
                    merge("q1", "docs/readme", MergeStateView::Merged),
                ],
                ..MergeQueueView::default()
            },
        }),
    ]);
    stage.draw();
    stage
}

/// Maximize the drawer, or restore it, with its header's button.
fn maximize(stage: &mut Stage) {
    stage.draw();
    let button = header_button(stage, "TO-DO", 1);
    click_at(stage, button);
    stage.pass(Duration::from_secs(2));
    stage.draw();
}

/// Rows from where `needle` starts to where `next` starts.
fn rows_between(stage: &Stage, needle: &str, next: &str) -> u16 {
    let at = cell_of(stage, needle).expect(needle).y;
    cell_of(stage, next).expect(next).y - at
}

/// Check `rows` at every scale, `prepare` setting the drawer up anew at
/// each.
fn check_all(stage: &mut Stage, rows: &[Row<'_>]) {
    for scale in SCALES {
        at_scale(stage, scale);
        for &row in rows {
            assert_steady(stage, row, &format!("at {scale}x"));
        }
    }
}

/// An entry `rows` tall, its pointer coming from the chat above the
/// drawer.
fn entry(needle: &str, rows: u16) -> Row<'_> {
    Row {
        needle,
        rows,
        cols: 40,
        off: Off::Above("TO-DO"),
        on: &[(2, 0), (20, 0), (1, 1), (-2, 0), (30, 1)],
    }
}

#[test]
fn hovering_an_item_moves_no_glyph_at_any_scale() {
    let mut stage = busy();
    for scale in SCALES {
        at_scale(&mut stage, scale);
        let what = format!("at {scale}x");
        assert_steady(&mut stage, entry("Chore 0 ", 2), &what);
        let long = rows_between(&stage, "Chore L wraps", "Finished to-dos") - 1;
        assert!(long >= 3, "{what}: it wraps over {long} rows");
        let row = Row {
            on: &[(4, 0), (4, 1), (4, 2), (50, 1)],
            cols: 60,
            ..entry("Chore L wraps", long)
        };
        assert_steady(&mut stage, row, &what);
    }
}

/// The header's row, from the chat.
const HEADER: Row<'static> = Row {
    needle: "TO-DO",
    rows: 1,
    cols: 30,
    off: Off::Above("TO-DO"),
    on: &[(1, 0), (12, 0), (-2, 0)],
};

/// "Finished to-dos", from the chat.
const HISTORY: Row<'static> = Row {
    needle: "Finished to-dos",
    rows: 1,
    cols: 25,
    off: Off::Above("TO-DO"),
    on: &[(2, 0), (20, 0)],
};

#[test]
fn hovering_the_header_or_the_history_row_moves_no_glyph_at_any_scale() {
    let mut stage = busy();
    check_all(&mut stage, &[HEADER, HISTORY]);
    // Open, maximized so all it holds shows: the closed item and the
    // landed merge under it.
    stage.key(ModifiersState::ALT, Press::chord("h", "h", "h"));
    maximize(&mut stage);
    let rows = [
        HEADER,
        HISTORY,
        entry("Chore 3 ", 2),
        entry("Land readme (q1)", 2),
    ];
    check_all(&mut stage, &rows);
}

#[test]
fn hovering_the_header_during_a_turn_moves_no_glyph_at_any_scale() {
    let mut stage = busy();
    stage
        .shell
        .commands([UiCommand::TurnStarted { prompt: None }]);
    stage.draw();
    // The shimmering "Working" turns on its own; the rest stays still.
    let header = Row {
        needle: "TO-DO",
        cols: 40,
        on: &[(1, 0), (6, 0), (30, 0)],
        ..HEADER
    };
    check_all(&mut stage, &[header]);
}

#[test]
fn hovering_a_maximized_or_scrolled_drawers_items_and_merges_moves_no_glyph_at_any_scale() {
    let mut stage = busy();
    maximize(&mut stage);
    let merges = [
        entry("Chore 2 ", 2),
        entry("Land lexer (q3)", 2),
        entry("Land tokens (q9)", 2),
    ];
    check_all(&mut stage, &merges);

    maximize(&mut stage);
    at_scale(&mut stage, 1.0);
    stage.key(ModifiersState::ALT, Press::of(NamedKey::PageDown));
    stage.draw();
    check_all(&mut stage, &[entry("Land lexer (q3)", 2)]);
}

/// The window's chat takes the pointer straight from a drawer row, as
/// the pointer moves up off it; the row it lit goes back to rest, rather
/// than staying lit until the pointer comes back to the drawer.
#[test]
fn a_lit_row_goes_out_when_the_pointer_moves_on_into_the_chat() {
    let mut stage = busy();
    stage
        .shell
        .commands([UiCommand::TurnStarted { prompt: None }]);
    stage.draw();
    let item = cell_of(&stage, "Chore 0 ").expect("drawn");
    let header = cell_of(&stage, "TO-DO").expect("drawn");
    let pixels = pixels_of(&stage, (item.x - 3, item.x + 40), (header.y, item.y + 2));
    let chat = cell_point(&stage, item.x, header.y - 3);
    stage.shell.pointer_moved(chat);
    stage.draw();
    let (_, rest) = painted(&mut stage, pixels);
    for on in [header, item] {
        stage
            .shell
            .pointer_moved(cell_point(&stage, on.x + 1, on.y));
        stage.draw();
        assert_ne!(painted(&mut stage, pixels).1, rest, "{on:?} lights");
        stage.shell.pointer_moved(chat);
        stage.draw();
        assert_eq!(painted(&mut stage, pixels).1, rest, "{on:?} goes out");
    }
}
