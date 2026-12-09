use super::*;
use crate::component::Sizing;
use crate::geom::Point;
use crate::layout::MonoMeasure;
use crate::{Frame, State, Theme};
use std::time::{Duration, Instant};

const AREA: Rect = Rect::new(0.0, 0.0, 20.0, 1.0);
/// Longer than the theme's slide
const SETTLED: Duration = Duration::from_millis(500);
const MID: Duration = Duration::from_millis(50);

fn theme() -> Theme {
    Theme::new("test", crate::kit::theme::tokens(), rules())
}

fn props() -> TabsProps {
    TabsProps::new("tabs", ["One", "Two", "Three"])
}

fn frame(props: &TabsProps, state: &TabsState, now: Instant) -> Frame {
    let theme = theme();
    let cx = ViewCx::new(now, &theme);
    crate::render_component::<Tabs>(props, state, &cx, AREA, &MonoMeasure::CELLS)
}

/// Feed `event` with the frame drawn at `now`, as an app does.
fn send(
    props: &TabsProps,
    state: &mut TabsState,
    event: &Event,
    now: Instant,
) -> Option<TabsMessage> {
    let theme = theme();
    let frame = frame(props, state, now);
    let cx = Cx::new(now, frame.bounds(&props.key), &theme).with_frame(&frame);
    Tabs::update(props, state, event, &cx)
}

fn click(
    props: &TabsProps,
    state: &mut TabsState,
    index: usize,
    now: Instant,
) -> Option<TabsMessage> {
    let at = frame(props, state, now)
        .bounds(&props.tab_key(index))
        .center();
    send(props, state, &Event::press(at), now);
    send(props, state, &Event::release(at), now)
}

fn view(props: &TabsProps, state: &TabsState, now: Instant) -> Node {
    let theme = theme();
    Tabs::view(props, state, &ViewCx::new(now, &theme))
}

fn near(a: Rect, b: Rect) -> bool {
    let close = |x: f32, y: f32| (x - y).abs() < 1e-4;
    close(a.x, b.x) && close(a.y, b.y) && close(a.w, b.w) && close(a.h, b.h)
}

#[test]
fn a_click_selects_a_tab_once() {
    let props = props();
    let mut state = TabsState::default();
    let now = Instant::now();
    assert_eq!(
        click(&props, &mut state, 1, now),
        Some(TabsMessage::Selected(1))
    );
    assert_eq!(state.shown(0), 1);
    assert_eq!(click(&props, &mut state, 1, now), None);
}

#[test]
fn left_and_right_move_only_while_focused_and_stop_at_the_ends() {
    let props = props();
    let mut state = TabsState::default();
    let now = Instant::now();
    let right = Event::key(KeyCode::Right);
    let left = Event::key(KeyCode::Left);
    assert_eq!(send(&props, &mut state, &right, now), None);
    send(&props, &mut state, &Event::Focus(true), now);
    assert_eq!(send(&props, &mut state, &left, now), None);
    assert_eq!(
        send(&props, &mut state, &right, now),
        Some(TabsMessage::Selected(1))
    );
    assert_eq!(
        send(&props, &mut state, &right, now),
        Some(TabsMessage::Selected(2))
    );
    assert_eq!(send(&props, &mut state, &right, now), None);
    assert_eq!(
        send(&props, &mut state, &left, now),
        Some(TabsMessage::Selected(1))
    );
}

#[test]
fn the_indicator_slides_to_the_selected_tab() {
    let props = props();
    let mut state = TabsState::default();
    let now = Instant::now();
    send(&props, &mut state, &Event::Tick, now);
    let first = frame(&props, &state, now).bounds(&props.tab_key(0));
    assert_eq!(state.indicator.map(|s| s.value(now)), Some(first));
    click(&props, &mut state, 2, now);
    let third = frame(&props, &state, now).bounds(&props.tab_key(2));
    let slide = state.indicator.unwrap();
    assert_eq!(slide.target(), third);
    let mid = slide.value(now + MID);
    assert!(mid.x > first.x && mid.x < third.x);
    assert_eq!(slide.value(now + SETTLED), third);
}

#[test]
fn a_new_selection_mid_flight_sends_it_on_without_a_jump() {
    let props = props();
    let mut state = TabsState::default();
    let now = Instant::now();
    send(&props, &mut state, &Event::Tick, now);
    click(&props, &mut state, 2, now);
    let before = state.indicator.unwrap().value(now + MID);
    click(&props, &mut state, 1, now + MID);
    let slide = state.indicator.unwrap();
    assert!(near(slide.value(now + MID), before));
    let second = frame(&props, &state, now).bounds(&props.tab_key(1));
    assert_eq!(slide.target(), second);
    assert!(slide.running(now + MID * 2));
}

#[test]
fn the_painted_indicator_covers_the_shown_tab() {
    let props = props();
    let mut state = TabsState::default();
    let now = Instant::now();
    send(&props, &mut state, &Event::Tick, now);
    click(&props, &mut state, 1, now);
    let settled = frame(&props, &state, now + SETTLED);
    let tab = settled.bounds(&props.tab_key(1));
    assert!(near(settled.bounds(&props.indicator_key()), tab));
    let indicator = view(&props, &state, now + SETTLED);
    let indicator = indicator.find(&props.indicator_key()).unwrap();
    assert_eq!(indicator.animated.offset, Point::new(tab.x - AREA.x, 0.0));
    assert!(matches!(indicator.width, Sizing::Share(f) if (f - tab.w / AREA.w).abs() < 1e-6));
}

