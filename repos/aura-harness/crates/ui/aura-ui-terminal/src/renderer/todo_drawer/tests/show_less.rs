//! `Show less`, after the open to-dos `+N more` loaded, takes the drawer
//! back to its first view, `+N more` and all; `+N more` then loads again.

use super::paging::{alt, open_list, scroll_to_end, tall};
use super::*;
use crate::renderer::list_drawer::SHOW_LESS;

/// A move of the pointer onto the cell where `needle` starts. Returns
/// whether it asked for a redraw.
fn move_onto(app: &mut App, rows: &[String], needle: &str) -> bool {
    let (at, row) = row_with(rows, needle).unwrap_or_else(|| panic!("no {needle:?}"));
    let column = row.find(needle).map_or(0, |x| row[..x].chars().count());
    app.handle_mouse(MouseEvent {
        kind: MouseEventKind::Moved,
        column: u16::try_from(column).unwrap(),
        row: u16::try_from(at).unwrap(),
        modifiers: KeyModifiers::empty(),
    })
}

/// The loaded view of eight open to-dos: every item, `Show less` under
/// the last, no `+N more`.
fn assert_loaded(rows: &[String]) {
    let screen = rows.join("\n");
    let (last, _) = row_with(rows, "Item 7 ").unwrap_or_else(|| panic!("{screen}"));
    let (less, _) = row_with(rows, SHOW_LESS).unwrap_or_else(|| panic!("{screen}"));
    assert!(less > last, "Show less ends the list:\n{screen}");
    assert!(row_with(rows, " more").is_none(), "{screen}");
}

#[test]
fn a_click_expands_show_less_collapses_and_a_click_expands_again() {
    let mut app = App::new();
    app.process_command(open_list(8));
    let first = tall(&mut app);
    assert!(
        row_with(&first, "+3 more").is_some(),
        "{}",
        first.join("\n")
    );
    assert!(
        row_with(&first, SHOW_LESS).is_none(),
        "nothing to show less of"
    );

    click_on(&mut app, &first, "+3 more");
    let loaded = tall(&mut app);
    assert_loaded(&loaded);

    click_on(&mut app, &loaded, SHOW_LESS);
    assert_eq!(app.todo_loaded(), None);
    let collapsed = tall(&mut app);
    assert_eq!(collapsed, first, "the same rows as before, +3 more again");

    click_on(&mut app, &collapsed, "+3 more");
    assert_eq!(tall(&mut app), loaded, "and it expands as it did");
}

#[test]
fn alt_m_expands_and_alt_l_collapses() {
    let mut app = App::new();
    app.process_command(open_list(8));
    let first = tall(&mut app);
    alt(&mut app, KeyCode::Char('m'));
    let loaded = tall(&mut app);
    assert_loaded(&loaded);

    alt(&mut app, KeyCode::Char('l'));
    assert_eq!(tall(&mut app), first);
    assert!(!app.show_less_todos(), "already the first view");

    alt(&mut app, KeyCode::Char('m'));
    assert_eq!(tall(&mut app), loaded);
}

#[test]
fn show_less_ends_a_long_scrolled_list_and_brings_back_its_count() {
    let mut app = App::new();
    app.process_command(open_list(60));
    let first = tall(&mut app);
    click_on(&mut app, &first, "+55 more");
    let end = scroll_to_end(&mut app);
    let (last, _) = row_with(&end, "Item 24 ").expect("the last item loaded");
    let (less, _) = row_with(&end, SHOW_LESS).unwrap_or_else(|| panic!("{}", end.join("\n")));
    assert!(less > last, "{}", end.join("\n"));

    click_on(&mut app, &end, SHOW_LESS);
    // Mid-gesture the drawer keeps its height; the wheel stopped here.
    app.end_wheel_gesture();
    assert_eq!(tall(&mut app), first, "+55 more and the first rows again");
}

#[test]
fn a_maximized_drawer_has_no_show_less() {
    let mut app = App::new();
    app.process_command(open_list(60));
    tall(&mut app);
    app.toggle_todo_maximized();
    let rows = scroll_to_end(&mut app);
    assert!(app.todo_loaded().is_some(), "maximized, it loads itself");
    assert!(row_with(&rows, SHOW_LESS).is_none(), "{}", rows.join("\n"));
    assert!(!app.show_less_todos());
    assert!(app.todo_loaded().is_some());
}

#[test]
fn the_pointer_on_show_less_lights_it() {
    let mut app = App::new();
    app.process_command(open_list(8));
    let first = tall(&mut app);
    click_on(&mut app, &first, "+3 more");
    let loaded = tall(&mut app);
    assert!(move_onto(&mut app, &loaded, SHOW_LESS), "lit, it redraws");
    assert!(app.todo_less_hovered());
    move_onto(&mut app, &loaded, "Item 7 ");
    assert!(!app.todo_less_hovered(), "off it, unlit");

    move_onto(&mut app, &loaded, SHOW_LESS);
    alt(&mut app, KeyCode::Char('l'));
    tall(&mut app);
    assert!(!app.todo_less_hovered(), "gone with its row");
}
