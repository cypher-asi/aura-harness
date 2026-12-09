use super::*;
use crate::geom::{Point, Rect};
use crate::State;
use std::time::Instant;

const BOUNDS: Rect = Rect::new(0.0, 0.0, 6.0, 1.0);
const IN: Point = Point::new(1.0, 0.5);

fn click(props: &ButtonProps, state: &mut Interaction) -> Option<ButtonMessage> {
    let theme = crate::Theme::default();
    let cx = Cx::new(Instant::now(), BOUNDS, &theme);
    Button::update(props, state, &Event::press(IN), &cx);
    Button::update(props, state, &Event::release(IN), &cx)
}

#[test]
fn a_click_presses_it() {
    let props = ButtonProps::label("ok", "OK");
    let mut state = Interaction::default();
    assert_eq!(click(&props, &mut state), Some(ButtonMessage::Pressed));
}

#[test]
fn a_disabled_button_is_never_pressed() {
    let props = ButtonProps {
        disabled: true,
        ..ButtonProps::label("ok", "OK")
    };
    let mut state = Interaction::default();
    assert_eq!(click(&props, &mut state), None);
    let theme = crate::Theme::default();
    let view = Button::view(&props, &state, &ViewCx::new(Instant::now(), &theme));
    assert!(view.is(State::Disabled));
}

#[test]
fn its_view_names_classes_and_states_only() {
    let props = ButtonProps {
        icon: Some("copy"),
        size: ButtonSize::Large,
        ..ButtonProps::label("copy", "Copy")
    };
    let mut state = Interaction::default();
    let theme = crate::Theme::default();
    let cx = Cx::new(Instant::now(), BOUNDS, &theme);
    Button::update(&props, &mut state, &Event::PointerMove(IN), &cx);
    let view = Button::view(&props, &state, &ViewCx::new(cx.now, &theme));
    assert_eq!(view.classes, ["button"]);
    assert_eq!(view.variants, ["large"]);
    assert!(view.is(State::Hover));
    assert_eq!(view.children.len(), 2);
    let icon_only = Button::view(
        &ButtonProps::icon("x", "close"),
        &state,
        &ViewCx::new(cx.now, &theme),
    );
    assert!(icon_only.variants.contains(&"icon"));
}
