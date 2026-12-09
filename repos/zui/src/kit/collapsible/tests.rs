use super::*;
use crate::component::Content;
use crate::geom::{Point, Rect};
use crate::layout::MonoMeasure;
use crate::{Frame, State, Theme};
use std::time::{Duration, Instant};

const AREA: Rect = Rect::new(0.0, 0.0, 20.0, 10.0);
/// Longer than the theme's fold
const SETTLED: Duration = Duration::from_millis(500);

fn theme() -> Theme {
    Theme::new("test", crate::kit::theme::tokens(), rules())
}

fn props() -> CollapsibleProps {
    CollapsibleProps::new("fold", "Details")
}

/// The view at `now` with "inside" moved into its body, as an owner
/// fills it.
fn filled(props: &CollapsibleProps, state: &CollapsibleState, now: Instant, theme: &Theme) -> Node {
    Collapsible::view(props, state, &ViewCx::new(now, theme)).fill_slot([Node::text("inside")])
}

fn frame(props: &CollapsibleProps, state: &CollapsibleState, now: Instant, theme: &Theme) -> Frame {
    let root = filled(props, state, now, theme);
    crate::render(&root, theme, AREA, &MonoMeasure::CELLS)
}

fn click_at(
    props: &CollapsibleProps,
    state: &mut CollapsibleState,
    at: Point,
    now: Instant,
) -> Option<CollapsibleMessage> {
    let theme = theme();
    let frame = frame(props, state, now, &theme);
    let cx = Cx::new(now, AREA, &theme).with_frame(&frame);
    Collapsible::update(props, state, &Event::press(at), &cx);
    Collapsible::update(props, state, &Event::release(at), &cx)
}

fn click_header(
    props: &CollapsibleProps,
    state: &mut CollapsibleState,
    now: Instant,
) -> Option<CollapsibleMessage> {
    let theme = theme();
    let at = frame(props, state, now, &theme)
        .bounds(&props.header_key())
        .center();
    click_at(props, state, at, now)
}

fn view(props: &CollapsibleProps, state: &CollapsibleState, now: Instant) -> Node {
    filled(props, state, now, &theme())
}

#[test]
fn clicking_the_header_opens_and_closes_it() {
    let props = props();
    let mut state = CollapsibleState::default();
    let now = Instant::now();
    let opened = click_header(&props, &mut state, now);
    assert_eq!(opened, Some(CollapsibleMessage::Toggled(true)));
    let later = now + SETTLED;
    let closed = click_header(&props, &mut state, later);
    assert_eq!(closed, Some(CollapsibleMessage::Toggled(false)));
}

#[test]
fn a_click_on_the_body_does_not_toggle_it() {
    let props = CollapsibleProps {
        open: true,
        ..props()
    };
    let mut state = CollapsibleState::default();
    let now = Instant::now();
    let theme = theme();
    let body = frame(&props, &state, now, &theme).bounds(&props.body_key());
    assert_eq!(click_at(&props, &mut state, body.center(), now), None);
    assert!(state.is_open(false));
}

#[test]
fn the_body_is_revealed_while_folding_and_left_out_once_closed() {
    let props = props();
    let mut state = CollapsibleState::default();
    let now = Instant::now();
    let closed = view(&props, &state, now);
    assert_eq!(closed.children.len(), 1);
    assert!(!closed.is(State::Open));
    click_header(&props, &mut state, now);
    let folding = view(&props, &state, now + Duration::from_millis(50));
    let reveal = folding
        .find(&props.body_key())
        .and_then(|body| body.animated.reveal);
    assert!(reveal.is_some_and(|f| f > 0.0 && f < 1.0));
    let open = view(&props, &state, now + SETTLED);
    assert!(open.is(State::Open));
    let body = open.find(&props.body_key());
    assert!(body.is_some_and(|b| b.animated.reveal.is_none()));
    click_header(&props, &mut state, now + SETTLED);
    let shut = view(&props, &state, now + SETTLED * 2);
    assert!(shut.find(&props.body_key()).is_none());
}

#[test]
fn its_view_names_classes_and_states_only() {
    let props = CollapsibleProps {
        open: true,
        ..props()
    };
    let state = CollapsibleState::default();
    let open = view(&props, &state, Instant::now());
    assert_eq!(open.classes, [CLASS]);
    let header = &open.children[0];
    assert_eq!(header.classes, [HEADER]);
    assert_eq!(header.children[0].content, Content::Icon("fold-open"));
    assert_eq!(open.children[1].classes, [BODY]);
    let inside = &open.children[1].children[0].content;
    assert_eq!(inside, &Content::Text("inside".into()));
    let closed = view(&CollapsibleProps::default(), &state, Instant::now());
    let icon = &closed.children[0].children[0].content;
    assert_eq!(icon, &Content::Icon("fold-closed"));
}

#[test]
fn its_rules_name_only_the_kits_tokens() {
    assert!(theme().check().is_empty());
}
