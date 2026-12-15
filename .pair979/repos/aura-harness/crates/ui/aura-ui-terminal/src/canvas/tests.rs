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

fn cron() -> Trigger {
    Trigger::Schedule {
        cron: "0 9 * * *".to_string(),
    }
}

/// An editor over the ignition at (2, 2) and agents `a` at (40, 2) and
/// `b` at (80, 2), its canvas 120 by 30 cells from the screen's top left.
fn editor() -> Editor {
    let mut graph = Graph::new(cron());
    graph.nodes.push(agent("a", (40, 2)));
    graph.nodes.push(agent("b", (80, 2)));
    let mut editor = Editor::new(graph);
    editor.view.area = Rect::new(0, 0, 120, 30);
    editor
}

fn edge(from: &str, to: &str) -> Edge {
    Edge {
        from: from.to_string(),
        to: to.to_string(),
    }
}

#[test]
fn a_node_is_added_selected_and_removed_with_its_edges() {
    let mut editor = editor();
    editor.add_node(agent("c", (40, 20))).unwrap();
    assert_eq!(editor.selected_node().map(|n| n.id.as_str()), Some("c"));
    editor.edit(Edit::Connect(edge("a", "c"))).unwrap();
    editor.remove_selected().unwrap();
    assert!(editor.graph().node("c").is_none());
    assert!(editor.graph().edges.is_empty(), "its edges went with it");
    assert_eq!(
        editor.take_edits(),
        [
            Edit::AddNode(agent("c", (40, 20))),
            Edit::Connect(edge("a", "c")),
            Edit::RemoveNode("c".to_string()),
        ]
    );
}

#[test]
fn the_ignition_stays_and_stays_alone() {
    let mut editor = editor();
    editor.press(4, 3);
    assert_eq!(editor.selected(), Some(Selected::Node(0)));
    assert_eq!(editor.remove_selected(), Err(EditError::Ignition));
    let second = Node {
        id: "another".to_string(),
        kind: NodeKind::Ignition(cron()),
        at: (2, 20),
    };
    assert_eq!(editor.add_node(second), Err(EditError::Ignition));
    assert_eq!(editor.refused(), Some(EditError::Ignition));
}

#[test]
fn a_node_dragged_by_the_pointer_lands_where_it_is_let_go() {
    let mut editor = editor();
    // Grab `a` three cells in from its corner.
    editor.press(43, 3);
    editor.drag(50, 10);
    assert!(matches!(
        editor.gesture(),
        Some(Gesture::Move { at: (47, 9), .. })
    ));
    assert_eq!(editor.graph().node("a").unwrap().at, (40, 2), "not yet");
    editor.release(50, 10);
    assert_eq!(editor.graph().node("a").unwrap().at, (47, 9));
    let moved = Edit::MoveNode {
        id: "a".to_string(),
        at: (47, 9),
    };
    assert_eq!(editor.take_edits(), [moved]);
    // The index moved with it.
    assert_eq!(editor.index().hit((47, 9)), Some(Hit::Node(1)));
    assert_eq!(editor.index().hit((40, 2)), None);
}

#[test]
fn an_edge_is_drawn_from_a_port_and_deleted_by_selecting_it() {
    let mut editor = editor();
    // `a`'s out-pin: its right border's middle row; `b`'s in-pin: its left.
    let port = (40 + NODE_W - 1, 2 + NODE_H / 2);
    assert_eq!(editor.index().hit(port), Some(Hit::Port(1)));
    assert_eq!(editor.index().hit((80, 4)), Some(Hit::InPort(2)));
    assert_eq!(
        editor.index().pins(2),
        Some(((80 + NODE_W - 1, 4), (80, 4)))
    );
    editor.press(port.0, port.1);
    editor.drag(70, 10);
    assert!(matches!(
        editor.gesture(),
        Some(Gesture::Connect { target: None, .. })
    ));
    editor.drag(80, 4);
    assert!(matches!(
        editor.gesture(),
        Some(Gesture::Connect {
            from: 1,
            to: (80, 4),
            target: Some(2),
            rewires: None,
        })
    ));
    editor.release(80, 4);
    assert_eq!(editor.graph().edges, [edge("a", "b")]);

    // Press on its route, then delete it.
    let route = editor.index().route(0).unwrap().clone();
    let (x, y) = route.cells().nth(3).unwrap();
    editor.press(x, y);
    assert_eq!(editor.selected(), Some(Selected::Edge(0)));
    editor.remove_selected().unwrap();
    assert!(editor.graph().edges.is_empty());
}

