//! The chat keeps [`crate::MIN_CHAT_ROWS`] rows of text with the to-do
//! drawer, the queue or both docked under it on a short screen, and still
//! scrolls there: the docked lists give up their rows first
//! (`renderer/column_rows.rs`). At a normal height the lists show as
//! they did.

use super::*;
use crate::app::ListPitch;
use crate::components::{Message, MessageRole};
use crate::events::{QueuedItemView, TodoState, UiCommand};
use crate::MIN_CHAT_ROWS;

/// Which lists are docked under the chat.
#[derive(Debug, Clone, Copy)]
struct Docked {
    todos: usize,
    queued: usize,
}

const DRAWER: Docked = Docked {
    todos: 30,
    queued: 0,
};
const QUEUE: Docked = Docked {
    todos: 0,
    queued: 5,
};
const BOTH: Docked = Docked {
    todos: 30,
    queued: 5,
};

fn queue(count: usize) -> UiCommand {
    UiCommand::SetQueue(
        (0..count)
            .zip(1..)
            .map(|(i, id)| QueuedItemView {
                id,
                text: format!("queued {i:02}"),
                editable: true,
                urgent: false,
            })
            .collect(),
    )
}

/// A chat of 40 notes with `docked` under it, drawn as the desktop's
/// grid (its title bars and taller list lines) when `desktop`.
fn app(desktop: bool, docked: Docked) -> crate::App {
    let mut app = app_with_model(None);
    if desktop {
        app.set_host_chrome(true);
        app.set_host_icons(true);
        app.set_list_pitch(ListPitch { cell: 18, gap: 9 });
    }
    for i in 0..40 {
        let note = format!("note {i:02}");
        app.add_message(Message::new(MessageRole::Assistant, &note));
    }
    if docked.todos > 0 {
        let items = (0..docked.todos).map(|i| todo(&format!("item {i:02}"), TodoState::Pending));
        app.process_command(UiCommand::SetTodos(items.collect()));
    }
    if docked.queued > 0 {
        app.process_command(queue(docked.queued));
    }
    app
}

/// The rows of the chat's text on `rows`, as drawn.
fn chat_text(app: &crate::App, rows: &[String]) -> Vec<String> {
    let Some(text) = app.areas.chat_text else {
        return Vec::new();
    };
    let columns = usize::from(text.x)..usize::from(text.right());
    rows[usize::from(text.y)..usize::from(text.bottom())]
        .iter()
        .map(|row| {
            row.chars()
                .skip(columns.start)
                .take(columns.len())
                .collect()
        })
        .collect()
}

#[test]
fn the_chat_keeps_its_rows_and_scrolls_on_a_short_screen() {
    for height in [16, 18, 20, 24] {
        for desktop in [false, true] {
            for (name, docked) in [("drawer", DRAWER), ("queue", QUEUE), ("both", BOTH)] {
                let case = format!("{height} rows, desktop {desktop}, {name}");
                let mut app = app(desktop, docked);
                let rows = render_rows_sized(&mut app, 120, height);
                let screen = rows.join("\n");
                let text = app
                    .areas
                    .chat_text
                    .unwrap_or_else(|| panic!("{case}: no chat text:\n{screen}"));
                assert!(
                    text.height >= MIN_CHAT_ROWS,
                    "{case}: the chat has {} rows:\n{screen}",
                    text.height
                );
                // The docked list gives up rows, not its place.
                if docked.queued == 0 {
                    assert!(screen.contains("TO-DO"), "{case}: the drawer:\n{screen}");
                }
                if docked.todos == 0 {
                    assert!(screen.contains("5 queued"), "{case}: the queue:\n{screen}");
                }

                let before = chat_text(&app, &rows);
                app.scroll_up(3);
                let rows = render_rows_sized(&mut app, 120, height);
                assert_ne!(chat_text(&app, &rows), before, "{case}: the chat scrolled");
            }
        }
    }
}

#[test]
fn a_tall_screen_shows_the_docked_lists_whole() {
    for desktop in [false, true] {
        let mut app = app(
            desktop,
            Docked {
                todos: 3,
                queued: 3,
            },
        );
        let rows = render_rows_sized(&mut app, 120, 50);
        let screen = rows.join("\n");
        for needle in ["item 00", "item 02", "queued 00", "queued 02"] {
            assert!(
                screen.contains(needle),
                "desktop {desktop}: {needle}:\n{screen}"
            );
        }
        assert!(!screen.contains(" more"), "desktop {desktop}:\n{screen}");
    }
}
