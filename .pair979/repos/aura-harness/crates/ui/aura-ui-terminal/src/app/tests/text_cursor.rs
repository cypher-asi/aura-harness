//! Where the pointer is over text a drag selects, and whether a drag is
//! selecting, which a front end with a pointer of its own shows as the
//! text-select cursor (`app/selection/text_cursor.rs`).

use super::right_panels::{pointer, right_panels, screen};
use super::wheel_every_list::app;
use super::*;
use crossterm::event::{MouseButton, MouseEventKind};

const DOWN: MouseEventKind = MouseEventKind::Down(MouseButton::Left);
const DRAG: MouseEventKind = MouseEventKind::Drag(MouseButton::Left);
const UP: MouseEventKind = MouseEventKind::Up(MouseButton::Left);

/// The cells of `area` away from its frame and scrollbar.
fn inner_cells(area: Rect) -> impl Iterator<Item = (u16, u16)> {
    (area.top()..area.bottom())
        .flat_map(move |y| (area.left() + 3..area.right().saturating_sub(3)).map(move |x| (x, y)))
}

/// A cell of `area` on selectable text, and one a row or so away that is
/// too, for a drag between them.
fn text_pair(app: &App, area: Rect) -> Option<((u16, u16), (u16, u16))> {
    inner_cells(area).find_map(|(x, y)| {
        let next = [y + 1, y.wrapping_sub(1)]
            .into_iter()
            .find(|&to| area.top() <= to && to < area.bottom() && app.over_selectable_text(x, to));
        (app.over_selectable_text(x, y)).then_some(((x, y), (x, next?)))
    })
}

#[test]
fn panel_text_is_selectable_and_what_a_click_acts_on_is_not() {
    let mut failed = Vec::new();
    let mut texts = 0;
    for (mut app, list) in right_panels() {
        screen(&mut app);
        let area = (list.area)(&app).expect("drawn");
        for (x, y) in inner_cells(area) {
            if app.hover_target(x, y).is_some() && app.over_selectable_text(x, y) {
                failed.push(format!(
                    "{}: text under {:?}",
                    list.name,
                    app.hover_target(x, y)
                ));
                break;
            }
        }
        let Some((from, to)) = text_pair(&app, area) else {
            continue;
        };
        texts += 1;
        pointer(&mut app, DOWN, from);
        pointer(&mut app, DRAG, to);
        if !app.selection().is_some_and(|s| !s.is_empty()) {
            failed.push(format!(
                "{}: {from:?} is not text a drag selects",
                list.name
            ));
        }
    }
    assert!(texts > 0, "some panel shows text");
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

#[test]
fn a_drag_selects_until_the_release_however_far_it_goes() {
    let mut failed = Vec::new();
    for (mut app, list) in right_panels() {
        screen(&mut app);
        let area = (list.area)(&app).expect("drawn");
        let Some((from, to)) = text_pair(&app, area) else {
            continue;
        };
        pointer(&mut app, DOWN, from);
        if app.selecting_text() {
            failed.push(format!("{}: a press alone selects", list.name));
        }
        pointer(&mut app, DRAG, to);
        // Past the panel's bottom, then onto the agents panel on the left.
        for past in [(from.0, area.bottom() + 1), (1, from.1)] {
            pointer(&mut app, DRAG, past);
            screen(&mut app);
            if !app.selecting_text() {
                failed.push(format!("{}: not selecting at {past:?}", list.name));
            }
        }
        pointer(&mut app, UP, from);
        if app.selecting_text() {
            failed.push(format!("{}: still selecting after the release", list.name));
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

#[test]
fn a_press_on_a_row_selects_nothing_until_it_drags() {
    let found = right_panels().into_iter().find_map(|(mut app, list)| {
        screen(&mut app);
        let area = (list.area)(&app)?;
        let row = inner_cells(area).find(|&(x, y)| app.panel_target_at(x, y).is_some())?;
        Some((app, row))
    });
    let (mut app, row) = found.expect("some panel lists rows");
    assert!(!app.over_selectable_text(row.0, row.1), "a row is no text");
    pointer(&mut app, MouseEventKind::Moved, row);
    pointer(&mut app, DOWN, row);
    assert!(!app.selecting_text(), "a still press on a row");
    pointer(&mut app, UP, row);
}

#[test]
fn the_agents_panel_is_never_selectable_text_but_its_search_is() {
    let (mut app, _rx) = app(true);
    screen(&mut app);
    let area = app.areas.swarm.expect("the agents panel is drawn");
    let cells = || {
        (area.top()..area.bottom())
            .flat_map(move |y| (area.left()..area.right()).map(move |x| (x, y)))
    };
    let text = cells()
        .filter(|&(x, y)| app.field_at(x, y).is_none())
        .find(|&(x, y)| app.over_selectable_text(x, y));
    assert_eq!(text, None, "only a field's text");
    let field = cells().find(|&(x, y)| app.field_at(x, y).is_some());
    let (x, y) = field.expect("the search field");
    assert!(app.over_selectable_text(x, y), "a field's text is text");
}
