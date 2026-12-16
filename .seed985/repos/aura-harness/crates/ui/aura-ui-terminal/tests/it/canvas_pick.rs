//! The workflow canvas's picker (`canvas/pick.rs`): how near a pin, a
//! wire or a node the pointer must be to grab, hover or drop on it, at
//! every zoom, and which target wins where they overlap.

// Test helpers fail the test when the setup they build is missing.
#![allow(clippy::expect_used)]

use aura_ui_terminal::canvas::{
    AgentStep, Edge, Editor, Gesture, Graph, Hit, Index, Node, NodeKind, Trigger, View,
};
use ratatui::layout::Rect;

const ZOOMS: [f32; 4] = [0.25, 0.5, 1.0, 2.0];
/// The screen cell every view below puts its canvas point in the middle of.
const CENTRE: (u16, u16) = (100, 30);

fn agent(id: &str, at: (u16, u16)) -> Node {
    Node {
        id: id.to_string(),
        kind: NodeKind::Agent(AgentStep {
            definition: "reviewer".to_string(),
            ..AgentStep::default()
        }),
        at,
    }
}

fn edge(from: &str, to: &str) -> Edge {
    Edge {
        from: from.to_string(),
        to: to.to_string(),
    }
}

/// The ignition at (2, 2), `a` at (40, 20) and `b` at (160, 40), `a`
/// joined to `b`. The wire leaves `a`'s out-pin at (64, 22.5), runs across
/// row 22 to column 111, down to row 42 and across into `b`'s in-pin at
/// (160, 42.5).
fn graph() -> Graph {
    let mut graph = Graph::new(Trigger::Manual);
    graph.nodes.push(agent("a", (40, 20)));
    graph.nodes.push(agent("b", (160, 40)));
    graph.edges.push(edge("a", "b"));
    graph
}

/// A view at `zoom` with canvas position `at` in the middle of screen cell
/// [`CENTRE`].
fn view_on(at: (f32, f32), zoom: f32) -> View {
    let middle = (f32::from(CENTRE.0) + 0.5, f32::from(CENTRE.1) + 0.5);
    View {
        pan: (at.0 - middle.0 / zoom, at.1 - middle.1 / zoom),
        zoom,
        area: Rect::new(0, 0, 200, 60),
    }
}

/// The screen cell `(columns, rows)` from [`CENTRE`].
fn off((columns, rows): (i32, i32)) -> (u16, u16) {
    let shift = |at: u16, by: i32| u16::try_from(i32::from(at) + by).expect("on screen");
    (shift(CENTRE.0, columns), shift(CENTRE.1, rows))
}

#[test]
fn an_edge_is_grabbed_a_row_off_its_wire_but_not_three() {
    let index = Index::new(&graph());
    for zoom in ZOOMS {
        // The middle of the stretch across row 22.
        let view = view_on((90.5, 22.5), zoom);
        for near in [(0, 0), (0, 1), (0, -1), (1, 1)] {
            let hit = index.pick(&view, off(near));
            assert_eq!(hit, Some(Hit::Edge(0)), "zoom {zoom}, {near:?}");
        }
        for far in [(0, 2), (0, -3)] {
            assert_eq!(index.pick(&view, off(far)), None, "zoom {zoom}, {far:?}");
        }
    }
}

#[test]
fn an_edge_is_grabbed_two_columns_beside_a_stretch_down_but_not_three() {
    let index = Index::new(&graph());
    for zoom in ZOOMS {
        // The middle of the stretch down column 111.
        let view = view_on((111.5, 32.5), zoom);
        for near in [(2, 0), (-2, 0)] {
            let hit = index.pick(&view, off(near));
            assert_eq!(hit, Some(Hit::Edge(0)), "zoom {zoom}, {near:?}");
        }
        for far in [(3, 0), (-4, 0)] {
            assert_eq!(index.pick(&view, off(far)), None, "zoom {zoom}, {far:?}");
        }
    }
}

#[test]
fn an_out_pin_is_grabbed_three_columns_off_but_not_five() {
    let index = Index::new(&graph());
    for zoom in ZOOMS {
        let view = view_on((64.0, 22.5), zoom);
        for near in [(0, 0), (3, 0), (1, 1), (0, -1)] {
            let hit = index.pick(&view, off(near));
            assert_eq!(hit, Some(Hit::Port(1)), "zoom {zoom}, {near:?}");
        }
        // Five columns right is on the wire it starts, not the pin.
        assert_ne!(index.pick(&view, off((5, 0))), Some(Hit::Port(1)));
        assert_ne!(index.pick(&view, off((0, 3))), Some(Hit::Port(1)));
    }
}

#[test]
fn an_in_pin_is_hovered_near_its_border() {
    let index = Index::new(&graph());
    for zoom in ZOOMS {
        let view = view_on((160.0, 42.5), zoom);
        for near in [(-3, 0), (0, 0), (1, -1)] {
            let hit = index.pick(&view, off(near));
            assert_eq!(hit, Some(Hit::InPort(2)), "zoom {zoom}, {near:?}");
        }
    }
}

