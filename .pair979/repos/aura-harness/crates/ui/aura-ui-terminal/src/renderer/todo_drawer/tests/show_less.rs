//! Once `+N more` loaded more open to-dos, the header's slot reads
//! `less` in the same cell, as wide and in the same style: a click on it
//! takes the drawer back to its first view, `+N more` and all, as often
//! as it is clicked and however the list changed meanwhile.

use super::paging::{alt, open_list, scroll_to_end, tall};
use super::*;
use crate::renderer::list_drawer::LESS;

/// The drawer's header as drawn, from its chevron to its border.
fn header_text(rows: &[String]) -> String {
    let (_, row) = header(rows).unwrap_or_else(|| panic!("{}", rows.join("\n")));
    let chars: Vec<char> = row.chars().collect();
    let start = chars.iter().position(|&c| c == '▾').expect("the chevron");
    chars[start..].iter().take_while(|&&c| c != '│').collect()
}

/// Where `label` starts on the header row, as `(column, row)`.
fn on_header(rows: &[String], label: &str) -> (u16, u16) {
    let (at, row) = header(rows).unwrap_or_else(|| panic!("{}", rows.join("\n")));
    let x = row
        .find(label)
        .unwrap_or_else(|| panic!("no {label:?} in {row:?}"));
    let column = row[..x].chars().count();
    (u16::try_from(column).unwrap(), u16::try_from(at).unwrap())
}

fn mouse(app: &mut App, kind: MouseEventKind, (column, row): (u16, u16)) -> bool {
    app.handle_mouse(MouseEvent {
        kind,
        column,
        row,
        modifiers: KeyModifiers::empty(),
    })
}

/// A left click on `label` in the header row.
fn click_header(app: &mut App, rows: &[String], label: &str) {
    let at = on_header(rows, label);
    mouse(app, MouseEventKind::Down(MouseButton::Left), at);
    mouse(app, MouseEventKind::Up(MouseButton::Left), at);
}

/// The slot's columns, `(x, width)`, as last drawn.
fn slot(app: &App) -> (u16, u16) {
    let cell = app.todo_more_cell().expect("the slot is drawn");
    (cell.x, cell.width)
}

/// Whether the header's slot reads `less`.
fn shows_less(rows: &[String]) -> bool {
    header_text(rows).contains(&format!(" {LESS} "))
}

#[test]
fn more_and_less_take_turns_in_the_same_cell() {
    let mut app = App::new();
    app.process_command(open_list(8));
    let first = tall(&mut app);
    let condensed = header_text(&first);
    assert!(condensed.contains(" +3 more "), "{condensed:?}");
    let cell = slot(&app);
    for round in 0..3 {
        let shown = tall(&mut app);
        click_header(&mut app, &shown, "+3 more");
        let loaded = tall(&mut app);
        assert!(row_with(&loaded, "Item 7 ").is_some(), "round {round}");
        assert_eq!(
            header_text(&loaded),
            condensed.replace(" +3 more ", "  less   "),
            "only the label changes, round {round}"
        );
        assert_eq!(slot(&app), cell, "the same cell, round {round}");

        click_header(&mut app, &loaded, LESS);
        assert_eq!(app.todo_loaded(), None);
        assert_eq!(tall(&mut app), first, "the first view, round {round}");
        assert_eq!(slot(&app), cell);
    }
}

#[test]
fn alt_m_expands_and_alt_l_collapses() {
    let mut app = App::new();
    app.process_command(open_list(8));
    let first = tall(&mut app);
    alt(&mut app, KeyCode::Char('m'));
    let loaded = tall(&mut app);
    assert!(shows_less(&loaded), "{}", loaded.join("\n"));

    alt(&mut app, KeyCode::Char('l'));
    assert_eq!(tall(&mut app), first);
    assert!(!app.show_less_todos(), "already the first view");

    alt(&mut app, KeyCode::Char('m'));
    assert_eq!(tall(&mut app), loaded);
}

