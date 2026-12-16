//! "+N more" loads the next page of open to-dos, which the drawer then
//! scrolls, at most [`MAX_LOADED_ROWS`] rows tall, loading the rest as
//! they come into view.

use super::super::rows::MAX_LOADED_ROWS;
use super::*;
use crate::app::TODO_PAGE;

/// `count` open to-dos, the first in progress.
pub(super) fn open_list(count: usize) -> UiCommand {
    UiCommand::SetTodos(
        (0..count)
            .map(|i| {
                let state = if i == 0 {
                    TodoState::InProgress
                } else {
                    TodoState::Pending
                };
                todo(&format!("Item {i} "), state)
            })
            .collect(),
    )
}

pub(super) fn tall(app: &mut App) -> Vec<String> {
    rows_of(app, 60)
}

pub(super) fn alt(app: &mut App, code: KeyCode) {
    app.handle_key(KeyEvent::new(code, KeyModifiers::ALT));
}

/// Where the wheel scrolls the drawer: on its first item.
fn on_rows(rows: &[String]) -> (usize, usize) {
    let (at, row) = header(rows).expect("header");
    let x = row.chars().position(|c| c == '▾').expect("the count");
    (x, at + 1)
}

/// Turn the wheel down over the drawer until it stops moving.
pub(super) fn scroll_to_end(app: &mut App) -> Vec<String> {
    let mut before = tall(app);
    loop {
        wheel(app, on_rows(&before), MouseEventKind::ScrollDown);
        let after = tall(app);
        if after == before {
            return after;
        }
        before = after;
    }
}

/// Rows the drawer takes between its header and the input's border.
fn drawer_rows(rows: &[String]) -> usize {
    let (at, _) = header(rows).expect("header");
    let (input, _) = row_with(rows, "│ +  ").expect("the input");
    input - at
}

#[test]
fn a_click_on_more_loads_the_next_page_and_counts_the_rest() {
    let mut app = App::new();
    app.process_command(open_list(60));
    let first = tall(&mut app);
    assert!(
        row_with(&first, "+55 more").is_some(),
        "{}",
        first.join("\n")
    );
    assert!(row_with(&first, "Item 5 ").is_none());

    click_on(&mut app, &first, "+55 more");
    assert_eq!(app.todo_loaded(), Some(5 + TODO_PAGE));
    let loaded = tall(&mut app);
    assert!(
        row_with(&loaded, "+55 more").is_none(),
        "the count moved on"
    );
    assert!(
        drawer_rows(&loaded) <= MAX_LOADED_ROWS + 2,
        "{}",
        loaded.join("\n")
    );

    // The header's slot reads `less`; the rest loads as the last item
    // loaded comes into view, page by page.
    let end = scroll_to_end(&mut app);
    assert!(row_with(&end, "Item 59 ").is_some(), "{}", end.join("\n"));
    assert_eq!(app.todo_loaded(), Some(60));
    let (less, _) = row_with(&end, "  less   ").expect("less in the slot");
    let (head, _) = header(&end).unwrap();
    assert_eq!(less, head, "in the header");
    assert!(row_with(&end, " more").is_none());
}

#[test]
fn the_more_row_goes_once_everything_is_loaded() {
    let mut app = App::new();
    app.process_command(open_list(60));
    tall(&mut app);
    for _ in 0..3 {
        alt(&mut app, KeyCode::Char('m'));
        tall(&mut app);
    }
    assert_eq!(app.todo_loaded(), Some(60));
    assert!(!app.load_more_todos(), "nothing is left to load");
    let end = scroll_to_end(&mut app);
    assert!(row_with(&end, "Item 59 ").is_some(), "{}", end.join("\n"));
    assert!(row_with(&end, " more").is_none(), "{}", end.join("\n"));
}

#[test]
fn the_wheel_scrolls_loaded_items_and_moves_no_highlight() {
    let mut app = App::new();
    app.process_command(open_list(60));
    let first = tall(&mut app);
    click_on(&mut app, &first, "+55 more");
    let before = tall(&mut app);
    let agent = app.active_agent_id().to_string();
    for _ in 0..3 {
        wheel(&mut app, on_rows(&before), MouseEventKind::ScrollDown);
    }
    let after = tall(&mut app);
    let (head, _) = header(&after).unwrap();
    assert!(after[head + 1].contains("Item 3 "), "{:?}", after[head + 1]);
    assert_eq!(app.active_agent_id(), agent, "no agent opened");

    // Alt+PgUp scrolls back a page, Alt+PgDn on.
    alt(&mut app, KeyCode::PageUp);
    let back = tall(&mut app);
    assert!(back[head + 1].contains("Item 0 "), "{:?}", back[head + 1]);
    alt(&mut app, KeyCode::PageDown);
    let on = tall(&mut app);
    assert!(on[head + 1].contains("Item 10 "), "{:?}", on[head + 1]);
}

#[test]
fn folding_or_a_list_that_fits_again_goes_back_to_the_default_view() {
    let mut app = App::new();
    app.process_command(open_list(60));
    let first = tall(&mut app);
    click_on(&mut app, &first, "+55 more");
    assert!(app.todo_loaded().is_some());
    let loaded = tall(&mut app);
    click_on(&mut app, &loaded, "active");
    let folded = tall(&mut app);
    click_on(&mut app, &folded, "active");
    assert_eq!(app.todo_loaded(), None, "folding resets");
    assert!(row_with(&tall(&mut app), "+55 more").is_some());

    alt(&mut app, KeyCode::Char('m'));
    app.process_command(open_list(50));
    assert_eq!(
        app.todo_loaded(),
        Some(5 + TODO_PAGE),
        "a list still long keeps its pages"
    );
    app.process_command(open_list(3));
    assert_eq!(app.todo_loaded(), None, "one that fits again resets");
    assert!(row_with(&tall(&mut app), " more").is_none());
}

#[test]
fn hundreds_of_loaded_items_keep_the_drawer_short() {
    let mut app = App::new();
    app.process_command(open_list(300));
    tall(&mut app);
    while app.load_more_todos() {}
    assert_eq!(app.todo_loaded(), Some(300));
    let rows = tall(&mut app);
    assert!(
        drawer_rows(&rows) <= MAX_LOADED_ROWS + 2,
        "{}",
        rows.join("\n")
    );
    assert!(super::super::height(&app, 160) <= u16::try_from(MAX_LOADED_ROWS + 2).unwrap());
}
