use super::*;
use ratatui::layout::Rect;

fn agent(id: &str, definition: &str, at: (u16, u16)) -> Node {
    Node {
        id: id.to_string(),
        kind: NodeKind::Agent(AgentStep {
            definition: definition.to_string(),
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

/// The ignition at (2, 2), `a` at (40, 2) and `b` at (80, 2), the
/// ignition joined to `a`, on a canvas 120 by 30 cells at the screen's
/// top left.
fn editor() -> Editor {
    let mut graph = Graph::new(Trigger::Manual);
    graph.nodes.push(agent("a", "reviewer", (40, 2)));
    graph.nodes.push(agent("b", "reviewer", (80, 2)));
    graph.edges.push(edge("ignition", "a"));
    let mut editor = Editor::new(graph);
    editor.view.area = Rect::new(0, 0, 120, 30);
    editor
}

/// Drag a wire from node `from`'s out-pin and let go at `(x, y)`.
fn wire(editor: &mut Editor, from: usize, (x, y): (u16, u16)) {
    let (out, _) = editor.index().pins(from).expect("a node");
    editor.press(out.0, out.1);
    editor.drag(x, y);
    editor.release(x, y);
}

#[test]
fn a_wire_joins_an_out_pin_to_an_in_pin_or_just_left_of_it() {
    let mut editor = editor();
    let (_, b_in) = editor.index().pins(2).unwrap();
    wire(&mut editor, 1, (b_in.0 - 1, b_in.1));
    assert_eq!(editor.graph().edges.last(), Some(&edge("a", "b")));
    assert_eq!(editor.take_edits(), [Edit::Connect(edge("a", "b"))]);
}

#[test]
fn an_invalid_drop_changes_nothing_and_says_nothing() {
    let (_, a_in) = editor().index().pins(1).unwrap();
    let (_, b_in) = editor().index().pins(2).unwrap();
    let drops: [(&str, usize, (u16, u16)); 5] = [
        ("on empty canvas", 1, (70, 20)),
        ("on its own in-pin", 1, a_in),
        ("into the ignition", 1, (2, 4)),
        ("a second time", 0, a_in),
        ("closing a loop", 2, a_in),
    ];
    for (why, from, at) in drops {
        let mut editor = editor();
        if why == "closing a loop" {
            editor.edit(Edit::Connect(edge("a", "b"))).unwrap();
            let _ = editor.take_edits();
        }
        let before = editor.graph().clone();
        wire(&mut editor, from, at);
        assert_eq!(editor.graph(), &before, "{why}");
        assert!(editor.take_edits().is_empty(), "{why}");
        assert_eq!(editor.refused(), None, "{why}: no notice");
    }
    // The valid drops next to them do make the edge: on the in-pin, and
    // anywhere on the node's card.
    for at in [b_in, (85, 3)] {
        let mut editor = editor();
        wire(&mut editor, 1, at);
        assert_eq!(editor.graph().edges.last(), Some(&edge("a", "b")), "{at:?}");
    }
}

#[test]
fn the_target_is_only_a_pin_the_graph_takes() {
    let mut editor = editor();
    let (out, _) = editor.index().pins(2).unwrap();
    editor.press(out.0, out.1);
    // Over `a`'s in-pin, but `b` → `a` is fine: no edge between them yet.
    editor.drag(40, 4);
    assert!(matches!(
        editor.gesture(),
        Some(Gesture::Connect {
            target: Some(1),
            ..
        })
    ));
    // Over the ignition's left border: nothing leads into it.
    editor.drag(2, 4);
    assert!(matches!(
        editor.gesture(),
        Some(Gesture::Connect { target: None, .. })
    ));
}

#[test]
fn an_agent_is_added_at_the_cell_with_a_fresh_readable_id() {
    let mut editor = editor();
    let first = editor.add_agent_at("reviewer", (10, 20)).unwrap();
    let second = editor.add_agent_at("reviewer", (40, 20)).unwrap();
    assert_eq!(
        (first.as_str(), second.as_str()),
        ("reviewer", "reviewer-2")
    );
    let node = editor.graph().node("reviewer-2").unwrap();
    assert_eq!(node.at, (40, 20));
    assert!(matches!(&node.kind, NodeKind::Agent(step) if step.definition == "reviewer"));
    assert_eq!(
        editor.selected_node().map(|n| n.id.as_str()),
        Some("reviewer-2")
    );
    assert_eq!(editor.graph().fresh_id("a/b"), "a-b");
    assert_eq!(editor.graph().fresh_id(" "), "node");
}

#[test]
fn a_duplicate_sits_below_unjoined_and_selected() {
    let mut editor = editor();
    let copy = editor.duplicate("a").unwrap();
    let node = editor.graph().node(&copy).unwrap();
    assert_eq!(node.at, (42, 2 + NODE_H + 1));
    assert!(editor.graph().edges_of(&copy).is_empty());
    assert_eq!(editor.selected_node().map(|n| n.id.clone()), Some(copy));
    assert_eq!(editor.duplicate("ignition"), Err(EditError::Ignition));
    assert_eq!(editor.duplicate("nobody"), Err(EditError::NotFound));
}

#[test]
fn disconnect_removes_every_edge_of_the_node() {
    let mut editor = editor();
    editor.edit(Edit::Connect(edge("a", "b"))).unwrap();
    let _ = editor.take_edits();
    assert_eq!(editor.disconnect_node("a"), Ok(2));
    assert!(editor.graph().edges.is_empty());
    assert_eq!(
        editor.take_edits(),
        [
            Edit::Disconnect(edge("ignition", "a")),
            Edit::Disconnect(edge("a", "b")),
        ]
    );
    assert_eq!(editor.disconnect_node("a"), Err(EditError::NotFound));
}

#[test]
fn a_node_or_an_edge_is_removed_by_id_but_never_the_ignition() {
    let mut editor = editor();
    editor.press(85, 3);
    editor.release(85, 3);
    editor.remove_node("a").unwrap();
    assert!(editor.graph().node("a").is_none());
    assert!(editor.graph().edges.is_empty(), "its edge went with it");
    assert_eq!(editor.selected(), None, "indexes shifted: nothing kept");
    assert_eq!(editor.remove_node("ignition"), Err(EditError::Ignition));

    let mut editor = super::actions_tests::editor();
    editor.remove_edge(&edge("ignition", "a")).unwrap();
    assert!(editor.graph().edges.is_empty());
    assert_eq!(
        editor.remove_edge(&edge("ignition", "a")),
        Err(EditError::NotFound)
    );
}
