//! The input grows with what is typed in it whether the to-do drawer
//! under the chat is closed, open or maximized: the drawer gives up its
//! rows to the input, never the other way round. The chat keeps its rows
//! all the while, its text running down to the line over the input or the
//! drawer when scrolled up from its runway.

use super::*;
use crate::app::ListPitch;
use crate::components::{Message, MessageRole};
use crate::events::{TodoState, UiCommand};

/// A message long enough to wrap over five rows of the input.
fn long_message() -> String {
    "word ".repeat(80).trim_end().to_string()
}

/// A chat of 40 notes with a long message typed, drawn for the desktop
/// when `desktop`, and with thirty to-dos when `todos`.
fn app(desktop: bool, todos: bool) -> crate::App {
    let mut app = app_with_model(None);
    if desktop {
        app.set_host_icons(true);
        app.set_list_pitch(ListPitch { cell: 18, gap: 9 });
    }
    for i in 0..40 {
        let note = format!("note {i:02}");
        app.add_message(Message::new(MessageRole::Assistant, &note));
    }
    if todos {
        let items = (0..30).map(|i| todo(&format!("item {i:02}"), TodoState::Pending));
        app.process_command(UiCommand::SetTodos(items.collect()));
    }
    type_text(&mut app, &long_message());
    // Up from the end, past the runway: the notes fill the body.
    app.scroll_up(60);
    app
}

/// The input box's height, and whether the chat's text runs down to its
/// last row, but for the gap between two notes (`None` with no chat body
/// left), drawn 120 columns by `height` rows.
fn input_and_bleed(app: &mut crate::App, height: u16) -> (u16, Option<bool>) {
    let rows = render_rows_sized(app, 120, height);
    let screen = rows.join("\n");
    let input = app
        .areas
        .input
        .unwrap_or_else(|| panic!("no input:\n{screen}"));
    let bleed = app.areas.chat_text.map(|text| {
        let bottom = usize::from(text.bottom()) - 1;
        let columns = usize::from(text.x)..usize::from(text.right());
        let inked = |y: usize| {
            let row: Vec<char> = rows[y].chars().collect();
            row.get(columns.clone())
                .is_some_and(|cells| cells.iter().any(|c| *c != ' '))
        };
        inked(bottom) || inked(bottom - 1)
    });
    (input.height, bleed)
}

#[test]
fn the_input_grows_as_far_with_the_drawer_open_as_closed() {
    for (desktop, height) in [(false, 40), (false, 32), (true, 40), (true, 32)] {
        let case = format!("desktop {desktop}, {height} rows");
        let (closed, bleed) = input_and_bleed(&mut app(desktop, false), height);
        assert!(closed >= 5, "{case}: the input grew: {closed}");
        assert_eq!(bleed, Some(true), "{case}: full bleed, drawer closed");

        let mut open = app(desktop, true);
        let (input, bleed) = input_and_bleed(&mut open, height);
        assert!(open.todo_drawer_shown(), "{case}: the drawer");
        assert_eq!(input, closed, "{case}: drawer open");
        // A short screen may leave the chat no body under the drawer;
        // any body it has runs down to the drawer.
        let kept = bleed == Some(true) || (height < 40 && bleed.is_none());
        assert!(kept, "{case}: full bleed, drawer open: {bleed:?}");

        // `+N more` loads a longer window of the list into the drawer.
        assert!(open.load_more_todos(), "{case}: more to load");
        let (input, _) = input_and_bleed(&mut open, height);
        assert_eq!(input, closed, "{case}: more loaded");

        // Maximized, the drawer takes every row but the chat's least.
        open.toggle_todo_maximized();
        let (input, _) = input_and_bleed(&mut open, height);
        assert_eq!(input, closed, "{case}: drawer maximized");
    }
}
