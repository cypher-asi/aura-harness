use super::*;
use crate::component::{Content, Extended};
use crate::geom::Point;
use crate::kit::popup::PopupState;
use crate::style::{StyleSheet, TokenValue, Tokens};
use crate::{Component, State, Theme};

type TooltipState = Extended<PopupState, Hover>;

const VIEWPORT: Rect = Rect::new(0.0, 0.0, 40.0, 20.0);
const ANCHOR: Rect = Rect::new(10.0, 5.0, 4.0, 1.0);
const ON: Point = Point::new(11.0, 5.5);
const OFF: Point = Point::new(30.0, 15.0);

fn theme() -> Theme {
    let mut sheet = crate::kit::popup::rules();
    sheet.extend(&rules());
    Theme::new("test", crate::kit::theme::tokens(), sheet)
}

fn props() -> TooltipProps {
    TooltipProps::new("tip", ANCHOR, VIEWPORT, "Copy the path")
}

fn feed(state: &mut TooltipState, event: &Event, now: Instant, theme: &Theme) {
    let cx = Cx::new(now, VIEWPORT, theme);
    Tooltip::update(&props(), state, event, &cx);
}

#[test]
fn it_shows_only_after_the_pointer_rests_for_the_themes_delay() {
    let theme = theme();
    let now = Instant::now();
    let mut state = TooltipState::default();
    feed(&mut state, &Event::PointerMove(ON), now, &theme);
    assert_eq!(state.extra.since, Some(now));
    assert!(!state.base.is_wanted());
    let early = now + DELAY - Duration::from_millis(1);
    feed(&mut state, &Event::PointerMove(ON), early, &theme);
    feed(&mut state, &Event::Tick, early, &theme);
    assert_eq!(state.extra.since, Some(now));
    assert!(!state.base.is_wanted());
    feed(&mut state, &Event::Tick, now + DELAY, &theme);
    assert!(state.base.is_wanted());
}

#[test]
fn its_delay_comes_from_the_theme() {
    let short = Duration::from_millis(100);
    let tokens = Tokens::new().with(DURATION_TOOLTIP_DELAY, TokenValue::Duration(short));
    let theme = theme().extend("short", &tokens, &StyleSheet::new());
    let now = Instant::now();
    let mut state = TooltipState::default();
    feed(&mut state, &Event::PointerMove(ON), now, &theme);
    feed(&mut state, &Event::Tick, now + short, &theme);
    assert!(state.base.is_wanted());
}

#[test]
fn it_hides_when_the_pointer_leaves_the_anchor() {
    let theme = theme();
    let now = Instant::now();
    let shown = now + DELAY;
    let mut state = TooltipState::default();
    feed(&mut state, &Event::PointerMove(ON), now, &theme);
    feed(&mut state, &Event::Tick, shown, &theme);
    feed(&mut state, &Event::PointerMove(OFF), shown, &theme);
    assert_eq!(state.extra.since, None);
    assert!(!state.base.is_wanted());
    feed(&mut state, &Event::PointerMove(ON), shown, &theme);
    feed(&mut state, &Event::PointerLeave, shown + DELAY, &theme);
    assert!(!state.base.is_wanted());
}

#[test]
fn escape_hides_it_at_once() {
    let theme = theme();
    let now = Instant::now();
    let mut state = TooltipState::default();
    feed(&mut state, &Event::PointerMove(ON), now, &theme);
    feed(&mut state, &Event::Tick, now + DELAY, &theme);
    let escape = Event::key(KeyCode::Escape);
    let cx = Cx::new(now + DELAY, VIEWPORT, &theme);
    assert_eq!(Tooltip::update(&props(), &mut state, &escape, &cx), None);
    assert!(!state.base.is_wanted());
}

#[test]
fn it_is_a_popup_with_the_tooltip_class() {
    let theme = theme();
    let now = Instant::now();
    let mut state = TooltipState::default();
    feed(&mut state, &Event::PointerMove(ON), now, &theme);
    feed(&mut state, &Event::Tick, now + DELAY, &theme);
    let later = now + DELAY + Duration::from_secs(1);
    let view = Tooltip::view(&props(), &state, &ViewCx::new(later, &theme));
    assert_eq!(view.classes, ["popup", "tooltip"]);
    assert!(view.is(State::Open));
    let card = &view.children[0];
    assert_eq!(card.classes, ["popup-card"]);
    assert_eq!(card.variants, ["tooltip"]);
    assert_eq!(
        card.children[0].content,
        Content::Text("Copy the path".into())
    );
    assert!(theme.check().is_empty());
}
