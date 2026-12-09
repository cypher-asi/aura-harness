use super::*;
use crate::component::Content;
use crate::geom::Rect;
use crate::kit::{button, icon_button};
use crate::layout::MonoMeasure;
use crate::{Frame, State, StyleSheet, Theme};
use std::time::Instant;

const AREA: Rect = Rect::new(0.0, 0.0, 30.0, 10.0);

/// The kit's tokens, with the buttons' rules for the actions and the
/// panel's own.
fn theme() -> Theme {
    let mut sheet = StyleSheet::new();
    sheet.extend(&button::rules());
    sheet.extend(&icon_button::rules());
    sheet.extend(&rules());
    Theme::new("test", crate::kit::theme::tokens(), sheet)
}

fn props() -> PanelProps {
    PanelProps::new("files", "Files").actions(["refresh", "close"])
}

/// The panel's view now with "inside" moved into its body, as an owner
/// fills it.
fn view(props: &PanelProps, state: &PanelState, theme: &Theme) -> Node {
    let cx = ViewCx::new(Instant::now(), theme);
    Panel::view(props, state, &cx).fill_slot([Node::text("inside")])
}

fn frame(props: &PanelProps, state: &PanelState) -> Frame {
    let theme = theme();
    let root = view(props, state, &theme);
    crate::render(&root, &theme, AREA, &MonoMeasure::CELLS)
}

/// Feed `event` with the frame drawn now, as an app does.
fn send(props: &PanelProps, state: &mut PanelState, event: &Event) -> Option<PanelMessage> {
    let theme = theme();
    let frame = frame(props, state);
    let cx = Cx::new(Instant::now(), frame.bounds(&props.key), &theme).with_frame(&frame);
    Panel::update(props, state, event, &cx)
}

fn click(props: &PanelProps, state: &mut PanelState, key: &Key) -> Option<PanelMessage> {
    let at = frame(props, state).bounds(key).center();
    send(props, state, &Event::press(at));
    send(props, state, &Event::release(at))
}

#[test]
fn clicking_an_action_says_which() {
    let props = props();
    let mut state = PanelState::default();
    let close = props.action_key(1);
    assert_eq!(
        click(&props, &mut state, &close),
        Some(PanelMessage::Action(1))
    );
    let refresh = props.action_key(0);
    assert_eq!(
        click(&props, &mut state, &refresh),
        Some(PanelMessage::Action(0))
    );
}

#[test]
fn clicks_elsewhere_and_keys_do_nothing() {
    let props = props();
    let mut state = PanelState::default();
    assert_eq!(click(&props, &mut state, &props.body_key()), None);
    send(&props, &mut state, &Event::Focus(true));
    let enter = Event::key(crate::event::KeyCode::Enter);
    assert_eq!(send(&props, &mut state, &enter), None);
}

#[test]
fn an_action_under_the_pointer_is_hovered() {
    let props = props();
    let mut state = PanelState::default();
    let over = frame(&props, &state).bounds(&props.action_key(0)).center();
    send(&props, &mut state, &Event::PointerMove(over));
    let view = view(&props, &state, &theme());
    let hovered = view.find(&props.action_key(0)).unwrap();
    assert!(hovered.is(State::Hover));
    assert!(!view.find(&props.action_key(1)).unwrap().is(State::Hover));
}

#[test]
fn its_view_names_classes_only() {
    let props = props();
    let view = view(&props, &PanelState::default(), &theme());
    assert_eq!(view.classes, [CLASS]);
    let header = &view.children[0];
    assert_eq!(header.classes, [HEADER]);
    assert_eq!(header.children[0].classes, [TITLE]);
    assert_eq!(header.children[0].content, Content::Text("Files".into()));
    let action = &header.children[2];
    assert_eq!(action.classes, [button::CLASS, icon_button::CLASS]);
    assert_eq!(action.key, Some(Key::from("files/header/1")));
    let body = &view.children[1];
    assert_eq!(body.classes, [BODY]);
    assert_eq!(body.children[0].content, Content::Text("inside".into()));
}

#[test]
fn its_rules_name_only_the_kits_tokens() {
    let own = Theme::new("test", crate::kit::theme::tokens(), rules());
    assert!(own.check().is_empty());
}
