use super::*;
use crate::behavior::{Align, Side};
use crate::geom::Point;
use crate::layout::MonoMeasure;
use crate::{Frame, State, Theme};
use std::time::{Duration, Instant};

const VIEWPORT: Rect = Rect::new(0.0, 0.0, 40.0, 20.0);
const ANCHOR: Rect = Rect::new(10.0, 5.0, 6.0, 1.0);
const BELOW: Placement = Placement {
    side: Side::Bottom,
    align: Align::Start,
    gap: 0.0,
};
/// Longer than the theme's standard motion
const SETTLED: Duration = Duration::from_millis(500);

fn theme() -> Theme {
    Theme::new("test", crate::kit::theme::tokens(), rules())
}

fn props(open: bool) -> PopupProps {
    PopupProps {
        open,
        ..PopupProps::new("menu", ANCHOR, BELOW, VIEWPORT)
    }
}

/// The popup's view at `now` with "Rename" moved into its card, as an
/// owner fills it.
fn filled(props: &PopupProps, state: &PopupState, now: Instant, theme: &Theme) -> Node {
    Popup::view(props, state, &ViewCx::new(now, theme)).fill_slot([Node::text("Rename")])
}

fn frame(props: &PopupProps, state: &PopupState, now: Instant, theme: &Theme) -> Frame {
    let root = filled(props, state, now, theme);
    crate::render(&root, theme, VIEWPORT, &MonoMeasure::CELLS)
}

/// Feed `event` at `now` with the frame the state shows at `now`.
fn feed(
    props: &PopupProps,
    state: &mut PopupState,
    event: &Event,
    now: Instant,
) -> Option<PopupMessage> {
    let theme = theme();
    let frame = frame(props, state, now, &theme);
    let cx = Cx::new(now, VIEWPORT, &theme).with_frame(&frame);
    Popup::update(props, state, event, &cx)
}

/// A popup opened at `now` and settled, with its card measured.
fn shown(now: Instant) -> PopupState {
    let mut state = PopupState::default();
    feed(&props(true), &mut state, &Event::Tick, now);
    feed(&props(true), &mut state, &Event::Tick, now + SETTLED);
    state
}

fn view(props: &PopupProps, state: &PopupState, now: Instant) -> Node {
    filled(props, state, now, &theme())
}

#[test]
fn it_enters_and_exits_as_its_props_say() {
    let now = Instant::now();
    let mut state = PopupState::default();
    assert_eq!(view(&props(false), &state, now).children.len(), 0);
    feed(&props(true), &mut state, &Event::Tick, now);
    let entering = view(&props(true), &state, now + Duration::from_millis(50));
    let fading = entering.children[0].animated.opacity;
    assert!(fading > 0.0 && fading < 1.0);
    assert!(entering.is(State::Open));
    let open = view(&props(true), &state, now + SETTLED);
    assert!((open.children[0].animated.opacity - 1.0).abs() < f32::EPSILON);
    let later = now + SETTLED;
    feed(&props(false), &mut state, &Event::Tick, later);
    assert!(!state.is_wanted());
    let exiting = view(&props(false), &state, later + Duration::from_millis(50));
    assert_eq!(exiting.children.len(), 1);
    assert!(!exiting.is(State::Open));
    let gone = view(&props(false), &state, later + SETTLED);
    assert!(gone.children.is_empty());
}

#[test]
fn its_card_is_measured_and_placed_beside_the_anchor() {
    let now = Instant::now();
    let state = shown(now);
    // "Rename" inside the card's padding and border
    assert!(state.size.w >= 6.0 && state.size.h >= 1.0);
    let card = &view(&props(true), &state, now + SETTLED).children[0];
    assert_eq!(card.key, Some(props(true).card_key()));
    assert_eq!(card.animated.offset, Point::new(ANCHOR.x, ANCHOR.bottom()));
    let theme = theme();
    let laid = frame(&props(true), &state, now + SETTLED, &theme).bounds(&props(true).card_key());
    assert_eq!(laid.origin(), Point::new(ANCHOR.x, ANCHOR.bottom()));
    assert_eq!(laid.size(), state.size);
}

#[test]
fn it_flips_above_an_anchor_at_the_bottom() {
    let now = Instant::now();
    let low = PopupProps {
        anchor: Rect::new(10.0, 19.0, 6.0, 1.0),
        ..props(true)
    };
    let mut state = PopupState::default();
    feed(&low, &mut state, &Event::Tick, now);
    feed(&low, &mut state, &Event::Tick, now + SETTLED);
    let placed = state.placed(&low);
    assert_eq!(placed.side, Side::Top);
    let card = &view(&low, &state, now + SETTLED).children[0];
    assert_eq!(card.animated.offset, placed.rect.origin());
    assert!(placed.rect.bottom() <= 19.0);
}

#[test]
fn escape_dismisses_it_only_while_it_shows() {
    let now = Instant::now();
    let escape = Event::key(KeyCode::Escape);
    let mut hidden = PopupState::default();
    assert_eq!(feed(&props(false), &mut hidden, &escape, now), None);
    let mut state = shown(now);
    assert_eq!(
        feed(&props(true), &mut state, &escape, now + SETTLED),
        Some(PopupMessage::Dismissed)
    );
}

#[test]
fn a_press_outside_the_card_dismisses_it_and_one_inside_does_not() {
    let now = Instant::now();
    let mut state = shown(now);
    let later = now + SETTLED;
    let inside = Point::new(ANCHOR.x + 1.0, ANCHOR.bottom() + 0.5);
    assert_eq!(
        feed(&props(true), &mut state, &Event::press(inside), later),
        None
    );
    let outside = Point::new(35.0, 15.0);
    assert_eq!(
        feed(&props(true), &mut state, &Event::press(outside), later),
        Some(PopupMessage::Dismissed)
    );
}

#[test]
fn a_press_while_it_opens_unmeasured_does_not_dismiss_it() {
    let now = Instant::now();
    let mut state = PopupState::default();
    let press = Event::press(Point::new(35.0, 15.0));
    let theme = theme();
    let cx = Cx::new(now, VIEWPORT, &theme);
    assert_eq!(Popup::update(&props(true), &mut state, &press, &cx), None);
    assert_eq!(Popup::update(&props(true), &mut state, &press, &cx), None);
    assert!(state.is_wanted());
}

#[test]
fn its_view_names_classes_and_layout_intent_only() {
    let now = Instant::now();
    let state = shown(now);
    let node = view(&props(true), &state, now + SETTLED);
    assert_eq!(node.classes, [CLASS]);
    assert_eq!(node.justify, crate::component::Justify::Start);
    assert_eq!(node.align, crate::component::CrossAlign::Start);
    assert_eq!(node.children[0].classes, [CARD]);
    assert_eq!(
        node.children[0].children[0].content,
        crate::component::Content::Text("Rename".into())
    );
    assert!(theme().check().is_empty());
}
