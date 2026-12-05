//! The chat's `↓ N lines below` and the list docked under the chat: the
//! label is on the chat's bottom line, the list's header (`+N more` and
//! its buttons at its right end, under the label) on the row under it,
//! so the two never share a row, at any height that shows the chat.

use super::chat_edge_gaps::notes;
use super::*;
use crate::events::{QueuedItemView, TodoState, UiCommand};

/// Heights from the shortest that leaves the chat a row of text over an
/// open drawer or the queue, so it can scroll, to a tall one.
const HEIGHTS: [u16; 6] = [20, 21, 24, 28, 34, 40];

/// A docked list under the chat, and the heading its header reads.
#[derive(Clone, Copy, Debug)]
enum Docked {
    DrawerOpen,
    DrawerFolded,
    Queue,
}

impl Docked {
    fn heading(self) -> &'static str {
        match self {
            Self::DrawerOpen | Self::DrawerFolded => "TO-DO",
            Self::Queue => "QUEUE",
        }
    }

    /// [`notes`] with this list docked under the chat.
    fn app(self) -> crate::App {
        let mut app = notes();
        match self {
            Self::DrawerOpen | Self::DrawerFolded => {
                let todos = (0..12).map(|i| todo(&format!("Item {i:02}"), TodoState::Pending));
                app.process_command(UiCommand::SetTodos(todos.collect()));
                if matches!(self, Self::DrawerFolded) {
                    app.toggle_todo_drawer();
                }
            }
            Self::Queue => {
                let queue = (1..=8).map(|id| QueuedItemView {
                    id,
                    text: format!("m{id}"),
                    editable: true,
                    urgent: false,
                });
                app.process_command(UiCommand::SetQueue(queue.collect()));
            }
        }
        app
    }
}

/// `app` drawn `height` rows tall, scrolled up from the chat's end.
fn scrolled_up(app: &mut crate::App, height: u16) -> Vec<String> {
    render_rows_sized(app, 100, height);
    app.scroll_up(20);
    render_rows_sized(app, 100, height)
}

#[test]
fn the_lines_below_label_and_the_docked_header_keep_their_own_rows() {
    for docked in [Docked::DrawerOpen, Docked::DrawerFolded, Docked::Queue] {
        for height in HEIGHTS {
            let mut app = docked.app();
            let rows = scrolled_up(&mut app, height);
            let screen = rows.join("\n");
            let case = format!("{docked:?} at {height} rows:\n{screen}");
            let label = line_with(&rows, "lines below");
            assert!(rows[label].contains('─'), "on the chat's line: {case}");
            let header = &rows[label + 1];
            assert!(header.contains(docked.heading()), "right under: {case}");
            assert!(!header.contains("lines below"), "{case}");
            assert!(!rows[label].contains(docked.heading()), "{case}");
            let both = rows
                .iter()
                .filter(|row| row.contains("lines below") || row.contains(docked.heading()));
            assert_eq!(both.count(), 2, "one row each: {case}");
        }
    }
}

#[test]
fn the_more_count_sits_under_the_label_on_a_row_of_its_own() {
    for height in HEIGHTS {
        let mut app = Docked::DrawerOpen.app();
        let rows = scrolled_up(&mut app, height);
        let screen = rows.join("\n");
        let label = line_with(&rows, "lines below");
        let more = line_with(&rows, " more");
        assert_eq!(more, label + 1, "at {height} rows:\n{screen}");
        // The label's columns on the header's row hold the header, not the
        // label's text run over from the line.
        let start = char_column(&rows[label], "lines below");
        let under: String = rows[more].chars().skip(start).take(11).collect();
        assert!(!under.contains("lines"), "at {height} rows:\n{screen}");
    }
}
