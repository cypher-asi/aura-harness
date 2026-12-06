//! Snapping a dragged node: to the others' edges and centres, across and
//! down, within a reach that is the same on screen at every zoom, and
//! not past it.

use super::snap::{snap, Guide, SNAP_REACH};
use super::*;
use ratatui::layout::Rect;

const ZOOMS: [f32; 4] = [0.25, 0.5, 1.0, 2.0];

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

/// The ignition at (2, 2), `m` (node 1, the one dragged) at (150, 40)
/// and `b` at (80, 20).
fn index() -> Index {
    let mut graph = Graph::new(Trigger::Manual);
    graph.nodes.push(agent("m", (150, 40)));
    graph.nodes.push(agent("b", (80, 20)));
    Index::new(&graph)
}

/// A view of 200 by 60 screen cells at `zoom`, unpanned.
fn view(zoom: f32) -> View {
    View {
        pan: (0.0, 0.0),
        zoom,
        area: Rect::new(0, 0, 200, 60),
    }
}

/// The reach in canvas cells at `zoom`: across, then down.
fn reach(zoom: f32) -> (f32, f32) {
    (SNAP_REACH / 0.5 / zoom, SNAP_REACH / zoom)
}

fn guide(vertical: bool, line: f32, cell: u16, (from, to): (f32, f32)) -> Guide {
    Guide {
        vertical,
        line,
        cell,
        from,
        to,
    }
}

#[test]
fn a_dragged_node_snaps_to_the_others_lines_at_every_zoom() {
    let index = index();
    for zoom in ZOOMS {
        let (across, down) = reach(zoom);
        let (near_x, near_y) = (across * 0.6, down * 0.6);
        let cases = [
            // Lined up under `b`: the centres line up, one guide.
            (
                (80.0 + near_x, 40.0),
                (80.0, 40.0),
                guide(true, 92.0, 92, (20.0, 45.0)),
            ),
            // Flush against `b`'s right border.
            (
                (104.0 + near_x, 40.0),
                (104.0, 40.0),
                guide(true, 104.0, 104, (20.0, 45.0)),
            ),
            // Flush against its left border, from the left.
            (
                (56.0 - near_x, 40.0),
                (56.0, 40.0),
                guide(true, 80.0, 79, (20.0, 45.0)),
            ),
            // Stacked under it, further right.
            (
                (150.0, 25.0 + near_y),
                (150.0, 25.0),
                guide(false, 25.0, 25, (80.0, 174.0)),
            ),
            // Level with it: the middle rows line up.
            (
                (150.0, 20.0 - near_y),
                (150.0, 20.0),
                guide(false, 22.5, 22, (80.0, 174.0)),
            ),
        ];
        for (from, to, line) in cases {
            let snapped = snap(&index, &view(zoom), 1, from);
            assert_eq!(snapped.pos, to, "zoom {zoom} from {from:?}");
            assert_eq!(snapped.guides, [line], "zoom {zoom} from {from:?}");
        }
    }
}

#[test]
fn nothing_snaps_outside_the_reach_at_any_zoom() {
    let index = index();
    for zoom in ZOOMS {
        let (across, down) = reach(zoom);
        for from in [
            (80.0 + across * 1.1, 40.0),
            (104.0 - across * 1.1, 40.0),
            (150.0, 25.0 + down * 1.1),
            (150.0, 20.0 - down * 1.1),
        ] {
            let snapped = snap(&index, &view(zoom), 1, from);
            assert_eq!(snapped.pos, from, "zoom {zoom}");
            assert!(snapped.guides.is_empty(), "zoom {zoom} from {from:?}");
        }
    }
}

#[test]
fn the_reach_is_the_same_on_screen_at_every_zoom() {
    let index = index();
    for zoom in ZOOMS {
        // A screen column off and a little less snaps; a little more not.
        let column = 1.0 / zoom;
        let inside = snap(&index, &view(zoom), 1, (104.0 + column * 0.95, 40.0));
        let outside = snap(&index, &view(zoom), 1, (104.0 + column * 1.05, 40.0));
        assert_eq!(inside.pos.0, 104.0, "zoom {zoom}");
        assert!(outside.pos.0 > 104.0, "zoom {zoom}");
    }
}

#[test]
fn a_dragged_node_snaps_while_held_and_drops_where_it_snapped() {
    let mut graph = Graph::new(Trigger::Manual);
    graph.nodes.push(agent("a", (40, 2)));
    graph.nodes.push(agent("b", (80, 20)));
    let mut editor = Editor::new(graph);
    editor.view.area = Rect::new(0, 0, 160, 40);
    // Grab `a` three cells in, then bring it a column short of under `b`.
    editor.press(43, 3);
    editor.drag(84, 31);
    let Some(Gesture::Move { pos, at, .. }) = editor.gesture() else {
        panic!("held");
    };
    assert_eq!((*pos, *at), ((80.0, 30.0), (80, 30)));
    assert_eq!(editor.guides(), [guide(true, 92.0, 92, (20.0, 35.0))]);
    editor.release(84, 31);
    assert_eq!(editor.graph().node("a").map(|n| n.at), Some((80, 30)));
    assert!(editor.guides().is_empty(), "gone with the drag");
}