#[test]
fn the_toggle_follows_items_added_and_finished_while_expanded() {
    let mut app = App::new();
    app.process_command(open_list(8));
    let shown = tall(&mut app);
    click_header(&mut app, &shown, "+3 more");
    assert!(shows_less(&tall(&mut app)));

    // Added: still `less`, which brings back the larger count.
    app.process_command(open_list(12));
    let grown = tall(&mut app);
    assert!(shows_less(&grown), "{}", header_text(&grown));
    click_header(&mut app, &grown, LESS);
    let first = tall(&mut app);
    assert!(
        header_text(&first).contains("+7 more"),
        "{}",
        header_text(&first)
    );

    // Finished while more are open than the first view showed: still
    // `less`, and the toggle still works both ways.
    click_header(&mut app, &first, "+7 more");
    app.process_command(open_list(7));
    let shrunk = tall(&mut app);
    assert!(shows_less(&shrunk), "{}", header_text(&shrunk));
    click_header(&mut app, &shrunk, LESS);
    let collapsed = tall(&mut app);
    assert!(header_text(&collapsed).contains("+2 more"));
    click_header(&mut app, &collapsed, "+2 more");
    assert!(shows_less(&tall(&mut app)));

    // Finished down to a list the first view fits: collapsed, no slot.
    app.process_command(open_list(4));
    let fits = tall(&mut app);
    assert_eq!(app.todo_loaded(), None);
    assert!(!header_text(&fits).contains(" more") && !shows_less(&fits));

    // Grown again: `+N more` is back, and it expands to `less`.
    app.process_command(open_list(9));
    let again = tall(&mut app);
    click_header(&mut app, &again, "+4 more");
    assert!(shows_less(&tall(&mut app)));
}

#[test]
fn a_long_list_loads_as_it_scrolls_and_less_brings_back_its_count() {
    let mut app = App::new();
    app.process_command(open_list(60));
    let first = tall(&mut app);
    click_header(&mut app, &first, "+55 more");
    let end = scroll_to_end(&mut app);
    assert!(row_with(&end, "Item 59 ").is_some(), "{}", end.join("\n"));
    assert_eq!(app.todo_loaded(), Some(60), "loaded page by page");
    assert!(shows_less(&end), "{}", header_text(&end));

    click_header(&mut app, &end, LESS);
    // Mid-gesture the drawer keeps its height; the wheel stopped here.
    app.end_wheel_gesture();
    assert_eq!(tall(&mut app), first, "+55 more and the first rows again");
}

#[test]
fn a_maximized_drawer_keeps_more_and_has_no_less() {
    let mut app = App::new();
    app.process_command(open_list(60));
    tall(&mut app);
    app.toggle_todo_maximized();
    let rows = tall(&mut app);
    assert!(app.todo_loaded().is_some(), "maximized, it loads itself");
    assert!(!shows_less(&rows), "{}", header_text(&rows));
    assert!(!app.show_less_todos());
    assert!(app.todo_loaded().is_some());
}

#[test]
fn the_pointer_on_the_slot_lights_it_either_way() {
    let mut app = App::new();
    app.process_command(open_list(8));
    let first = tall(&mut app);
    let at = on_header(&first, "+3 more");
    assert!(
        mouse(&mut app, MouseEventKind::Moved, at),
        "lit, it redraws"
    );
    assert!(app.todo_more_hovered());

    click_header(&mut app, &first, "+3 more");
    let loaded = tall(&mut app);
    assert!(app.todo_more_hovered(), "the pointer stays on the cell");
    let off = on_header(&loaded, "active");
    assert!(
        mouse(&mut app, MouseEventKind::Moved, off),
        "unlit, it redraws"
    );
    assert!(!app.todo_more_hovered());
    let on = on_header(&loaded, LESS);
    assert!(mouse(&mut app, MouseEventKind::Moved, on));
    assert!(app.todo_more_hovered(), "less lights too");
}
