use super::*;
use crate::geom::{Point, Rect};
use crate::kit::button;
use crate::{Component, Event, State, Theme};

#[test]
fn it_is_a_button_with_the_icon_button_class() {
    let theme = Theme::default();
    let now = Instant::now();
    let props = IconButtonProps::new("close", "close");
    let mut state = Default::default();
    let cx = Cx::new(now, Rect::new(0.0, 0.0, 2.0, 2.0), &theme);
    let at = Point::new(1.0, 1.0);
    IconButton::update(&props, &mut state, &Event::press(at), &cx);
    let pressed = IconButton::update(&props, &mut state, &Event::release(at), &cx);
    assert_eq!(pressed, Some(ButtonMessage::Pressed));
    let view = IconButton::view(&props, &state, &ViewCx::new(now, &theme));
    assert_eq!(view.classes, [button::CLASS, CLASS]);
    assert!(view.variants.contains(&button::ICON_ONLY));
    assert!(view.is(State::Hover));
}