#[test]
fn the_middle_of_a_card_moves_its_node_at_every_zoom() {
    let index = Index::new(&graph());
    for zoom in ZOOMS {
        let view = view_on((52.0, 22.5), zoom);
        assert_eq!(index.pick(&view, CENTRE), Some(Hit::Node(1)), "zoom {zoom}");
    }
}

#[test]
fn a_drop_is_taken_near_an_in_pin_and_near_a_card_but_not_far_from_both() {
    let index = Index::new(&graph());
    for zoom in ZOOMS {
        // Five columns left of `b`'s in-pin.
        let view = view_on((160.0, 42.5), zoom);
        for near in [(0, 0), (-5, 0), (-2, 2)] {
            let found = index.drop_target(&view, off(near));
            assert_eq!(found, Some(2), "zoom {zoom}, in-pin {near:?}");
        }
        assert_eq!(index.drop_target(&view, off((-7, 0))), None, "zoom {zoom}");
        // A row above the middle of `b`'s top border, and on its card.
        let view = view_on((172.0, 40.0), zoom);
        for near in [(0, -1), (0, 1), (2, 2)] {
            let found = index.drop_target(&view, off(near));
            assert_eq!(found, Some(2), "zoom {zoom}, card {near:?}");
        }
        assert_eq!(index.drop_target(&view, off((0, -4))), None, "zoom {zoom}");
    }
}

#[test]
fn a_pin_beats_the_card_and_the_wire_it_sits_on() {
    let index = Index::new(&graph());
    for zoom in [1.0, 2.0] {
        let view = view_on((64.0, 22.5), zoom);
        // Just inside `a`'s card, and just out along its wire.
        assert_eq!(index.pick(&view, off((-1, 0))), Some(Hit::Port(1)));
        assert_eq!(index.pick(&view, off((2, 0))), Some(Hit::Port(1)));
    }
}

#[test]
fn of_two_close_wires_the_nearer_is_grabbed() {
    // `a` → `b` turns down column 81, `c` → `d` up column 83: two
    // columns apart between rows 22 and 42.
    let mut graph = Graph::new(Trigger::Manual);
    graph.nodes.push(agent("a", (40, 20)));
    graph.nodes.push(agent("b", (100, 40)));
    graph.nodes.push(agent("c", (40, 50)));
    graph.nodes.push(agent("d", (104, 10)));
    graph.edges.push(edge("a", "b"));
    graph.edges.push(edge("c", "d"));
    let index = Index::new(&graph);
    for zoom in [1.0, 2.0] {
        let view = view_on((81.5, 32.5), zoom);
        assert_eq!(index.pick(&view, CENTRE), Some(Hit::Edge(0)), "zoom {zoom}");
        let second = if zoom > 1.0 { (4, 0) } else { (2, 0) };
        assert_eq!(index.pick(&view, off(second)), Some(Hit::Edge(1)));
    }
}

/// An editor over [`graph`], seen at `zoom` with `at` in [`CENTRE`].
fn editor_on(at: (f32, f32), zoom: f32) -> Editor {
    let mut editor = Editor::new(graph());
    editor.view = view_on(at, zoom);
    editor
}

#[test]
fn a_refused_drop_lights_nothing_even_near_its_target() {
    for zoom in ZOOMS {
        // `a` → `b` again, from `a`'s out-pin to near `b`'s in-pin.
        let mut editor = editor_on((64.0, 22.5), zoom);
        editor.press(CENTRE.0, CENTRE.1);
        editor.view = view_on((160.0, 42.5), zoom);
        editor.drag(CENTRE.0 - 2, CENTRE.1);
        assert!(
            matches!(
                editor.gesture(),
                Some(Gesture::Connect { target: None, .. })
            ),
            "zoom {zoom}: a second edge"
        );
        // `a` → the ignition, nothing leads into it.
        editor.view = view_on((14.0, 4.0), zoom);
        editor.drag(CENTRE.0, CENTRE.1);
        assert!(
            matches!(
                editor.gesture(),
                Some(Gesture::Connect { target: None, .. })
            ),
            "zoom {zoom}: into the ignition"
        );
        editor.release(CENTRE.0, CENTRE.1);
        assert_eq!(editor.graph().edges, [edge("a", "b")]);
        assert!(editor.take_edits().is_empty());
    }
}

#[test]
fn hovering_near_an_in_pin_shows_the_edge_a_press_would_pick_up() {
    let mut editor = editor_on((160.0, 42.5), 1.0);
    editor.point(CENTRE.0 - 2, CENTRE.1);
    assert_eq!(editor.hover(), Some(Hit::InPort(2)));
    assert_eq!(editor.hovered_edge(), Some(0));
    editor.point(CENTRE.0, CENTRE.1 + 20);
    assert_eq!(editor.hovered_edge(), None);
}
