//! Dragging a node: its edges follow it live through the index, the
//! index moved in place answers as one built afresh, and the route drawn
//! at fractions of a cell meets the one it drops on.

use super::route::{corners, half_cells, route, Frame};
use super::*;
use ratatui::layout::Rect;

fn agent(id: &str, at: (u16, u16)) -> Node {
    Node {
        id: id.to_string(),
        kind: NodeKind::Agent(AgentStep {
            definition: "rust-engineer".to_string(),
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

/// The ignition at (2, 2), `a` at (40, 2) and `b` at (80, 2), joined
/// ignition → a → b, on a canvas of 120 by 30 cells at the screen's top
/// left.
fn editor() -> Editor {
    let mut graph = Graph::new(Trigger::Manual);
    graph.nodes.push(agent("a", (40, 2)));
    graph.nodes.push(agent("b", (80, 2)));
    graph.edges.push(edge("ignition", "a"));
    graph.edges.push(edge("a", "b"));
    let mut editor = Editor::new(graph);
    editor.view.area = Rect::new(0, 0, 120, 30);
    editor
}

/// The routes of `editor`'s edges as its index has them.
fn routes(editor: &Editor) -> Vec<Route> {
    (0..editor.graph().edges.len())
        .map(|e| editor.index().route(e).cloned().unwrap_or_default())
        .collect()
}

#[test]
fn a_dragged_nodes_edges_follow_it_on_every_move() {
    let mut editor = editor();
    // Grab `a` three cells in from its corner.
    editor.press(43, 3);
    for (pointer, corner) in [((50, 12), (47, 11)), ((57, 17), (54, 16))] {
        editor.drag(pointer.0, pointer.1);
        let rect = CanvasRect::node(corner);
        assert_eq!(editor.index().rect(1), Some(rect), "the index holds it");
        let into = route(CanvasRect::node((2, 2)), rect);
        let out = route(rect, CanvasRect::node((80, 2)));
        assert_eq!(routes(&editor), [into.clone(), out], "at {corner:?}");
        // Found where it now runs, down to the card; hit where it now is.
        let (x, y) = into.cells().nth(15).expect("a long route");
        let near = CanvasRect {
            x,
            y,
            width: 1,
            height: 1,
        };
        assert!(editor.index().edges_in(near).contains(&0));
        assert_eq!(
            editor.index().hit((corner.0 + 5, corner.1 + 1)),
            Some(Hit::Node(1))
        );
    }
    assert_eq!(
        editor.graph().node("a").map(|n| n.at),
        Some((40, 2)),
        "not yet"
    );
    let live = routes(&editor);
    editor.release(57, 17);
    assert_eq!(editor.graph().node("a").map(|n| n.at), Some((54, 16)));
    assert_eq!(routes(&editor), live, "the drop routes them as shown");
}

#[test]
fn a_node_let_go_where_it_was_puts_its_edges_back() {
    let mut editor = editor();
    let before = routes(&editor);
    editor.press(43, 3);
    editor.drag(60, 20);
    assert_ne!(routes(&editor), before);
    editor.drag(43, 3);
    editor.release(43, 3);
    assert_eq!(routes(&editor), before);
    assert!(editor.take_edits().is_empty(), "nothing moved");
}

#[test]
fn an_edit_mid_drag_keeps_the_node_where_it_is_held() {
    let mut editor = editor();
    editor.press(43, 3);
    editor.drag(50, 12);
    editor
        .add_node(agent("c", (2, 25)))
        .expect("a new node is taken");
    // The add selects `c`; the drag goes on with `a` where it is held.
    assert_eq!(editor.index().rect(1), Some(CanvasRect::node((47, 11))));
}

/// A graph of `count` agents in rows, each joined to the next in its row,
/// beside the ignition.
fn rows_of(count: u16) -> Graph {
    let mut graph = Graph::new(Trigger::Manual);
    for i in 0..count {
        graph.nodes.push(agent(
            &format!("n{i}"),
            (40 + (i % 50) * 30, 2 + (i / 50) * 8),
        ));
        if i % 50 != 0 {
            let from = format!("n{}", i - 1);
            graph.edges.push(edge(&from, &format!("n{i}")));
        }
    }
    graph
}

#[test]
fn an_index_moved_in_place_answers_as_one_built_afresh() {
    let mut graph = rows_of(200);
    graph.edges.push(edge("ignition", "n0"));
    graph.edges.push(edge("n3", "n60"));
    let mut index = Index::new(&graph);
    // Moved within its buckets, across them, and back over its row.
    for at in [(130, 3), (400, 40), (5, 30), (95, 2)] {
        index.move_node(4, at);
        graph.nodes[4].at = at;
        let fresh = Index::new(&graph);
        for node in 0..graph.nodes.len() {
            assert_eq!(index.rect(node), fresh.rect(node));
        }
        for e in 0..graph.edges.len() {
            assert_eq!(index.route(e), fresh.route(e), "edge {e} at {at:?}");
        }
        for area in [
            CanvasRect::node(at),
            CanvasRect::node((130, 3)),
            CanvasRect {
                x: 0,
                y: 0,
                width: 600,
                height: 60,
            },
        ] {
            assert_eq!(index.nodes_in(area), fresh.nodes_in(area), "{area:?}");
            assert_eq!(index.edges_in(area), fresh.edges_in(area), "{area:?}");
        }
        for x in (0..500).step_by(3) {
            for y in (0..50).step_by(2) {
                assert_eq!(index.hit((x, y)), fresh.hit((x, y)), "({x}, {y})");
            }
        }
    }
}

#[test]
fn corners_on_whole_cells_are_the_route() {
    let pairs = [
        ((2, 2), (40, 2)),
        ((2, 2), (40, 20)),
        ((40, 20), (2, 2)),
        ((40, 2), (60, 3)),
        ((0, 0), (0, 0)),
        ((10, 1), (37, 9)),
    ];
    for (from, to) in pairs {
        let (from, to) = (CanvasRect::node(from), CanvasRect::node(to));
        let whole: Vec<(f32, f32)> = route(from, to)
            .points
            .iter()
            .map(|&(x, y)| (f32::from(x), f32::from(y)))
            .collect();
        assert_eq!(corners(from.into(), to.into()), whole, "{from:?} to {to:?}");
    }
}

#[test]
fn a_routes_bend_glides_between_whole_cells() {
    for (cells, half) in [(4.0, 2.0), (5.0, 2.0), (5.5, 2.5), (6.0, 3.0), (6.5, 3.0)] {
        assert!((half_cells(cells) - half).abs() < 1e-6, "{cells}");
    }
    let to = Frame::node((60.0, 2.0));
    let bend = |x: f32| corners(Frame::node((x, 2.0)), to)[1].0;
    // The bend moves a little for a little move: no jump of a cell.
    let mut last = bend(10.0);
    for step in 1..=40_u8 {
        let now = bend(10.0 + f32::from(step) * 0.05);
        assert!((now - last).abs() <= 0.051, "{last} → {now}");
        last = now;
    }
}

#[test]
fn a_node_moved_by_fractions_draws_its_edges_from_where_it_is() {
    let mut editor = editor();
    editor.press(43, 3);
    // A front end with the pixel: hold, then move a third of a cell.
    assert!(editor.drag_node_to((43.5, 3.5)));
    assert!(editor.drag_node_to((50.25, 12.5)));
    let Some(&Gesture::Move { pos, at, .. }) = editor.gesture() else {
        panic!("still held");
    };
    assert!((pos.0 - 46.75).abs() < 1e-4 && (pos.1 - 11.0).abs() < 1e-4);
    assert_eq!(at, (47, 11), "it drops on the nearest cell");
    let drawn = editor.edge_corners(1).expect("a's edge to b");
    assert_eq!(drawn[0], (46.75 + f32::from(NODE_W), 13.0));
    // Whole-cell drags no longer move it.
    editor.drag(90, 25);
    assert!(matches!(
        editor.gesture(),
        Some(Gesture::Move { at: (47, 11), .. })
    ));
    editor.release(90, 25);
    // Dropped, its edges are drawn along their routes.
    let route = editor.index().route(1).expect("routed").clone();
    let whole: Vec<(f32, f32)> = route
        .points
        .iter()
        .map(|&(x, y)| (f32::from(x), f32::from(y)))
        .collect();
    assert_eq!(editor.edge_corners(1), Some(whole));
}

/// The index work of grabbing `n1` in a graph of `count` nodes and
/// dragging it 200 cells across and back, and of building the graph's
/// index once.
fn drag_and_rebuild_work(count: u16) -> (usize, usize) {
    let mut editor = Editor::new(rows_of(count));
    editor.view.area = Rect::new(0, 0, 200, 60);
    let before = super::index::work();
    std::hint::black_box(Index::new(editor.graph()));
    let rebuild = super::index::work() - before;
    let before = super::index::work();
    editor.press(75, 4);
    for step in 0..200_u16 {
        let x = 75 + step % 100;
        editor.drag(x.min(199), 4 + step % 40);
    }
    let drag = super::index::work() - before;
    editor.drag(75, 4);
    editor.release(75, 4);
    (drag, rebuild)
}

#[test]
fn dragging_through_a_large_graph_costs_what_it_touches() {
    let (small, _) = drag_and_rebuild_work(2_000);
    let (drag, rebuild) = drag_and_rebuild_work(20_000);
    assert!(drag > 0, "the drag is counted");
    assert_eq!(drag, small, "ten times the graph off screen costs nothing");
    assert!(
        drag < rebuild,
        "200 drag steps touched {drag} entries, a rebuild {rebuild}"
    );
}
