//! A menu a click opens goes where the front end paints the pointer, not
//! on the cell its event names (`menu_at_pointer`).

use super::*;
use crate::app::dropdown::DropdownKind;
use crate::app::MenuTarget;
use crate::components::Dropdown;
use crossterm::event::{MouseButton, MouseEventKind};
use ratatui::layout::{Position, Rect};

/// Where a right click on the empty part of CHANNELS, two rows under
/// `#zode`, lands.
fn empty_list_cell(app: &mut App) -> Position {
    let drawn = drawn_text(app);
    let rows: Vec<&str> = drawn.lines().collect();
    let row = rows
        .iter()
        .position(|row| row.contains("#  zode"))
        .unwrap_or_else(|| panic!("no #zode:\n{drawn}"));
    let column = rows[row]
        .find("#  zode")
        .map_or(0, |at| rows[row][..at].chars().count());
    Position::new(
        u16::try_from(column).unwrap(),
        u16::try_from(row + 2).unwrap(),
    )
}

fn right_click(app: &mut App, at: Position) {
    app.handle_mouse(mouse(MouseEventKind::Down(MouseButton::Right), at.x, at.y));
}

/// The right-click menu's box as drawn.
fn menu_area(app: &mut App) -> Rect {
    drawn_text(app);
    let areas = app.context_menu_areas();
    *areas.last().expect("a menu is drawn")
}

#[test]
fn a_menu_opened_by_a_click_opens_at_the_painted_cell() {
    let (mut app, _rx) = app_with_channel();
    let clicked = empty_list_cell(&mut app);
    // As a front end painting the list taller does: the pixel under the
    // pointer is lower on the plain grid than the list row it names.
    let painted = Position::new(clicked.x + 1, clicked.y + 6);
    app.set_pointer_painted_at(Some(painted));
    right_click(&mut app, clicked);
    let menu = app.context_menu().expect("the list's menu");
    assert_eq!(menu.target, MenuTarget::ChannelList, "picked at the click");
    assert_eq!(menu.anchor, painted);
    let area = menu_area(&mut app);
    assert_eq!((area.x, area.y), (painted.x, painted.y + 1), "{area:?}");
}

#[test]
fn without_a_painted_cell_the_menu_opens_at_the_click() {
    let (mut app, _rx) = app_with_channel();
    let clicked = empty_list_cell(&mut app);
    app.set_pointer_painted_at(None);
    right_click(&mut app, clicked);
    let menu = app.context_menu().expect("the list's menu");
    assert_eq!(menu.anchor, clicked);
    let area = menu_area(&mut app);
    assert_eq!((area.x, area.y), (clicked.x, clicked.y + 1), "{area:?}");
}

#[test]
fn a_press_on_an_open_menu_leaves_it_where_it_is() {
    let (mut app, _rx) = app_with_channel();
    let clicked = empty_list_cell(&mut app);
    let painted = Position::new(clicked.x, clicked.y + 4);
    app.set_pointer_painted_at(Some(painted));
    right_click(&mut app, clicked);
    let area = menu_area(&mut app);
    // A move onto its item, painted elsewhere again, moves nothing.
    let item = Position::new(area.x + 2, area.y + 1);
    app.set_pointer_painted_at(Some(Position::new(item.x, item.y + 3)));
    app.handle_mouse(mouse(MouseEventKind::Moved, item.x, item.y));
    let menu = app.context_menu().expect("still open");
    assert_eq!(menu.anchor, painted);
}

#[test]
fn a_dropdown_keeps_its_button_anchor() {
    const BUTTON: Rect = Rect::new(1, 29, 6, 1);
    let mut app = App::new();
    app.active_agent_id = "aa".into();
    app.set_approval_button_area(Some(BUTTON));
    app.set_pointer_painted_at(Some(Position::new(40, 10)));
    let at = Position::new(BUTTON.x + 2, BUTTON.y);
    app.handle_mouse(mouse(MouseEventKind::Down(MouseButton::Left), at.x, at.y));
    let menu = app.context_menu().expect("the dropdown is open");
    assert_eq!(menu.target, MenuTarget::Dropdown(DropdownKind::Approval));
    assert_eq!(menu.anchor, Dropdown::anchor(BUTTON), "from the button");
}
