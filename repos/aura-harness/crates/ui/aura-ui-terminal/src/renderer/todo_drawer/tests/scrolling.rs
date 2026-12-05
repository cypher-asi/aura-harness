//! The wheel and `Alt+PgUp`/`PgDn` scroll the drawer whenever it leaves
//! entries out, not only once the history is open or `+N more` loaded
//! more: the picked view becomes a window an entry at a time, the
//! drawer keeps its height, `+N more` keeps counting what is out of
//! view, and folding goes back to the picked view.

use super::paging::{alt, open_list, tall};
use super::*;

/// The open to-dos on screen, by their number, top to bottom.
fn items_shown(rows: &[String]) -> Vec<usize> {
    rows.iter()
        .filter_map(|row| {
            let at = row.find("Item ")?;
            let digits: String = row[at + 5..]
                .chars()
                .take_while(char::is_ascii_digit)
                .collect();
            digits.parse().ok()
        })
        .collect()
}

/// The `N` of the header's `+N more`, `0` without one.
fn more_count(rows: &[String]) -> usize {
    let (_, row) = header(rows).expect("header");
    row.split('+')
        .nth(1)
        .and_then(|rest| rest.split(" more").next())
        .and_then(|n| n.trim().parse().ok())
        .unwrap_or(0)
}

/// The cell of the drawer's first row under its header.
fn on_rows(rows: &[String]) -> (usize, usize) {
    let (at, row) = header(rows).expect("header");
    let x = row.chars().position(|c| c == '▾').expect("the chevron");
    (x, at + 1)
}

/// Turn the wheel once over the drawer's rows, `down` or up, as its own
/// gesture, and draw.
fn notch(app: &mut App, down: bool) -> Vec<String> {
    let before = tall(app);
    let kind = if down {
        MouseEventKind::ScrollDown
    } else {
        MouseEventKind::ScrollUp
    };
    wheel(app, on_rows(&before), kind);
    app.end_wheel_gesture();
    tall(app)
}

/// Rows from the drawer's header to the input's top border.
fn drawer_height(rows: &[String]) -> usize {
    let (at, _) = header(rows).expect("header");
    let (input, _) = row_with(rows, "│ +  ").expect("the input");
    input - at
}

#[test]
fn the_wheel_scrolls_a_drawer_that_leaves_items_out() {
    let mut app = App::new();
    app.process_command(open_list(30));
    let first = tall(&mut app);
    let picked = items_shown(&first);
    assert_eq!(picked.first(), Some(&0), "{}", first.join("\n"));
    assert_eq!(picked.len() + more_count(&first), 30);
    assert!(app.todo_scroll_rows().is_some(), "the picked view scrolls");

    let scrolled = notch(&mut app, true);
    let shown = items_shown(&scrolled);
    assert_eq!(shown.first(), Some(&1), "{}", scrolled.join("\n"));
    assert!(app.todo_scrolled());
    assert_eq!(
        shown.len() + more_count(&scrolled),
        30,
        "+N more counts the rest"
    );
    assert_eq!(
        drawer_height(&scrolled),
        drawer_height(&first),
        "same height"
    );

    let mut rows = scrolled;
    for _ in 0..40 {
        rows = notch(&mut app, true);
    }
    let shown = items_shown(&rows);
    assert_eq!(shown.last(), Some(&29), "{}", rows.join("\n"));
    assert_eq!(shown.len() + more_count(&rows), 30);
    assert_eq!(drawer_height(&rows), drawer_height(&first));

    for _ in 0..40 {
        rows = notch(&mut app, false);
    }
    assert_eq!(items_shown(&rows).first(), Some(&0), "back at the top");
}

#[test]
fn alt_page_down_scrolls_the_picked_view_a_page() {
    let mut app = App::new();
    app.process_command(open_list(30));
    let first = tall(&mut app);
    let page = items_shown(&first).len();
    alt(&mut app, KeyCode::PageDown);
    let paged = tall(&mut app);
    assert_eq!(
        items_shown(&paged).first(),
        Some(&page),
        "{}",
        paged.join("\n")
    );
    alt(&mut app, KeyCode::PageUp);
    assert_eq!(items_shown(&tall(&mut app)).first(), Some(&0));
}

#[test]
fn folding_the_drawer_goes_back_to_the_picked_view() {
    let mut app = App::new();
    app.process_command(open_list(30));
    let first = tall(&mut app);
    for _ in 0..5 {
        notch(&mut app, true);
    }
    assert!(app.todo_scrolled());
    app.toggle_todo_drawer();
    app.toggle_todo_drawer();
    assert!(!app.todo_scrolled());
    assert_eq!(items_shown(&tall(&mut app)), items_shown(&first));
}

#[test]
fn a_list_that_fits_does_not_scroll() {
    let mut app = App::new();
    app.process_command(open_list(3));
    let rows = tall(&mut app);
    assert_eq!(items_shown(&rows), [0, 1, 2]);
    assert!(app.todo_scroll_rows().is_none());
    assert_eq!(notch(&mut app, true), rows, "the wheel is the chat's");
}

/// Twelve items, every third short and the others wrapped over the most
/// rows an item's text takes, the first in progress.
fn mixed_list() -> UiCommand {
    let words = "and then some more words ".repeat(12);
    UiCommand::SetTodos(
        (0..12)
            .map(|i| {
                let text = if i % 3 == 0 {
                    format!("Item {i} ")
                } else {
                    format!("Item {i} {words}")
                };
                let state = if i == 0 {
                    TodoState::InProgress
                } else {
                    TodoState::Pending
                };
                todo(&text, state)
            })
            .collect(),
    )
}

/// The drawer's rows under its header, as far as its text reaches.
fn drawer_rows(rows: &[String]) -> Vec<String> {
    let (at, header) = header(rows).expect("header");
    let from = header.chars().position(|c| c == '▾').expect("the chevron");
    let (input, _) = row_with(rows, "│ +  ").expect("the input");
    rows[at + 1..input - 1]
        .iter()
        .map(|row| row.chars().skip(from).take(40).collect())
        .collect()
}

#[test]
fn entries_that_leave_room_fill_it_with_the_next_cut_short_not_a_blank_gap() {
    let mut app = App::new();
    app.process_command(mixed_list());
    let mut rows = tall(&mut app);
    for notches in 0..4 {
        let drawer = drawer_rows(&rows);
        let last = drawer.last().expect("rows under the header");
        assert!(
            !last.trim().is_empty(),
            "after {notches} notches the last row is blank:\n{}",
            drawer.join("\n")
        );
        assert!(app.todo_scroll_rows().is_some(), "the rest scrolls");
        rows = notch(&mut app, true);
    }
}
