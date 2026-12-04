//! The drawer records its header as a collapsible, saying how far it is
//! open, so a front end animates every change its buttons make.

use super::paging::{open_list, tall};
use super::*;
use crate::{FoldControl, FoldExtent};

/// The drawer's collapsible, found under its label on the header row.
fn drawer(app: &App, rows: &[String]) -> FoldControl {
    let (y, row) = header(rows).unwrap_or_else(|| panic!("{}", rows.join("\n")));
    let x = row.find("TO-DO").map(|at| row[..at].chars().count());
    let at = ratatui::layout::Position::new(
        u16::try_from(x.expect("the label")).unwrap(),
        u16::try_from(y).unwrap(),
    );
    app.fold_control_at(at)
        .expect("the header is a collapsible")
}

#[test]
fn the_header_says_whether_the_drawer_is_folded_open_expanded_or_maximized() {
    let mut app = App::new();
    app.process_command(open_list(8));
    let rows = tall(&mut app);
    let open = drawer(&app, &rows);
    assert_eq!(open.extent, FoldExtent::Open);
    assert_eq!(open.hit.height, 1, "the header's row");
    assert_eq!((open.anchor.x, open.anchor.y), (open.hit.x, open.hit.y));

    assert!(app.load_more_todos(), "+N more");
    let rows = tall(&mut app);
    let expanded = drawer(&app, &rows);
    assert_eq!(expanded.key, open.key, "the same collapsible");
    assert_eq!(expanded.extent, FoldExtent::Expanded, "`less` shows");

    app.toggle_todo_maximized();
    let rows = tall(&mut app);
    assert_eq!(drawer(&app, &rows).extent, FoldExtent::Maximized);

    app.toggle_todo_maximized();
    app.toggle_todo_drawer();
    let rows = tall(&mut app);
    assert_eq!(drawer(&app, &rows).extent, FoldExtent::Folded);
}