#[test]
fn its_view_names_classes_and_states_only() {
    let props = props();
    let mut state = TabsState::default();
    let now = Instant::now();
    let before = view(&props, &state, now);
    assert_eq!(before.classes, ["tabs"]);
    assert_eq!(before.children.len(), 1);
    let over = frame(&props, &state, now)
        .bounds(&props.tab_key(2))
        .center();
    send(&props, &mut state, &Event::PointerMove(over), now);
    let shown = view(&props, &state, now);
    let indicator = &shown.children[0];
    assert_eq!(indicator.classes, ["tab-indicator"]);
    let tabs = &shown.children[1].children;
    assert!(tabs.iter().all(|tab| tab.classes == ["tab"]));
    assert!(tabs[0].is(State::Selected) && !tabs[0].is(State::Hover));
    assert!(tabs[2].is(State::Hover) && !tabs[2].is(State::Selected));
}

#[test]
fn its_rules_name_only_the_kits_tokens() {
    assert!(theme().check().is_empty());
}

mod accent {
    use super::super::{AccentSpan, TabsAccent, ACCENT_SWIPE};
    use std::time::{Duration, Instant};

    const fn ms(millis: u64) -> Duration {
        Duration::from_millis(millis)
    }

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    fn swiping(from: usize, to: usize, t0: Instant) -> TabsAccent {
        let mut accent = TabsAccent::rest(from);
        accent.retarget(to, t0);
        accent
    }

    #[test]
    fn at_rest_the_accent_covers_its_tab_alone() {
        let span = AccentSpan::on(2);
        assert_eq!(span.cover(2), Some((0.0, 1.0)));
        assert_eq!(span.cover(1), None, "touching its left edge lights nothing");
        assert_eq!(span.cover(3), None, "nor its right edge");
    }

    #[test]
    fn a_swipe_starts_on_the_old_tab_and_ends_on_the_new_one() {
        let t0 = Instant::now();
        let accent = swiping(0, 1, t0);
        assert_eq!(accent.span(t0), AccentSpan::on(0), "the start");
        assert!(accent.moving(t0));
        assert_eq!(accent.span(t0 + ACCENT_SWIPE), AccentSpan::on(1), "the end");
        assert!(!accent.moving(t0 + ACCENT_SWIPE));
        assert_eq!(accent.span(t0 + ms(400)), AccentSpan::on(1), "and it stays");
    }

    #[test]
    fn midway_the_old_tab_drains_toward_the_new_one_as_it_fills() {
        let t0 = Instant::now();
        let span = swiping(0, 1, t0).span(t0 + ms(40));
        let (old_from, old_to) = span.cover(0).expect("the old tab still lit");
        let (new_from, new_to) = span.cover(1).expect("the new tab lit");
        assert!(
            old_from > 0.0,
            "drained from the side away from the new tab"
        );
        assert!(close(old_to, 1.0), "lit up to the new tab");
        assert!(close(new_from, 0.0), "filled from the near side");
        assert!(new_to < 1.0);
        assert!(close(1.0 - old_from + new_to, 1.0), "one tab long, no gap");
        let left = swiping(3, 2, t0).span(t0 + ms(50));
        let (from, to) = left.cover(2).expect("lit");
        assert!(
            from > 0.0 && close(to, 1.0),
            "swiping left fills from the right"
        );
    }

    #[test]
    fn the_accent_eases_out_and_never_lights_two_whole_tabs() {
        let t0 = Instant::now();
        let accent = swiping(0, 2, t0);
        assert!(
            accent.span(t0 + ms(50)).start > 1.2,
            "most of the way by a third"
        );
        let mut last = 0.0;
        for step in 0..=30 {
            let span = accent.span(t0 + ms(step * 5));
            assert!(close(span.end - span.start, 1.0), "step {step}: {span:?}");
            assert!(span.start >= last, "never back");
            last = span.start;
            let whole = (0..4)
                .filter(|&i| span.cover(i) == Some((0.0, 1.0)))
                .count();
            assert!(whole <= 1, "step {step}: {span:?}");
        }
    }

    #[test]
    fn an_interrupted_swipe_goes_on_from_where_it_is() {
        let t0 = Instant::now();
        let mut accent = swiping(0, 2, t0);
        let midway = t0 + ms(30);
        let before = accent.span(midway);
        accent.retarget(1, midway);
        assert_eq!(accent.span(midway), before, "no jump on the second click");
        assert_eq!(accent.target(), 1);
        assert_eq!(accent.span(midway + ACCENT_SWIPE), AccentSpan::on(1));
        let later = midway + ms(20);
        let going = accent.span(later);
        accent.retarget(1, later);
        assert_eq!(
            accent.span(later),
            going,
            "showing its target keeps it going"
        );
    }

    #[test]
    fn a_settled_swipe_rests_at_once() {
        let t0 = Instant::now();
        let mut accent = swiping(0, 3, t0);
        accent.settle();
        assert_eq!(accent.span(t0), AccentSpan::on(3));
        assert!(!accent.moving(t0));
    }
}