#[test]
fn edges_that_break_the_graph_are_refused() {
    let mut editor = editor();
    editor.edit(Edit::Connect(edge("ignition", "a"))).unwrap();
    editor.edit(Edit::Connect(edge("a", "b"))).unwrap();
    let refused = [
        (edge("a", "a"), EditError::SelfEdge),
        (edge("a", "b"), EditError::Duplicate),
        (edge("b", "ignition"), EditError::IntoIgnition),
        (edge("b", "a"), EditError::Cycle),
        (edge("a", "nobody"), EditError::NotFound),
    ];
    for (edge, why) in refused {
        assert_eq!(
            editor.edit(Edit::Connect(edge.clone())),
            Err(why),
            "{edge:?}"
        );
    }
    assert_eq!(editor.graph().edges.len(), 2);
}

#[test]
fn the_wheel_pans_and_zooms_and_never_selects_or_moves_the_hover() {
    let mut editor = editor();
    editor.press(43, 3);
    editor.release(43, 3);
    editor.point(85, 4);
    let (selected, hover) = (editor.selected(), editor.hover());
    editor.wheel((85, 4), false, (false, false, false));
    assert!(editor.view.pan.1 > 0.0, "down pans down");
    editor.wheel((85, 4), true, (true, false, true));
    assert!(
        (editor.view.zoom - 1.0).abs() < f32::EPSILON,
        "1.0 is the closest level"
    );
    editor.wheel((85, 4), false, (true, false, true));
    assert!((editor.view.zoom - 0.5).abs() < f32::EPSILON);
    assert_eq!(editor.selected(), selected);
    assert_eq!(editor.hover(), hover, "the hover waits for the pointer");
    editor.point(0, 29);
    assert_eq!(editor.hover(), None);
}

#[test]
fn zoom_and_pan_clamp_and_hits_land_at_every_zoom() {
    let mut editor = editor();
    for _ in 0..20 {
        editor.wheel((60, 15), true, (true, false, false));
    }
    assert!((editor.view.zoom - MAX_ZOOM).abs() < f32::EPSILON);
    for _ in 0..40 {
        editor.wheel((60, 15), false, (true, false, false));
    }
    assert!((editor.view.zoom - MIN_ZOOM).abs() < f32::EPSILON);
    for _ in 0..200 {
        editor.wheel((60, 15), false, (false, true, false));
    }
    let visible = editor.view.visible();
    assert!(
        visible.overlaps(&editor.index().bounds()),
        "some content stays on screen"
    );

    for zoom in [0.25_f32, 0.5, 1.0, 2.0] {
        let mut view = View {
            pan: (60.0, 0.0),
            zoom,
            area: Rect::new(5, 2, 100, 30),
        };
        view.clamp(editor.index().bounds());
        // The screen cell over `b`'s middle hits `b`.
        let (sx, sy) = view.screen_of((92.0, 4.0));
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let (column, row) = (5 + sx as u16, 2 + sy as u16);
        let at = view.canvas_at(column, row).expect("on screen");
        assert_eq!(editor.index().hit(at), Some(Hit::Node(2)), "zoom {zoom}");
    }
}

#[test]
fn a_large_graph_draws_only_what_is_visible() {
    let mut graph = Graph::new(cron());
    for i in 0..2_000_u16 {
        graph
            .nodes
            .push(agent(&format!("n{i}"), ((i % 50) * 30, (i / 50) * 8)));
    }
    let index = Index::new(&graph);
    let view = View {
        pan: (0.0, 0.0),
        zoom: 1.0,
        area: Rect::new(0, 0, 100, 30),
    };
    let shown = index.nodes_in(view.visible());
    assert!(!shown.is_empty() && shown.len() < 40, "{}", shown.len());
}

#[test]
fn the_run_order_follows_the_edges() {
    let mut editor = editor();
    editor.edit(Edit::Connect(edge("ignition", "b"))).unwrap();
    editor.edit(Edit::Connect(edge("b", "a"))).unwrap();
    let order: Vec<&str> = editor
        .graph()
        .run_order()
        .into_iter()
        .map(|i| editor.graph().nodes[i].id.as_str())
        .collect();
    assert_eq!(order, ["ignition", "b", "a"]);
}

#[test]
fn detail_follows_the_zoom() {
    assert_eq!(Detail::of(1.0), Detail::Full);
    assert_eq!(Detail::of(0.5), Detail::Compact);
    assert_eq!(Detail::of(0.25), Detail::Map);
    let route = route::route(CanvasRect::node((2, 2)), CanvasRect::node((40, 2)));
    assert!(route
        .points
        .windows(2)
        .all(|p| p[0].0 == p[1].0 || p[0].1 == p[1].1));
}
