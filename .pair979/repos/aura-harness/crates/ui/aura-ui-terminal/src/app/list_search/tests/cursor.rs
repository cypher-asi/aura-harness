//! The search row's caret is the cursor while keys go to it, as the
//! input box's caret is, so a terminal blinks it the same way; the row
//! lights no cell for it, and the input shows no cursor of its own.

use super::*;
use crate::design::NAME_COLUMN;
use ratatui::layout::Position;

/// Draw `app` on a fresh 160 by 40 terminal and return where the frame
/// put the cursor: the origin when nothing placed it.
fn drawn_cursor(app: &mut App) -> Position {
    let backend = ratatui::backend::TestBackend::new(160, 40);
    let mut terminal = ratatui::Terminal::new(backend).expect("backend");
    terminal
        .draw(|frame| crate::render(frame, app, &crate::Theme::default()))
        .expect("draw");
    terminal.get_cursor_position().expect("cursor")
}

/// The cell `columns` past the name column of the search row drawn last.
fn on_search_row(app: &App, columns: u16) -> Position {
    let area = app.areas.list_search.expect("a search row");
    let name = u16::try_from(NAME_COLUMN).expect("a column");
    Position::new(area.x + name + columns, area.y)
}

#[test]
fn the_cursor_stands_at_the_search_caret_while_keys_go_to_it() {
    let (mut app, _rx) = stocked();
    app.show_agents_tab(AgentsTab::Channels);
    let input = drawn_cursor(&mut app);
    assert_ne!(input, Position::ORIGIN, "the input shows its cursor");
    assert_eq!(app.search_caret_cell(), None);

    let at = search_cell(&mut app);
    press(&mut app, at);
    let cursor = drawn_cursor(&mut app);
    assert_eq!(cursor, on_search_row(&app, 0), "at the name column");
    assert_eq!(app.search_caret_cell(), Some(cursor));

    type_text(&mut app, "zo");
    let cursor = drawn_cursor(&mut app);
    assert_eq!(cursor, on_search_row(&app, 2), "after what is typed");
    let field = app.search_field(SearchList::Channels);
    let theme = crate::Theme::default();
    let line = field.line(30, &theme);
    assert!(
        line.spans
            .iter()
            .all(|span| span.style.bg != Some(theme.colors.foreground)),
        "no lit cell stands in for the caret"
    );

    app.handle_key(key(KeyCode::Left));
    assert_eq!(drawn_cursor(&mut app), on_search_row(&app, 1), "it moves");
}

#[test]
fn leaving_the_search_gives_the_cursor_back_to_the_input() {
    let (mut app, _rx) = stocked();
    app.show_agents_tab(AgentsTab::Channels);
    let input = drawn_cursor(&mut app);
    let at = search_cell(&mut app);
    press(&mut app, at);
    type_text(&mut app, "do");
    assert_ne!(drawn_cursor(&mut app), input);

    app.handle_key(key(KeyCode::Esc));
    assert_eq!(app.search_caret_cell(), None);
    assert_eq!(drawn_cursor(&mut app), input, "back in the input");

    // A press elsewhere leaves it too, the query kept.
    let at = search_cell(&mut app);
    press(&mut app, at);
    type_text(&mut app, "z");
    press(&mut app, (100, 20));
    assert_eq!(app.search_caret_cell(), None);
    assert_eq!(drawn_cursor(&mut app), input);
}

#[test]
fn a_search_on_another_tab_places_no_cursor() {
    let (mut app, _rx) = stocked();
    app.show_agents_tab(AgentsTab::Channels);
    let input = drawn_cursor(&mut app);
    let at = search_cell(&mut app);
    press(&mut app, at);
    app.show_agents_tab(AgentsTab::Roster);
    assert!(!app.typing_in_search());
    assert_eq!(drawn_cursor(&mut app), input);
}

#[test]
fn a_hosted_input_shows_no_caret_while_keys_go_to_the_search() {
    let (mut app, _rx) = stocked();
    app.set_host_chat(true);
    app.show_agents_tab(AgentsTab::Channels);
    drawn_cursor(&mut app);
    let caret = |app: &App| app.hosted_input().and_then(|input| input.caret);
    assert!(caret(&app).is_some(), "the hosted input's caret");

    let at = search_cell(&mut app);
    press(&mut app, at);
    drawn_cursor(&mut app);
    assert_eq!(caret(&app), None, "one caret: the search's");
    assert!(app.search_caret_cell().is_some());

    app.handle_key(key(KeyCode::Esc));
    drawn_cursor(&mut app);
    assert!(caret(&app).is_some(), "back once the search is left");
}
