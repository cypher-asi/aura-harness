//! The panel records its header, and `Show less` while expanded, as one
//! collapsible saying how far it is open, so a front end animates every
//! change its buttons make.

use super::{press, queue_of, rows_in};
use crate::{App, FoldControl, FoldExtent};
use crossterm::event::{MouseButton, MouseEventKind};
use ratatui::layout::{Position, Rect};

const TALL: u16 = 50;

/// The collapsible a click on `area` reaches.
fn at(app: &App, area: Option<Rect>) -> FoldControl {
    let area = area.expect("the part is drawn");
    app.fold_control_at(Position::new(area.x, area.y))
        .expect("a collapsible")
}

#[test]
fn the_header_and_show_less_say_how_far_the_panel_is_open() {
    let mut app = App::new();
    let texts: Vec<String> = (1..=8).map(|i| format!("m{i}")).collect();
    let texts: Vec<&str> = texts.iter().map(String::as_str).collect();
    app.process_command(queue_of(&texts));
    let _ = rows_in(&mut app, TALL);
    let open = at(&app, app.queue_areas().header);
    assert_eq!(open.extent, FoldExtent::Open);
    assert!(app.queue_areas().less.is_none());

    let more = app.queue_areas().more.expect("+N more");
    for kind in [
        MouseEventKind::Down(MouseButton::Left),
        MouseEventKind::Up(MouseButton::Left),
    ] {
        press(&mut app, kind, (more.x, more.y));
    }
    let _ = rows_in(&mut app, TALL);
    let header = at(&app, app.queue_areas().header);
    let less = at(&app, app.queue_areas().less);
    assert_eq!(header.extent, FoldExtent::Expanded);
    assert_eq!(less.key, open.key, "`Show less` is the same collapsible");
    assert_eq!(
        less.anchor, header.anchor,
        "it opens and closes at the header"
    );

    app.toggle_queue_collapsed();
    let _ = rows_in(&mut app, TALL);
    assert_eq!(
        at(&app, app.queue_areas().header).extent,
        FoldExtent::Folded
    );
}
