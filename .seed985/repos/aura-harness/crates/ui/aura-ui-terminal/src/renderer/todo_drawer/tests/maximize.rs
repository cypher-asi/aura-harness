//! The maximize button: the drawer fills the chat panel above the input,
//! loading its to-dos as they come into view, and `⤡` or Esc puts it
//! back.

use super::super::rows::MAX_LOADED_ROWS;
use super::*;

/// `count` open to-dos, the first in progress.
fn open_list(count: usize) -> UiCommand {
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

const HEIGHT: u16 = 60;

fn screen(app: &mut App) -> Vec<String> {
    rows_of(app, HEIGHT)
}

/// Where the header's maximize button is on screen.
fn button(rows: &[String], glyph: char) -> (usize, usize) {
    let (at, row) = header(rows).expect("header");
    let x = row.chars().position(|c| c == glyph).expect("the button");
    (x, at)
}

fn press(app: &mut App, (column, row): (usize, usize), kind: MouseEventKind) {
    app.handle_mouse(MouseEvent {
        kind,
        column: u16::try_from(column).unwrap(),
        row: u16::try_from(row).unwrap(),
        modifiers: KeyModifiers::empty(),
    });
}

fn click(app: &mut App, at: (usize, usize)) {
    press(app, at, MouseEventKind::Down(MouseButton::Left));
    press(app, at, MouseEventKind::Up(MouseButton::Left));
}

/// Rows from the drawer's header to the input's border.
fn drawer_rows(rows: &[String]) -> usize {
    let (at, _) = header(rows).expect("header");
    let (input, _) = row_with(rows, "│ +  ").expect("the input stays on screen");
    input - at
}

/// Rows above the drawer's header, under the screen's first row.
fn rows_above(rows: &[String]) -> usize {
    header(rows).expect("header").0
}

#[test]
fn maximize_fills_the_chat_panel_and_the_input_stays_under_it() {
    let mut app = App::new();
    app.process_command(open_list(60));
    let normal = screen(&mut app);
    let before = drawer_rows(&normal);
    assert!(before <= MAX_LOADED_ROWS + 2, "{}", normal.join("\n"));

    click(&mut app, button(&normal, '⤢'));
    assert!(app.todo_drawer_maximized());
    let maximized = screen(&mut app);
    assert!(
        drawer_rows(&maximized) > MAX_LOADED_ROWS + 2,
        "{}",
        maximized.join("\n")
    );
    // Only the chat panel's header is left above it.
    assert!(rows_above(&maximized) <= 6, "{}", maximized.join("\n"));
    assert!(
        button(&maximized, '⤡').1 == rows_above(&maximized),
        "the restore glyph"
    );
    assert!(
        row_with(&maximized, "Item 20 ").is_some(),
        "a page loaded at once"
    );

    click(&mut app, button(&maximized, '⤡'));
    assert!(!app.todo_drawer_maximized());
    let restored = screen(&mut app);
    assert_eq!(drawer_rows(&restored), before, "back to its height");
    assert_eq!(app.todo_loaded(), None, "in its first view");
}

#[test]
fn esc_restores_a_maximized_drawer() {
    let mut app = App::new();
    app.process_command(open_list(60));
    let normal = screen(&mut app);
    click(&mut app, button(&normal, '⤢'));
    screen(&mut app);
    app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::empty()));
    assert!(!app.todo_drawer_maximized());
    assert_eq!(drawer_rows(&screen(&mut app)), drawer_rows(&normal));
}

#[test]
fn folding_a_maximized_drawer_folds_it_and_opening_it_maximizes_it_again() {
    let mut app = App::new();
    app.process_command(open_list(60));
    let normal = screen(&mut app);
    click(&mut app, button(&normal, '⤢'));
    let maximized = screen(&mut app);
    click_on(&mut app, &maximized, "active");
    assert!(app.todo_drawer_folded());
    assert!(!app.todo_drawer_maximized(), "folded is folded");
    let folded = screen(&mut app);
    assert_eq!(drawer_rows(&folded), 2, "the header and its border");
    click_on(&mut app, &folded, "active");
    assert!(app.todo_drawer_maximized(), "the last height comes back");
}

