use super::*;
use crate::component::Content;
use crate::event::KeyCode;
use crate::geom::{Point, Rect};
use crate::{State, Theme};
use std::time::Instant;

const BOUNDS: Rect = Rect::new(0.0, 0.0, 20.0, 1.0);
const IN: Point = Point::new(3.0, 0.5);
const OUT: Point = Point::new(3.0, 4.0);

fn theme() -> Theme {
    Theme::new("test", crate::kit::theme::tokens(), rules())
}

fn props() -> ListRowProps {
    ListRowProps {
        icon: Some("file"),
        detail: Some("src/lib.rs".to_string()),
        meta: Some("2m".to_string()),
        ..ListRowProps::new("row", "lib.rs")
    }
}

fn send(props: &ListRowProps, state: &mut Interaction, event: &Event) -> Option<ListRowMessage> {
    let theme = theme();
    let cx = Cx::new(Instant::now(), BOUNDS, &theme);
    ListRow::update(props, state, event, &cx)
}

fn view(props: &ListRowProps, state: &Interaction) -> Node {
    let theme = theme();
    ListRow::view(props, state, &ViewCx::new(Instant::now(), &theme))
}

#[test]
fn a_click_inside_activates_it() {
    let props = props();
    let mut state = Interaction::default();
    send(&props, &mut state, &Event::press(IN));
    let clicked = send(&props, &mut state, &Event::release(IN));
    assert_eq!(clicked, Some(ListRowMessage::Activated));
    send(&props, &mut state, &Event::press(IN));
    assert_eq!(send(&props, &mut state, &Event::release(OUT)), None);
}

#[test]
fn enter_activates_it_while_focused() {
    let props = props();
    let mut state = Interaction::default();
    let enter = Event::key(KeyCode::Enter);
    assert_eq!(send(&props, &mut state, &enter), None);
    send(&props, &mut state, &Event::Focus(true));
    assert_eq!(
        send(&props, &mut state, &enter),
        Some(ListRowMessage::Activated)
    );
}

#[test]
fn a_disabled_row_is_never_activated_nor_hovered() {
    let props = ListRowProps {
        disabled: true,
        ..props()
    };
    let mut state = Interaction::default();
    send(&props, &mut state, &Event::PointerMove(IN));
    send(&props, &mut state, &Event::press(IN));
    assert_eq!(send(&props, &mut state, &Event::release(IN)), None);
    let node = view(&props, &state);
    assert!(node.is(State::Disabled));
    assert!(!node.is(State::Hover));
}

#[test]
fn hover_and_selection_show_as_states() {
    let props = props();
    let mut state = Interaction::default();
    send(&props, &mut state, &Event::PointerMove(IN));
    state.set_selected(true);
    let node = view(&props, &state);
    assert!(node.is(State::Hover));
    assert!(node.is(State::Selected));
    send(&props, &mut state, &Event::PointerMove(OUT));
    assert!(!view(&props, &state).is(State::Hover));
}

#[test]
fn its_view_names_classes_and_states_only() {
    let node = view(&props(), &Interaction::default());
    assert_eq!(node.classes, ["list-row"]);
    let parts: Vec<_> = node.children.iter().map(|c| c.classes.clone()).collect();
    assert_eq!(
        parts,
        [
            ["list-row-icon"],
            ["list-row-name"],
            ["list-row-detail"],
            ["list-row-meta"]
        ]
    );
    assert_eq!(node.children[0].content, Content::Icon("file"));
    let bare = view(&ListRowProps::new("row", "x"), &Interaction::default());
    assert_eq!(bare.children.len(), 1);
    assert_eq!(bare.children[0].classes, ["list-row-name"]);
}

#[test]
fn its_rules_name_only_the_kits_tokens() {
    assert!(theme().check().is_empty());
}
