use super::*;
use crate::geom::{Point, Rect};
use crate::layout::MonoMeasure;
use crate::{Frame, State, StyleSheet, Theme};
use std::time::Duration;

/// Three rows show: the theme's rows are one unit tall.
const AREA: Rect = Rect::new(0.0, 0.0, 20.0, 3.0);
/// Longer than the theme's standard motion
const SETTLED: Duration = Duration::from_millis(500);

fn theme() -> Theme {
    let mut sheet = StyleSheet::new();
    for rules in [crate::kit::list_row::rules, rules] {
        sheet.extend(&rules());
    }
    Theme::new("test", crate::kit::theme::tokens(), sheet)
}

fn props() -> ListProps {
    let rows = (0..10)
        .map(|i| ListRowProps::new("ignored", format!("row {i}")))
        .collect();
    ListProps::new("files", rows)
}

fn frame(props: &ListProps, state: &ListState, now: Instant, theme: &Theme) -> Frame {
    crate::render_component::<List>(
        props,
        state,
        &ViewCx::new(now, theme),
        AREA,
        &MonoMeasure::CELLS,
    )
}

/// `event` at `now`, with the frame of the list as it shows at `now`.
fn send(
    props: &ListProps,
    state: &mut ListState,
    event: &Event,
    now: Instant,
) -> Option<ListMessage> {
    let theme = theme();
    let frame = frame(props, state, now, &theme);
    let cx = Cx::new(now, AREA, &theme).with_frame(&frame);
    List::update(props, state, event, &cx)
}

fn key(props: &ListProps, state: &mut ListState, code: KeyCode) -> Option<ListMessage> {
    send(props, state, &Event::key(code), Instant::now())
}

fn click(props: &ListProps, state: &mut ListState, at: Point, now: Instant) -> Option<ListMessage> {
    send(props, state, &Event::press(at), now);
    send(props, state, &Event::release(at), now)
}

fn wheel(props: &ListProps, state: &mut ListState, at: Point, dy: f32) {
    let event = Event::Wheel {
        at,
        delta: Point::new(0.0, dy),
    };
    send(props, state, &event, Instant::now());
}

fn target(state: &ListState) -> Option<f32> {
    state.scroll.map(|scroll| scroll.target())
}

#[test]
fn keys_move_the_selection_and_scroll_it_into_view() {
    let props = props();
    let mut state = ListState::default();
    assert_eq!(
        key(&props, &mut state, KeyCode::Down),
        Some(ListMessage::Selected(0))
    );
    for _ in 0..5 {
        key(&props, &mut state, KeyCode::Down);
    }
    assert_eq!(state.selected, Some(5));
    assert_eq!(target(&state), Some(3.0));
    assert_eq!(
        key(&props, &mut state, KeyCode::End),
        Some(ListMessage::Selected(9))
    );
    assert_eq!(target(&state), Some(7.0));
    assert_eq!(key(&props, &mut state, KeyCode::Down), None);
    assert_eq!(
        key(&props, &mut state, KeyCode::Home),
        Some(ListMessage::Selected(0))
    );
    assert_eq!(target(&state), Some(0.0));
    assert_eq!(key(&props, &mut state, KeyCode::Up), None);
}

#[test]
fn the_selection_passes_over_disabled_rows() {
    let mut props = props();
    for i in [0, 2] {
        props.rows[i].disabled = true;
    }
    let mut state = ListState::default();
    assert_eq!(
        key(&props, &mut state, KeyCode::Down),
        Some(ListMessage::Selected(1))
    );
    assert_eq!(
        key(&props, &mut state, KeyCode::Down),
        Some(ListMessage::Selected(3))
    );
    assert_eq!(
        key(&props, &mut state, KeyCode::Up),
        Some(ListMessage::Selected(1))
    );
    assert_eq!(key(&props, &mut state, KeyCode::Up), None);
}

#[test]
fn enter_activates_the_selected_row() {
    let props = props();
    let mut state = ListState::default();
    assert_eq!(key(&props, &mut state, KeyCode::Enter), None);
    key(&props, &mut state, KeyCode::Down);
    key(&props, &mut state, KeyCode::Down);
    assert_eq!(
        key(&props, &mut state, KeyCode::Enter),
        Some(ListMessage::Activated(1))
    );
}

#[test]
fn the_wheel_scrolls_within_the_content() {
    let props = props();
    let mut state = ListState::default();
    wheel(&props, &mut state, Point::new(5.0, 1.0), 2.0);
    assert_eq!(target(&state), Some(2.0));
    wheel(&props, &mut state, Point::new(5.0, 1.0), 100.0);
    assert_eq!(target(&state), Some(7.0));
    wheel(&props, &mut state, Point::new(5.0, 9.0), -100.0);
    assert_eq!(target(&state), Some(7.0));
}

#[test]
fn a_click_selects_and_activates_the_row_shown_under_it() {
    let props = props();
    let mut state = ListState::default();
    wheel(&props, &mut state, Point::new(5.0, 1.0), 4.0);
    let later = Instant::now() + SETTLED;
    let clicked = click(&props, &mut state, Point::new(5.0, 0.5), later);
    assert_eq!(clicked, Some(ListMessage::Activated(4)));
    assert_eq!(state.selected, Some(4));
    assert!(state.rows[4].is_selected());
}

#[test]
fn rows_scrolled_out_of_view_take_no_clicks() {
    let props = props();
    let mut state = ListState::default();
    let now = Instant::now();
    assert_eq!(click(&props, &mut state, Point::new(5.0, 5.5), now), None);
    wheel(&props, &mut state, Point::new(5.0, 1.0), 4.0);
    let later = now + SETTLED;
    assert_eq!(
        click(&props, &mut state, Point::new(5.0, -3.5), later),
        None
    );
    assert_eq!(state.selected, None);
}

#[test]
fn the_pointer_hovers_the_row_under_it() {
    let props = props();
    let mut state = ListState::default();
    let now = Instant::now();
    send(
        &props,
        &mut state,
        &Event::PointerMove(Point::new(5.0, 1.5)),
        now,
    );
    assert!(state.rows[1].is_hovered());
    send(&props, &mut state, &Event::PointerLeave, now);
    assert!(state.rows.iter().all(|row| !row.is_hovered()));
}

#[test]
fn its_view_clips_and_moves_the_rows_by_the_offset() {
    let props = props();
    let mut state = ListState::default();
    key(&props, &mut state, KeyCode::End);
    let theme = theme();
    let later = Instant::now() + SETTLED;
    let node = List::view(&props, &state, &ViewCx::new(later, &theme));
    assert_eq!(node.classes, [CLASS]);
    assert!(node.clip);
    let rows = &node.children[0];
    assert_eq!(rows.classes, [ROWS]);
    assert_eq!(rows.animated.offset, Point::new(0.0, -7.0));
    assert_eq!(rows.children.len(), 10);
    assert_eq!(rows.children[3].key, Some(Key::new("files/3")));
    let selected: Vec<_> = rows
        .children
        .iter()
        .map(|r| r.is(State::Selected))
        .collect();
    assert_eq!(selected.iter().filter(|s| **s).count(), 1);
    assert!(rows.children[9].is(State::Selected));
    assert!(rows.children[9].has_class(crate::kit::list_row::CLASS));
}

#[test]
fn its_rules_name_only_the_kits_tokens() {
    assert!(theme().check().is_empty());
}
