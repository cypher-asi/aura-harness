//! Composition as in React: a parent forwards events to a keyed child at
//! its bounds from the last frame, and an owner moves children into a
//! component's slot. Keys and walks besides.

use std::time::Instant;
use zui::behavior::{Activated, Interaction};
use zui::component::{Cursor, Cx, ViewCx};
use zui::geom::{Point, Rect};
use zui::layout::MonoMeasure;
use zui::{render, Component, Event, Key, Keyed, Node, State, Theme};

/// A keyed button.
struct Tap;

struct TapProps {
    key: Key,
}

impl Keyed for TapProps {
    fn key(&self) -> &Key {
        &self.key
    }
}

impl Component for Tap {
    type Props = TapProps;
    type State = Interaction;
    type Message = Activated;

    fn update(_: &TapProps, state: &mut Interaction, event: &Event, cx: &Cx) -> Option<Activated> {
        state.handle(event, cx.bounds)
    }

    fn view(props: &TapProps, state: &Interaction, _: &ViewCx<'_>) -> Node {
        Node::text("tap")
            .key(&props.key)
            .states(state.states())
            .hit(Cursor::Pointer)
    }
}

/// A card: a title over whatever its owner puts in its slot.
fn card() -> Node {
    Node::column()
        .key("card")
        .child(Node::text("title"))
        .child(Node::column().key("card/body").slot())
}

#[test]
fn a_parent_forwards_an_event_to_a_child_at_the_childs_bounds() {
    let theme = Theme::default();
    let now = Instant::now();
    let tap = TapProps {
        key: Key::new("row/tap"),
    };
    let mut state = Interaction::default();
    let root = Node::row().child(Node::text("label ")).child(Tap::view(
        &tap,
        &state,
        &ViewCx::new(now, &theme),
    ));
    let frame = render(
        &root,
        &theme,
        Rect::new(0.0, 0.0, 20.0, 1.0),
        &MonoMeasure::CELLS,
    );
    let cx = Cx::new(now, frame.bounds(&Key::new("row")), &theme).with_frame(&frame);

    let on_tap = Point::new(7.0, 0.5);
    cx.forward::<Tap>(&tap, &mut state, &Event::press(on_tap));
    let released = cx.forward::<Tap>(&tap, &mut state, &Event::release(on_tap));
    assert_eq!(
        released,
        Some(Activated::Pointer),
        "the press and release were on it"
    );

    let on_label = Point::new(1.0, 0.5);
    cx.forward::<Tap>(&tap, &mut state, &Event::press(on_label));
    let missed = cx.forward::<Tap>(&tap, &mut state, &Event::release(on_label));
    assert_eq!(missed, None, "the label is outside the child's bounds");
    assert!(!Tap::view(&tap, &state, &ViewCx::new(now, &theme)).is(State::Pressed));
}

#[test]
fn an_owner_moves_children_into_the_slot() {
    let filled = card().fill_slot([Node::text("one"), Node::text("two")]);
    let body = filled
        .find(&Key::new("card/body"))
        .map(|body| body.children.len());
    assert_eq!(body, Some(2));
    assert!(
        filled.walk().all(|node| !node.slot),
        "a filled slot is spent"
    );
}

#[test]
fn a_second_fill_goes_to_the_next_slot_and_a_tree_without_one_drops_it() {
    let two = Node::row()
        .child(Node::column().key("a").slot())
        .child(Node::column().key("b").slot())
        .fill_slot([Node::text("first")])
        .fill_slot([Node::text("second")]);
    let text = |key: &str| two.find(&Key::new(key)).map(|n| n.children.len());
    assert_eq!((text("a"), text("b")), (Some(1), Some(1)));

    let closed = Node::column().key("fold").fill_slot([Node::text("body")]);
    assert!(closed.children.is_empty());
}

#[test]
fn a_walk_is_depth_first_each_node_before_its_children() {
    let tree = Node::column()
        .key("1")
        .child(Node::row().key("2").child(Node::text("x").key("3")))
        .child(Node::text("y").key("4"));
    let keys: Vec<&str> = tree
        .walk()
        .filter_map(|node| node.key.as_ref().map(Key::as_str))
        .collect();
    assert_eq!(keys, ["1", "2", "3", "4"]);
}

#[test]
fn keys_compare_by_their_text_however_they_were_made() {
    let parent = Key::new("row");
    assert_eq!(parent.child(3), Key::from("row/3"));
    assert_eq!(Key::from(String::from("row")), parent);
    assert_eq!(Key::from(&parent).as_str(), "row");
}