#[test]
fn scrolling_a_maximized_drawer_loads_the_rest_as_it_comes_into_view() {
    let mut app = App::new();
    app.process_command(open_list(150));
    let normal = screen(&mut app);
    click(&mut app, button(&normal, '⤢'));
    let mut rows = screen(&mut app);
    let x = rows[header(&rows).unwrap().0]
        .chars()
        .position(|c| c == '▾')
        .unwrap();
    for _ in 0..200 {
        if row_with(&rows, "Item 149 ").is_some() {
            break;
        }
        let at = header(&rows).unwrap().0 + 1;
        press(&mut app, (x, at), MouseEventKind::ScrollDown);
        rows = screen(&mut app);
    }
    assert!(
        row_with(&rows, "Item 149 ").is_some(),
        "{}",
        rows.join("\n")
    );
    assert_eq!(app.todo_loaded(), Some(150));
    assert!(row_with(&rows, " more").is_none());
}

#[test]
fn the_button_does_not_name_itself_under_the_pointer() {
    let mut app = App::new();
    app.process_command(open_list(60));
    let normal = screen(&mut app);
    let at = button(&normal, '⤢');
    press(&mut app, at, MouseEventKind::Moved);
    let hovered = screen(&mut app);
    assert!(
        !hovered[at.1 + 1].contains("Maximize"),
        "{:?}",
        hovered[at.1 + 1]
    );
    click(&mut app, at);
    let maximized = screen(&mut app);
    let at = button(&maximized, '⤡');
    press(&mut app, at, MouseEventKind::Moved);
    let hovered = screen(&mut app);
    assert!(
        !hovered[at.1 + 1].contains("Restore"),
        "{:?}",
        hovered[at.1 + 1]
    );
}

/// Where the header's fold toggle is: the first glyph of the subtract
/// icon right of the maximize button.
fn fold_toggle(rows: &[String]) -> (usize, usize) {
    let (x, at) = button(rows, '⤢');
    let glyph = crate::Icon::Subtract
        .fallback()
        .chars()
        .next()
        .expect("a glyph");
    let offset = rows[at]
        .chars()
        .skip(x + 1)
        .position(|c| c == glyph)
        .expect("the fold toggle right of the maximize button");
    (x + 1 + offset, at)
}

#[test]
fn hovering_a_header_button_lights_only_that_button() {
    let mut app = App::new();
    app.process_command(open_list(60));
    let normal = screen(&mut app);

    press(&mut app, button(&normal, '⤢'), MouseEventKind::Moved);
    assert!(app.todo_maximize_hovered(), "the maximize button lights");
    assert!(
        !app.todo_drawer_hovered(),
        "the fold toggle beside it stays dark"
    );

    press(&mut app, fold_toggle(&normal), MouseEventKind::Moved);
    assert!(app.todo_drawer_hovered(), "the fold toggle lights");
    assert!(
        !app.todo_maximize_hovered(),
        "the maximize button goes dark"
    );

    press(&mut app, button(&normal, '▾'), MouseEventKind::Moved);
    assert!(
        app.todo_drawer_hovered(),
        "the rest of the header lights it"
    );
    assert!(!app.todo_maximize_hovered());
}

#[test]
fn mixed_tasks_group_before_paging_and_keep_their_reasons() {
    let mut app = App::new();
    let mut tasks = vec![todo("Done earlier", TodoState::Completed)];
    for i in 0..8 {
        if i < 4 {
            tasks.push(TodoView {
                blocked_by: Some("Build the app".into()),
                ..todo(&format!("Deploy {i}"), TodoState::Pending)
            });
        }
        tasks.push(todo(
            &TodoView::needs_you_content(&format!("Review {i}"), "sign in"),
            TodoState::Pending,
        ));
    }
    tasks.push(todo("Build the app", TodoState::InProgress));
    tasks.push(todo("Check types", TodoState::InProgress));
    app.process_command(UiCommand::SetTodos(tasks));
    app.toggle_todo_maximized();
    let rows = rows_of(&mut app, 90);
    let screen = rows.join("\n");
    let mut rest = screen.as_str();
    for label in [
        "2 active · 8 waiting on you · 4 blocked · 1 done",
        "Build the app",
        "Active (2)",
        "Check types",
        "Review 0 (needs you: sign in)",
        "Waiting on you (8)",
        "Review 7",
        "Deploy 0",
        "Blocked (4)",
        "Blocked by Build the app",
        "Deploy 3",
        "Finished to-dos",
    ] {
        rest = rest
            .split_once(label)
            .unwrap_or_else(|| panic!("missing {label} in {screen}"))
            .1;
    }
    click_on(&mut app, &rows, "Finished to-dos");
    assert!(rows_of(&mut app, 90).join("\n").contains("Done earlier"));
}
