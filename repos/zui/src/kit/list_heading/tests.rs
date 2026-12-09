use super::*;
use crate::component::Content;
use crate::event::KeyCode;
use crate::geom::{Point, Rect};
use crate::layout::MonoMeasure;
use crate::{Frame, State, StyleSheet, Theme};
use std::time::Instant;

const AREA: Rect = Rect::new(0.0, 0.0, 30.0, 1.0);
const ON_LABEL: Point = Point::new(4.0, 0.5);

fn theme() -> Theme {
    let mut sheet = StyleSheet::new();
    for rules in [
        crate::kit::button::rules,
        crate::kit::icon_button::rules,
        rules,
    ] {
        sheet.extend(&rules());
    }
    Theme::new("test", crate::kit::theme::tokens(), sheet)
}

fn props() -> ListHeadingProps {
    ListHeadingProps {
        count: Some("3".to_string()),
        foldable: true,
        open: true,
        action: Some("add"),
        ..ListHeadingProps::new("sessions", "Sessions")
    }
}

fn frame(props: &ListHeadingProps, state: &ListHeadingState, theme: &Theme) -> Frame {
    crate::render_component::<ListHeading>(
        props,
        state,
        &ViewCx::new(Instant::now(), theme),
        AREA,
        &MonoMeasure::CELLS,
    )
}

fn click(
    props: &ListHeadingProps,
    state: &mut ListHeadingState,
    at: Point,
) -> Option<ListHeadingMessage> {
    let theme = theme();
    let frame = frame(props, state, &theme);
    let cx = Cx::new(Instant::now(), AREA, &theme).with_frame(&frame);
    ListHeading::update(props, state, &Event::press(at), &cx);
    ListHeading::update(props, state, &Event::release(at), &cx)
}

fn action_center(props: &ListHeadingProps, state: &ListHeadingState) -> Point {
    let theme = theme();
    frame(props, state, &theme)
        .bounds(&props.action_key())
        .center()
}

fn view(props: &ListHeadingProps, state: &ListHeadingState) -> Node {
    let theme = theme();
    ListHeading::view(props, state, &ViewCx::new(Instant::now(), &theme))
}

#[test]
fn a_click_on_a_foldable_heading_toggles_it() {
    let props = props();
    let mut state = ListHeadingState::default();
    let toggled = click(&props, &mut state, ON_LABEL);
    assert_eq!(toggled, Some(ListHeadingMessage::Toggled));
}

#[test]
fn a_heading_that_does_not_fold_is_never_toggled() {
    let props = ListHeadingProps {
        foldable: false,
        ..props()
    };
    let mut state = ListHeadingState::default();
    assert_eq!(click(&props, &mut state, ON_LABEL), None);
    let node = view(&props, &state);
    assert!(node.hit.is_none());
    assert!(!node.is(State::Open));
}

#[test]
fn enter_toggles_it_while_focused() {
    let props = props();
    let mut state = ListHeadingState::default();
    let theme = theme();
    let cx = Cx::new(Instant::now(), AREA, &theme);
    ListHeading::update(&props, &mut state, &Event::Focus(true), &cx);
    let toggled = ListHeading::update(&props, &mut state, &Event::key(KeyCode::Enter), &cx);
    assert_eq!(toggled, Some(ListHeadingMessage::Toggled));
}

#[test]
fn a_click_on_the_action_is_the_action_and_does_not_toggle() {
    let props = props();
    let mut state = ListHeadingState::default();
    let at = action_center(&props, &state);
    assert!(AREA.contains(at));
    assert_eq!(
        click(&props, &mut state, at),
        Some(ListHeadingMessage::Action)
    );
    assert!(!state.heading.is_pressed());
    assert!(!state.heading.is_hovered());
}

#[test]
fn the_label_is_shown_in_capitals_by_its_style() {
    let props = props();
    let state = ListHeadingState::default();
    let theme = theme();
    let frame = frame(&props, &state, &theme);
    let texts = frame.list.texts();
    assert!(texts.contains(&"SESSIONS"));
    assert!(texts.contains(&"3"));
    let label = view(&props, &state)
        .walk()
        .find(|n| n.has_class("list-heading-label"))
        .map(|n| n.content.clone());
    assert_eq!(label, Some(Content::Text("Sessions".to_string())));
}

#[test]
fn its_view_names_classes_and_states_only() {
    let props = props();
    let node = view(&props, &ListHeadingState::default());
    assert_eq!(node.classes, ["list-heading"]);
    assert!(node.is(State::Open));
    assert_eq!(node.children[0].classes, ["list-heading-chevron"]);
    assert_eq!(node.children[0].content, Content::Icon("fold-open"));
    assert_eq!(node.children[1].classes, ["list-heading-label"]);
    assert_eq!(node.children[2].classes, ["list-heading-count"]);
    let action = node.find(&props.action_key());
    assert!(action.is_some_and(|a| a.has_class("icon-button")));
    let closed = view(
        &ListHeadingProps {
            open: false,
            ..props
        },
        &ListHeadingState::default(),
    );
    assert_eq!(closed.children[0].content, Content::Icon("fold-closed"));
    let bare = view(
        &ListHeadingProps::new("h", "Files"),
        &ListHeadingState::default(),
    );
    assert_eq!(bare.children.len(), 1);
}

#[test]
fn its_rules_name_only_the_kits_tokens() {
    assert!(theme().check().is_empty());
}

#[test]
fn the_count_is_secondary_terminal_text() {
    use crate::style::token::{COLOR_TEXT_MUTED, TYPE_CODE};
    use crate::style::{ComputedStyle, TextStyle};
    let theme = theme();
    let count = theme.resolve(
        &["list-heading-count"],
        &[],
        crate::StateSet::EMPTY,
        &ComputedStyle::default(),
    );
    assert_eq!(Some(count.type_style), theme.token::<TextStyle>(TYPE_CODE));
    assert_eq!(Some(count.text), theme.token(COLOR_TEXT_MUTED));
}
