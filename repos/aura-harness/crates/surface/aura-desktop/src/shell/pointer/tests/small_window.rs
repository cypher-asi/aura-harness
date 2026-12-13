//! In a small window the chat keeps [`aura_ui_terminal::MIN_CHAT_ROWS`]
//! rows with the to-do drawer, the queue or both docked under it, and
//! the wheel over it scrolls it: the docked lists give up their rows
//! first. In a window of the usual size they show whole, as before.

use super::native_edges::with_notes;
use super::support::cell_point;
use super::*;
use crate::geom::Size;
use aura_ui::events::{QueuedItemView, TodoState, TodoView};
use aura_ui_terminal::MIN_CHAT_ROWS;

/// The small window the chat used to vanish in.
const SMALL: Size = Size::new(900.0, 330.0);

fn todos(count: usize) -> UiCommand {
    UiCommand::SetTodos(
        (0..count)
            .map(|i| TodoView {
                id: None,
                content: format!("Item {i} "),
                state: TodoState::Pending,
                assignee: None,
                task: None,
                blocked_by: None,
                ready: false,
                proof: None,
            })
            .collect(),
    )
}

fn queue(count: usize) -> UiCommand {
    UiCommand::SetQueue(
        (0..count)
            .zip(1..)
            .map(|(i, id)| QueuedItemView {
                id,
                text: format!("Queued {i} "),
                editable: true,
                urgent: false,
            })
            .collect(),
    )
}

/// A chat of 40 notes at its end with `todos` to-dos and `queued`
/// messages docked under it, in a window `size`.
fn docked(todos_count: usize, queued: usize, size: Size) -> Stage {
    let mut stage = with_notes(false);
    if todos_count > 0 {
        stage.shell.commands([todos(todos_count)]);
    }
    if queued > 0 {
        stage.shell.commands([queue(queued)]);
    }
    stage.shell.resized(size, 1.0);
    stage.draw();
    stage.draw();
    stage
}

#[test]
fn a_small_window_keeps_the_chat_readable_and_scrollable() {
    for (name, todos_count, queued) in [("drawer", 30, 0), ("queue", 0, 5), ("both", 30, 5)] {
        let mut stage = docked(todos_count, queued, SMALL);
        let text = stage.shell.text();
        let body = {
            let tui = &stage.shell.tabs.front().tui;
            let view = tui.chat_view();
            view.unwrap_or_else(|| panic!("{name}: the chat is handed over:\n{text}"))
                .body
        };
        assert!(
            body.height >= MIN_CHAT_ROWS,
            "{name}: the chat's body has {} rows:\n{text}",
            body.height
        );
        let (top, bottom) = stage.shell.painter.chat().body();
        let least = f32::from(MIN_CHAT_ROWS) * stage.shell.metrics.cell.height;
        assert!(
            bottom - top >= least,
            "{name}: the chat is painted {top}..{bottom}"
        );

        let middle = cell_point(&stage, body.x + body.width / 2, body.y + body.height / 2);
        stage.shell.pointer_moved(middle);
        stage.draw();
        stage
            .shell
            .wheel(MouseScrollDelta::LineDelta(0.0, 3.0), stage.now);
        for _ in 0..10 {
            stage.now += Duration::from_millis(50);
            stage.draw();
        }
        let following = stage
            .shell
            .tabs
            .front()
            .tui
            .chat_view()
            .map(|v| v.following);
        assert_eq!(following, Some(false), "{name}: the wheel scrolled up");
    }
}

#[test]
fn a_window_of_the_usual_size_shows_the_docked_lists_whole() {
    let stage = docked(3, 3, WINDOW);
    let text = stage.shell.text();
    for needle in ["Item 0", "Item 2", "Queued 0", "Queued 2"] {
        assert!(text.contains(needle), "{needle}:\n{text}");
    }
    assert!(!text.contains(" more"), "{text}");
}
