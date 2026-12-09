use super::*;
use crate::geom::{Point, Rect};
use crate::{State, Theme};
use std::time::Instant;

/// A vertical divider's box: one wide, ten tall
const BOUNDS: Rect = Rect::new(10.0, 0.0, 1.0, 10.0);
const ON: Point = Point::new(10.5, 5.0);

fn feed(props: &DividerProps, state: &mut DividerState, event: &Event) -> Option<DividerMessage> {
    let theme = Theme::default();
    let cx = Cx::new(Instant::now(), BOUNDS, &theme);
    Divider::update(props, state, event, &cx)
}

/// The pointer moving to `(x, y)`.
const fn to(x: f32, y: f32) -> Event {
    Event::PointerMove(Point::new(x, y))
}

fn view(props: &DividerProps, state: &DividerState) -> Node {
    let theme = Theme::default();
    Divider::view(props, state, &ViewCx::new(Instant::now(), &theme))
}

#[test]
fn a_drag_moves_it_across_its_line_alone_then_releases_it() {
    let props = DividerProps::new("split", DividerOrientation::Vertical);
    let mut state = DividerState::default();
    assert_eq!(feed(&props, &mut state, &Event::press(ON)), None);
    let moved = feed(&props, &mut state, &to(13.5, 8.0));
    assert_eq!(moved, Some(DividerMessage::Moved(3.0)));
    assert!(view(&props, &state).is(State::Pressed));
    let again = feed(&props, &mut state, &to(12.5, 1.0));
    assert_eq!(again, Some(DividerMessage::Moved(-1.0)));
    let let_go = feed(&props, &mut state, &Event::release(Point::new(12.5, 1.0)));
    assert_eq!(let_go, Some(DividerMessage::Released));
    assert!(!view(&props, &state).is(State::Pressed));
}

#[test]
fn a_horizontal_divider_moves_up_and_down() {
    let props = DividerProps::new("split", DividerOrientation::Horizontal);
    let mut state = DividerState::default();
    feed(&props, &mut state, &Event::press(ON));
    let moved = feed(&props, &mut state, &to(20.0, 7.0));
    assert_eq!(moved, Some(DividerMessage::Moved(2.0)));
}

#[test]
fn a_click_or_a_press_elsewhere_moves_nothing() {
    let props = DividerProps::new("split", DividerOrientation::Vertical);
    let mut state = DividerState::default();
    feed(&props, &mut state, &Event::press(ON));
    assert_eq!(feed(&props, &mut state, &Event::release(ON)), None);
    let away = Point::new(2.0, 5.0);
    feed(&props, &mut state, &Event::press(away));
    let moved = feed(&props, &mut state, &to(4.0, 5.0));
    assert_eq!(moved, None);
    assert!(!state.is_dragging());
}

#[test]
fn leaving_the_window_mid_drag_releases_it() {
    let props = DividerProps::new("split", DividerOrientation::Vertical);
    let mut state = DividerState::default();
    feed(&props, &mut state, &Event::press(ON));
    feed(&props, &mut state, &to(12.0, 5.0));
    let left = feed(&props, &mut state, &Event::PointerLeave);
    assert_eq!(left, Some(DividerMessage::Released));
    assert_eq!(feed(&props, &mut state, &Event::PointerLeave), None);
}

#[test]
fn its_view_names_classes_and_states_only() {
    let state = DividerState::default();
    let vertical = DividerProps::new("v", DividerOrientation::Vertical);
    let vertical = view(&vertical, &state);
    assert_eq!(vertical.classes, ["divider"]);
    assert_eq!(vertical.variants, ["vertical"]);
    assert_eq!(vertical.hit, Some(Cursor::ResizeColumn));
    assert!(!vertical.is(State::Pressed));
    let horizontal = DividerProps::new("h", DividerOrientation::Horizontal);
    let horizontal = view(&horizontal, &state);
    assert_eq!(horizontal.variants, ["horizontal"]);
    assert_eq!(horizontal.hit, Some(Cursor::ResizeRow));
}

#[test]
fn its_rules_name_only_the_kits_tokens() {
    let theme = Theme::new("test", crate::kit::theme::tokens(), rules());
    assert!(theme.check().is_empty());
}
