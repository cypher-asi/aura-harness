use super::*;
use crate::component::Content;
use crate::geom::{Point, Rect};
use crate::kit::button;
use crate::{Component, Event, State};

fn props() -> CopyButtonProps {
    CopyButtonProps {
        key: Key::from("copy"),
        label: Some("Copy".into()),
        done_label: Some("Copied".into()),
        icon: "copy",
        done_icon: "check",
    }
}

#[test]
fn pressing_copies_and_shows_done_for_the_themes_time() {
    let theme = crate::kit::theme::theme();
    let now = Instant::now();
    let mut state = Default::default();
    let cx = Cx::new(now, Rect::new(0.0, 0.0, 8.0, 1.0), &theme);
    let at = Point::new(1.0, 0.5);
    CopyButton::update(&props(), &mut state, &Event::press(at), &cx);
    assert_eq!(
        CopyButton::update(&props(), &mut state, &Event::release(at), &cx),
        Some(Copy)
    );
    let view = CopyButton::view(&props(), &state, &ViewCx::new(now, &theme));
    assert!(view.is(State::Done));
    assert_eq!(view.classes, [button::CLASS, CLASS]);
    let label = &view.children[1].content;
    assert_eq!(label, &Content::Text("Copied".into()));
    let later = CopyButton::view(&props(), &state, &ViewCx::new(now + COPIED, &theme));
    assert!(!later.is(State::Done));
    assert_eq!(later.children[0].content, Content::Icon("copy"));
}
